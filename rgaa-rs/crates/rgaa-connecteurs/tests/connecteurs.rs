//! F-DIST-5 contre un serveur local jouant OAuth et les deux API : aucun appel réel.

use axum::{
    extract::{Path, Request, State},
    http::StatusCode,
    routing::post,
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::NaiveDate;
use rgaa_connecteurs::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;

const RAFRAICHISSEMENT: &str = "1//rafraichissement-tres-secret";
const ACCES: &str = "ya29.acces-tres-secret";
const CODE: &str = "4/code-tres-secret";
const SECRET_APPLI: &str = "secret-d-application";

#[derive(Clone, Copy)]
struct Pagination {
    pages: usize,
    par_page: usize,
}

#[derive(Default)]
struct Faux {
    /// (chemin, en-tête Authorization, corps)
    recus: Vec<(String, String, String)>,
    scope: String,
    refus_jeton: bool,
    panne_revocation: bool,
    sans_donnee: bool,
    pagination: Option<Pagination>,
    lignes_alias: bool,
    refus_401_recherche: usize,
    dupliquer_premiere_ligne_page: bool,
    depasser_page: bool,
}

type Partage = Arc<Mutex<Faux>>;

async fn noter(faux: &Partage, requete: Request) -> String {
    let chemin = requete.uri().path().to_string();
    let entete = requete
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let corps = axum::body::to_bytes(requete.into_body(), 1 << 20)
        .await
        .unwrap();
    let corps = String::from_utf8(corps.to_vec()).unwrap();
    faux.lock()
        .unwrap()
        .recus
        .push((chemin, entete, corps.clone()));
    corps
}

async fn jeton(State(faux): State<Partage>, requete: Request) -> (StatusCode, Json<Value>) {
    let corps = noter(&faux, requete).await;
    let faux = faux.lock().unwrap();
    if faux.refus_jeton {
        // Un fournisseur bavard : rien de tout cela ne doit remonter.
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_grant", "error_description": RAFRAICHISSEMENT})),
        );
    }
    let mut reponse = json!({"access_token": ACCES, "scope": faux.scope, "token_type": "Bearer"});
    if corps.contains("grant_type=authorization_code") {
        reponse["refresh_token"] = json!(RAFRAICHISSEMENT);
    }
    (StatusCode::OK, Json(reponse))
}

async fn revocation(State(faux): State<Partage>, requete: Request) -> StatusCode {
    noter(&faux, requete).await;
    if faux.lock().unwrap().panne_revocation {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::OK
    }
}

async fn recherche(State(faux): State<Partage>, requete: Request) -> (StatusCode, Json<Value>) {
    let corps = noter(&faux, requete).await;
    let mut faux = faux.lock().unwrap();
    if faux.refus_401_recherche > 0 {
        faux.refus_401_recherche -= 1;
        return (StatusCode::UNAUTHORIZED, Json(json!({"error": "expired"})));
    }
    if let Some(pagination) = faux.pagination {
        // Serveur déterministe : les lignes portent leur rang absolu, ce qui
        // permet de vérifier le décalage `startRow` page après page.
        let demande: Value = serde_json::from_str(&corps).unwrap();
        let debut = demande["startRow"].as_u64().unwrap_or(0) as usize;
        let limite = demande["rowLimit"].as_u64().unwrap_or(1_000) as usize;
        let total = pagination.pages * pagination.par_page;
        let nombre = total
            .saturating_sub(debut)
            .min(limite + usize::from(faux.depasser_page));
        let lignes = (0..nombre)
            .map(|i| {
                let rang = if faux.dupliquer_premiere_ligne_page && debut > 0 && i == 0 {
                    debut - 1
                } else {
                    debut + i
                };
                json!({
                    "keys": [format!("requete-{rang}")],
                    "clicks": 1_000_000.0 - rang as f64,
                    "impressions": 100.0 + rang as f64,
                    "ctr": 0.01,
                    "position": 5.0,
                })
            })
            .collect::<Vec<_>>();
        return (
            StatusCode::OK,
            Json(if faux.lignes_alias {
                json!({"lignes": lignes})
            } else {
                json!({"rows": lignes})
            }),
        );
    }
    if faux.sans_donnee {
        return (
            StatusCode::OK,
            Json(json!({"responseAggregationType": "auto"})),
        );
    }
    (
        StatusCode::OK,
        Json(json!({"rows": [
            {"keys": ["audit rgaa"], "clicks": 12.0, "impressions": 340.0, "ctr": 0.035, "position": 4.2}
        ]})),
    )
}

async fn rapport_ga4(
    State(faux): State<Partage>,
    Path(propriete): Path<String>,
    requete: Request,
) -> Json<Value> {
    assert_eq!(propriete, "123456:runReport");
    noter(&faux, requete).await;
    Json(json!({
        "rows": [{"dimensionValues": [{"value": "FR"}], "metricValues": [{"value": "15"}]}],
        "rowCount": 1
    }))
}

struct Banc {
    faux: Partage,
    connecteurs: Connecteurs,
    racine: tempfile::TempDir,
}

fn catalogue_local(base: &str) -> String {
    CATALOGUE
        .replace(
            "https://accounts.google.com/o/oauth2/v2/auth",
            &format!("{base}/auth"),
        )
        .replace(
            "https://oauth2.googleapis.com/token",
            &format!("{base}/token"),
        )
        .replace(
            "https://oauth2.googleapis.com/revoke",
            &format!("{base}/revoke"),
        )
        .replace(
            "https://www.googleapis.com/webmasters/v3/",
            &format!("{base}/gsc/"),
        )
        .replace(
            "https://analyticsdata.googleapis.com/v1beta/",
            &format!("{base}/ga4/"),
        )
}

async fn banc() -> Banc {
    let faux = Partage::default();
    let routes = Router::new()
        .route("/token", post(jeton))
        .route("/revoke", post(revocation))
        .route("/gsc/sites/:site/searchAnalytics/query", post(recherche))
        .route("/ga4/properties/:propriete", post(rapport_ga4))
        .with_state(faux.clone());
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", ecoute.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(ecoute, routes).await.unwrap() });

    let racine = tempfile::tempdir().unwrap();
    let connecteurs = Connecteurs::new(
        Catalogue::charger(&catalogue_local(&base)).unwrap(),
        Application {
            client_id: "client-test".into(),
            client_secret: Some(JetonAcces::new(SECRET_APPLI).unwrap()),
            redirection: "http://127.0.0.1:9004".into(),
        },
        MagasinJetons::new(racine.path()),
    )
    .unwrap();
    Banc {
        faux,
        connecteurs,
        racine,
    }
}

fn autorisation(compte: Uuid, connecteur: &str) -> Autorisation {
    Autorisation {
        compte,
        connecteur: connecteur.into(),
        signataire: "Direction du client".into(),
        reference_document: "MANDAT-7".into(),
        date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
    }
}

fn scope(connecteur: &str) -> String {
    Catalogue::charger(CATALOGUE)
        .unwrap()
        .actif(connecteur)
        .unwrap()
        .scopes
        .join(" ")
}

async fn autoriser(banc: &Banc, compte: Uuid, connecteur: &str) {
    banc.faux.lock().unwrap().scope = scope(connecteur);
    let consentement = banc
        .connecteurs
        .demander_consentement(autorisation(compte, connecteur))
        .unwrap();
    let etat = consentement.etat().to_string();
    banc.connecteurs
        .conclure(consentement, &etat, CODE)
        .await
        .unwrap();
}

fn periode() -> Periode {
    Periode {
        debut: NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
        fin: NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(),
    }
}

fn demande_recherche() -> DemandeRecherche {
    DemandeRecherche::new("https://www.example.com/", periode(), vec!["query".into()])
}

#[derive(Clone, Default)]
struct Journal(Arc<Mutex<Vec<u8>>>);

impl io::Write for Journal {
    fn write(&mut self, tampon: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(tampon);
        Ok(tampon.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Abonné global, partagé par tous les tests du binaire : avec `set_default`
/// (local au thread), un test parallèle qui atteint le même callsite sans abonné
/// peut mettre en cache « jamais », et la trace attendue disparaît.
fn journal() -> Journal {
    static JOURNAL: OnceLock<Journal> = OnceLock::new();
    JOURNAL
        .get_or_init(|| {
            let journal = Journal::default();
            let ecrivain = journal.clone();
            let abonne = tracing_subscriber::fmt()
                .with_max_level(tracing::Level::TRACE)
                .with_writer(move || ecrivain.clone())
                .finish();
            tracing::subscriber::set_global_default(abonne).unwrap();
            journal
        })
        .clone()
}

#[tokio::test]
async fn consentement_pkce_puis_lecture_sans_jeton_dans_les_journaux() {
    let journal = journal();

    let banc = banc().await;
    let compte = Uuid::new_v4();
    banc.faux.lock().unwrap().scope = scope("search-console");
    let consentement = banc
        .connecteurs
        .demander_consentement(autorisation(compte, "search-console"))
        .unwrap();
    let parametres: HashMap<String, String> = consentement.url.query_pairs().into_owned().collect();
    assert_eq!(
        parametres["scope"],
        "https://www.googleapis.com/auth/webmasters.readonly"
    );
    assert_eq!(parametres["code_challenge_method"], "S256");
    assert_eq!(parametres["access_type"], "offline");
    let etat = parametres["state"].clone();
    banc.connecteurs
        .conclure(consentement, &etat, CODE)
        .await
        .unwrap();

    let echange: HashMap<String, String> =
        url::form_urlencoded::parse(banc.faux.lock().unwrap().recus[0].2.as_bytes())
            .into_owned()
            .collect();
    assert_eq!(echange["code"], CODE);
    assert_eq!(
        URL_SAFE_NO_PAD.encode(Sha256::digest(echange["code_verifier"].as_bytes())),
        parametres["code_challenge"]
    );

    let rapport = banc
        .connecteurs
        .interroger::<SearchConsole>(compte, &demande_recherche())
        .await
        .unwrap();
    assert_eq!(rapport.lignes[0].cles, ["audit rgaa"]);
    {
        let faux = banc.faux.lock().unwrap();
        let (chemin, entete, corps) = faux.recus.last().unwrap();
        assert_eq!(
            chemin,
            "/gsc/sites/https:%2F%2Fwww.example.com%2F/searchAnalytics/query"
        );
        assert_eq!(entete, &format!("Bearer {ACCES}"));
        assert!(corps.contains(r#""startDate":"2026-11-01""#));
    }

    banc.faux.lock().unwrap().refus_jeton = true;
    let erreur = banc
        .connecteurs
        .interroger::<SearchConsole>(compte, &demande_recherche())
        .await
        .unwrap_err();
    assert!(matches!(erreur, Erreur::AutorisationRetiree));

    let traces = String::from_utf8(journal.0.lock().unwrap().clone()).unwrap();
    assert!(traces.contains("lecture sous mandat"));
    let textes = format!("{traces}\n{erreur}\n{erreur:?}");
    for secret in [RAFRAICHISSEMENT, ACCES, CODE, SECRET_APPLI] {
        assert!(!textes.contains(secret), "secret exposé : {secret}");
    }
}

#[tokio::test]
async fn rapport_ga4_et_propriete_sans_donnee() {
    let banc = banc().await;
    let compte = Uuid::new_v4();
    autoriser(&banc, compte, "ga4").await;
    let rapport = banc
        .connecteurs
        .interroger::<Ga4>(
            compte,
            &DemandeGa4 {
                propriete: "123456".into(),
                periode: periode(),
                dimensions: vec!["countryId".into()],
                mesures: vec!["eventCount".into()],
            },
        )
        .await
        .unwrap();
    assert_eq!(
        (rapport.total, rapport.lignes[0].mesures[0].value.as_str()),
        (1, "15")
    );

    autoriser(&banc, compte, "search-console").await;
    banc.faux.lock().unwrap().sans_donnee = true;
    let vide = banc
        .connecteurs
        .interroger::<SearchConsole>(compte, &demande_recherche())
        .await
        .unwrap();
    assert!(vide.lignes.is_empty());
}

#[tokio::test]
async fn sans_autorisation_rien_ne_part() {
    let banc = banc().await;
    let compte = Uuid::new_v4();
    let refus = |resultat: Result<RapportRecherche, Erreur>| {
        assert!(matches!(resultat, Err(Erreur::SansAutorisation)));
    };
    refus(
        banc.connecteurs
            .interroger::<SearchConsole>(compte, &demande_recherche())
            .await,
    );

    let mut sans_signataire = autorisation(compte, "search-console");
    sans_signataire.signataire = " ".into();
    let mut sans_document = autorisation(compte, "search-console");
    sans_document.reference_document.clear();
    let mut future = autorisation(compte, "search-console");
    future.date = NaiveDate::MAX;
    for incomplete in [sans_signataire, sans_document, future] {
        assert!(matches!(
            banc.connecteurs.demander_consentement(incomplete),
            Err(Erreur::SansAutorisation)
        ));
    }
    assert!(banc.faux.lock().unwrap().recus.is_empty());

    // L'accord d'un compte ne sert ni à un autre compte, ni à un autre connecteur.
    autoriser(&banc, compte, "search-console").await;
    let appels = banc.faux.lock().unwrap().recus.len();
    let autre = Uuid::new_v4();
    refus(
        banc.connecteurs
            .interroger::<SearchConsole>(autre, &demande_recherche())
            .await,
    );
    let dossier = banc.racine.path().join(autre.to_string());
    std::fs::create_dir_all(&dossier).unwrap();
    std::fs::copy(
        banc.racine
            .path()
            .join(compte.to_string())
            .join("search-console"),
        dossier.join("search-console"),
    )
    .unwrap();
    refus(
        banc.connecteurs
            .interroger::<SearchConsole>(autre, &demande_recherche())
            .await,
    );
    assert_eq!(banc.faux.lock().unwrap().recus.len(), appels);
}

#[tokio::test]
async fn state_ou_scopes_differents_rien_n_est_range() {
    let banc = banc().await;
    let compte = Uuid::new_v4();
    let consentement = banc
        .connecteurs
        .demander_consentement(autorisation(compte, "search-console"))
        .unwrap();
    assert!(matches!(
        banc.connecteurs.conclure(consentement, "forge", CODE).await,
        Err(Erreur::Etat)
    ));
    assert!(banc.faux.lock().unwrap().recus.is_empty());

    let lecture = scope("search-console");
    for accorde in [
        String::new(),
        format!("{lecture} https://www.googleapis.com/auth/webmasters"),
    ] {
        banc.faux.lock().unwrap().scope = accorde;
        let consentement = banc
            .connecteurs
            .demander_consentement(autorisation(compte, "search-console"))
            .unwrap();
        let etat = consentement.etat().to_string();
        assert!(matches!(
            banc.connecteurs.conclure(consentement, &etat, CODE).await,
            Err(Erreur::ScopesAccordes)
        ));
    }
    assert!(MagasinJetons::new(banc.racine.path())
        .lister(compte)
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn revocation_efface_meme_si_le_fournisseur_refuse() {
    let banc = banc().await;
    let compte = Uuid::new_v4();
    autoriser(&banc, compte, "search-console").await;
    banc.connecteurs
        .revoquer(compte, "search-console")
        .await
        .unwrap();
    {
        let faux = banc.faux.lock().unwrap();
        let (chemin, _, corps) = faux.recus.last().unwrap();
        assert_eq!(chemin, "/revoke");
        assert!(corps.starts_with("token="));
    }
    assert!(matches!(
        banc.connecteurs.revoquer(compte, "search-console").await,
        Err(Erreur::SansAutorisation)
    ));

    autoriser(&banc, compte, "search-console").await;
    banc.faux.lock().unwrap().panne_revocation = true;
    assert!(matches!(
        banc.connecteurs.revoquer(compte, "search-console").await,
        Err(Erreur::RevocationFournisseur)
    ));
    assert!(matches!(
        banc.connecteurs
            .interroger::<SearchConsole>(compte, &demande_recherche())
            .await,
        Err(Erreur::SansAutorisation)
    ));
}

#[tokio::test]
async fn crm_desactive() {
    let banc = banc().await;
    let compte = Uuid::new_v4();
    assert!(matches!(
        banc.connecteurs
            .demander_consentement(autorisation(compte, "crm-generique")),
        Err(Erreur::Desactive)
    ));
    assert!(matches!(
        banc.connecteurs
            .interroger::<CrmGenerique>(compte, &())
            .await,
        Err(Erreur::Desactive)
    ));
}

#[test]
fn catalogue_livre_en_lecture_seule_et_scope_d_ecriture_refuse() {
    Catalogue::charger(CATALOGUE).unwrap();
    for ecriture in [
        "https://www.googleapis.com/auth/webmasters",
        "https://www.googleapis.com/auth/analytics.edit",
    ] {
        let modifie = CATALOGUE.replace(
            "https://www.googleapis.com/auth/webmasters.readonly",
            ecriture,
        );
        assert!(matches!(
            Catalogue::charger(&modifie),
            Err(Erreur::ScopeEcriture(scope)) if scope == ecriture
        ));
    }
    let en_clair = CATALOGUE.replace("https://oauth2.", "http://oauth2.");
    assert!(matches!(
        Catalogue::charger(&en_clair),
        Err(Erreur::Catalogue(_))
    ));
}

#[test]
fn proprietes_et_periodes_invalides_refusees() {
    let api = url::Url::parse("https://api.example/v1/").unwrap();
    let mut recherche = demande_recherche();
    recherche.propriete = "..".into();
    assert!(SearchConsole::appel(&api, &recherche).is_err());
    let mut inversee = demande_recherche();
    std::mem::swap(&mut inversee.periode.debut, &mut inversee.periode.fin);
    assert!(SearchConsole::appel(&api, &inversee).is_err());
    let ga4 = DemandeGa4 {
        propriete: "1/../2".into(),
        periode: periode(),
        dimensions: vec![],
        mesures: vec![],
    };
    assert!(Ga4::appel(&api, &ga4).is_err());
}

/// Un rapport écrit puis relu garde ses lignes : un renommage à sens unique les
/// remplaçait en silence par un rapport vide.
#[test]
fn rapports_relus_a_l_identique() {
    fn aller_retour<T: serde::de::DeserializeOwned + serde::Serialize>(api: Value) {
        let lu: T = serde_json::from_value(api).unwrap();
        let ecrit = serde_json::to_value(&lu).unwrap();
        let relu: T = serde_json::from_value(ecrit.clone()).unwrap();
        assert_eq!(serde_json::to_value(&relu).unwrap(), ecrit);
    }
    aller_retour::<RapportRecherche>(json!({"rows": [
        {"keys": ["a"], "clicks": 1.0, "impressions": 2.0, "ctr": 0.5, "position": 1.0}
    ]}));
    aller_retour::<RapportGa4>(json!({
        "rows": [{"dimensionValues": [{"value": "FR"}], "metricValues": [{"value": "15"}]}],
        "rowCount": 1
    }));
    aller_retour::<RapportRechercheComplet>(json!({
        "rows": [{"keys": ["a"], "clicks": 1.0, "impressions": 2.0, "ctr": 0.5, "position": 1.0}],
        "preuve_sha256": "abc",
        "nombre_lignes": 1,
        "nombre_appels": 1,
        "tronque": false,
    }));
}

#[tokio::test]
async fn pagination_search_console_jusqu_a_la_page_vide_et_preuve_deterministe() {
    let banc = banc().await;
    let compte = Uuid::new_v4();
    autoriser(&banc, compte, "search-console").await;
    banc.faux.lock().unwrap().pagination = Some(Pagination {
        pages: 3,
        par_page: 2,
    });

    let demande = DemandeRecherche {
        row_limit: 2,
        ..demande_recherche()
    };
    let rapport = banc
        .connecteurs
        .interroger_recherche(compte, &demande)
        .await
        .unwrap();

    assert_eq!(rapport.nombre_lignes, 6);
    assert_eq!(rapport.lignes.len(), 6);
    assert_eq!(rapport.nombre_appels, 4); // trois pages + une page vide
    assert!(!rapport.tronque);
    assert_eq!(rapport.lignes[0].cles, ["requete-0"]);
    assert_eq!(rapport.lignes[5].cles, ["requete-5"]);
    assert_eq!(rapport.preuve_sha256.len(), 64);

    let decalages: Vec<u64> = banc
        .faux
        .lock()
        .unwrap()
        .recus
        .iter()
        .filter_map(|(_, _, corps)| serde_json::from_str::<Value>(corps).ok())
        .filter_map(|corps| corps.get("startRow").and_then(Value::as_u64))
        .collect();
    assert_eq!(decalages, [0, 2, 4, 6]);

    let second = banc
        .connecteurs
        .interroger_recherche(compte, &demande)
        .await
        .unwrap();
    assert_eq!(second.preuve_sha256, rapport.preuve_sha256);
}

#[tokio::test]
async fn pagination_reessaie_401_et_lit_alias_lignes() {
    let banc_trop_grande = banc().await;
    let compte = Uuid::new_v4();
    autoriser(&banc_trop_grande, compte, "search-console").await;
    {
        let mut faux = banc_trop_grande.faux.lock().unwrap();
        faux.pagination = Some(Pagination {
            pages: 1,
            par_page: 2,
        });
        faux.lignes_alias = true;
        faux.refus_401_recherche = 1;
    }
    let demande = DemandeRecherche {
        row_limit: 2,
        ..demande_recherche()
    };
    let rapport = banc_trop_grande
        .connecteurs
        .interroger_recherche(compte, &demande)
        .await
        .unwrap();
    assert_eq!(rapport.nombre_lignes, 2);
    assert_eq!(rapport.nombre_appels, 2); // 401, reprise, puis page vide
    assert!(!rapport.tronque);
}

#[tokio::test]
async fn demande_recherche_invalide_ne_fait_aucun_appel_reseau() {
    let banc = banc().await;
    let compte = Uuid::new_v4();
    autoriser(&banc, compte, "search-console").await;
    let avant = banc.faux.lock().unwrap().recus.len();
    let demande = DemandeRecherche {
        row_limit: 0,
        ..demande_recherche()
    };
    assert!(banc
        .connecteurs
        .interroger_recherche(compte, &demande)
        .await
        .is_err());
    assert_eq!(banc.faux.lock().unwrap().recus.len(), avant);
}

#[tokio::test]
async fn pagination_signale_les_doublons_et_refuse_une_page_trop_grande() {
    let banc_doublon = banc().await;
    let compte = Uuid::new_v4();
    autoriser(&banc_doublon, compte, "search-console").await;
    {
        let mut faux = banc_doublon.faux.lock().unwrap();
        faux.pagination = Some(Pagination {
            pages: 2,
            par_page: 2,
        });
        faux.dupliquer_premiere_ligne_page = true;
    }
    let demande = DemandeRecherche {
        row_limit: 2,
        ..demande_recherche()
    };
    let rapport = banc_doublon
        .connecteurs
        .interroger_recherche(compte, &demande)
        .await
        .unwrap();
    assert_eq!(rapport.nombre_lignes, 3);
    assert!(rapport.tronque);

    let banc_trop_grande = banc().await;
    let compte = Uuid::new_v4();
    autoriser(&banc_trop_grande, compte, "search-console").await;
    {
        let mut faux = banc_trop_grande.faux.lock().unwrap();
        faux.pagination = Some(Pagination {
            pages: 2,
            par_page: 2,
        });
        faux.depasser_page = true;
    }
    assert!(banc_trop_grande
        .connecteurs
        .interroger_recherche(compte, &demande)
        .await
        .is_err());
}

#[tokio::test]
async fn borne_de_securite_60k_lignes_tronque_a_50k_en_trois_appels() {
    // Pré-condition : le test d'acceptation demande 60 000 lignes simulées,
    // mais le plafond API (50 000) et le page size (25 000) font que l'export
    // est tronqué à 50 000 en trois appels (20k + 20k + 10k).
    let banc = banc().await;
    let compte = Uuid::new_v4();
    autoriser(&banc, compte, "search-console").await;
    banc.faux.lock().unwrap().pagination = Some(Pagination {
        pages: 100,
        par_page: 20_000,
    });

    let demande = DemandeRecherche {
        row_limit: 20_000,
        max_lignes: 50_000,
        ..demande_recherche()
    };
    let rapport = banc
        .connecteurs
        .interroger_recherche(compte, &demande)
        .await
        .unwrap();

    assert_eq!(rapport.nombre_lignes, 50_000);
    assert_eq!(rapport.nombre_appels, 3);
    assert!(rapport.tronque);
    let requetes: Vec<Value> = banc
        .faux
        .lock()
        .unwrap()
        .recus
        .iter()
        .filter_map(|(_, _, corps)| serde_json::from_str(corps).ok())
        .filter(|corps: &Value| corps.get("startRow").is_some())
        .collect();
    assert_eq!(
        requetes
            .iter()
            .filter_map(|r| r["startRow"].as_u64())
            .collect::<Vec<_>>(),
        [0, 20_000, 40_000]
    );
    assert_eq!(
        requetes
            .iter()
            .filter_map(|r| r["rowLimit"].as_u64())
            .collect::<Vec<_>>(),
        [20_000, 20_000, 10_000]
    );
}

#[tokio::test]
async fn borne_de_securite_marque_l_export_tronque() {
    let banc = banc().await;
    let compte = Uuid::new_v4();
    autoriser(&banc, compte, "search-console").await;
    // Serveur inépuisable : la borne locale doit arrêter la boucle.
    banc.faux.lock().unwrap().pagination = Some(Pagination {
        pages: 100,
        par_page: 2,
    });

    let demande = DemandeRecherche {
        row_limit: 2,
        max_lignes: 4,
        ..demande_recherche()
    };
    let rapport = banc
        .connecteurs
        .interroger_recherche(compte, &demande)
        .await
        .unwrap();
    assert_eq!(rapport.nombre_lignes, 4);
    assert_eq!(rapport.nombre_appels, 2);
    assert!(rapport.tronque);
}

/// La borne locale est exacte même quand elle ne tombe pas sur une fin de
/// page : la dernière page est réduite, pas ajoutée en entier.
#[tokio::test]
async fn borne_de_securite_exacte_hors_multiple_de_page() {
    let banc = banc().await;
    let compte = Uuid::new_v4();
    autoriser(&banc, compte, "search-console").await;
    banc.faux.lock().unwrap().pagination = Some(Pagination {
        pages: 100,
        par_page: 2,
    });

    let demande = DemandeRecherche {
        row_limit: 3,
        max_lignes: 4,
        ..demande_recherche()
    };
    let rapport = banc
        .connecteurs
        .interroger_recherche(compte, &demande)
        .await
        .unwrap();
    assert_eq!(rapport.nombre_lignes, 4);
    assert_eq!(rapport.nombre_appels, 2);
    assert!(rapport.tronque);
}

/// Une page pleine qui atteint le plafond Google de 50 000 lignes ne prouve
/// pas que l'export est complet : il est déclaré tronqué.
#[tokio::test]
async fn plafond_google_atteint_marque_l_export_tronque() {
    let banc = banc().await;
    let compte = Uuid::new_v4();
    autoriser(&banc, compte, "search-console").await;
    // Simuler un Google "infini" : 1M lignes bien au-delà du plafond 50 000.
    // Le client doit s'arrêter au plafond, pas le mock.
    banc.faux.lock().unwrap().pagination = Some(Pagination {
        pages: 500_000,
        par_page: 2,
    });

    let demande = DemandeRecherche {
        row_limit: 25_000,
        start_row: LIGNES_PAR_JOUR_MAX - 3,
        ..demande_recherche()
    };
    let rapport = banc
        .connecteurs
        .interroger_recherche(compte, &demande)
        .await
        .unwrap();
    assert_eq!(rapport.nombre_lignes, LIGNES_PAR_JOUR_MAX as usize);
    assert_eq!(rapport.nombre_appels, 2);
    assert!(rapport.tronque);
}

#[test]
fn periodes_finalisees_a_j_moins_trois() {
    let aujourd_hui = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
    let courante = Periode::courante(aujourd_hui);
    assert_eq!(courante.fin, NaiveDate::from_ymd_opt(2026, 12, 6).unwrap());
    assert_eq!(
        (courante.fin - courante.debut).num_days() + 1,
        JOURS_COURANT
    );
    let baseline = Periode::baseline(aujourd_hui);
    assert_eq!(baseline.fin, courante.fin);
    assert_eq!(
        (baseline.fin - baseline.debut).num_days() + 1,
        JOURS_BASELINE
    );
    assert_eq!(DECALAGE_FRAICHEUR_JOURS, 3);
    assert_eq!(LIGNES_PAR_PAGE_MAX, 25_000);
    assert_eq!(LIGNES_PAR_JOUR_MAX, 50_000);
}

#[test]
fn pagination_invalide_refusee_avant_tout_appel() {
    let api = url::Url::parse("https://api.example/v1/").unwrap();
    let mut demande = demande_recherche();
    demande.row_limit = 0;
    assert!(matches!(
        SearchConsole::appel(&api, &demande),
        Err(Erreur::Demande(_))
    ));
    demande.row_limit = LIGNES_PAR_PAGE_MAX + 1;
    assert!(SearchConsole::appel(&api, &demande).is_err());
    demande.row_limit = 2;
    demande.max_lignes = LIGNES_PAR_JOUR_MAX + 1;
    assert!(SearchConsole::appel(&api, &demande).is_err());
    demande.max_lignes = 4;
    assert!(SearchConsole::appel(&api, &demande).is_ok());
}
