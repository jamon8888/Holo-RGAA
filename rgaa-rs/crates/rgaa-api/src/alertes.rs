//! Alertes de veille (F-VEI-4) : trois détecteurs purs et leur envoi par webhook signé.
//!
//! Les champs d'une [`Alerte`] sont privés : seuls les détecteurs en construisent, à partir
//! d'hôtes, d'identifiants de critère et d'URL sans identifiants, requête ni fragment. Aucun
//! texte libre (en-têtes, cookies, extraits HTML, justifications) ne part sur le réseau.
//! Contrôles déclarés dans `alertes.toml`.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use indexmap::IndexSet;
use rgaa_collecteur_domaine::{Collecte, Lecture};
use rgaa_core::{AuditBundle, CriterionStatus, QualifiedId};
use serde::Serialize;
use url::{Host, Url};

use crate::webhook;

pub const CONTROLE_CERTIFICAT: &str = "veille.certificat-expirant";
pub const CONTROLE_TRACEUR: &str = "veille.nouveau-traceur";
pub const CONTROLE_REGRESSION: &str = "veille.regression";
/// F-VEI-4 : « certificat < 30 jours ».
pub const PREAVIS_CERTIFICAT_JOURS: i64 = 30;

const ESSAIS_MAX: u32 = 3;
const DELAI: Duration = Duration::from_secs(10);
const ILLISIBLE: &str = "(illisible)";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Fait {
    CertificatExpirant {
        hote: String,
        expire_le: DateTime<Utc>,
    },
    NouveauTraceur {
        page: String,
        domaine: String,
    },
    Regression {
        page: String,
        critere: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Alerte {
    controle: &'static str,
    #[serde(flatten)]
    fait: Fait,
}

/// Issue d'un détecteur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Detection {
    /// La comparaison a eu lieu ; liste vide : rien à signaler.
    Evaluee(Vec<Alerte>),
    NonApplicable,
    /// Rien ne permet de conclure ; la raison reste locale, elle n'est jamais envoyée.
    ARevoir(String),
}

/// Entrée minimale du détecteur de traceurs, indépendante de l'inventaire F-AUD-7.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleveTraceurs {
    pub page: String,
    /// Domaines de traceurs observés ; `None` : la page n'a pas été observée.
    pub domaines: Option<BTreeSet<String>>,
}

pub struct Detecteurs;

impl Detecteurs {
    /// Certificat expiré ou expirant sous 30 jours à la date de la collecte.
    #[must_use]
    pub fn certificat(collecte: &Collecte) -> Detection {
        let certificat = match &collecte.preuve.certificat {
            Lecture::Lue(certificat) => certificat,
            Lecture::NonApplicable => return Detection::NonApplicable,
            Lecture::Echec(raison) => return Detection::ARevoir(raison.clone()),
        };
        let reste = certificat.pas_apres - collecte.collectee_le;
        let alerte = (reste < TimeDelta::days(PREAVIS_CERTIFICAT_JOURS)).then(|| Alerte {
            controle: CONTROLE_CERTIFICAT,
            fait: Fait::CertificatExpirant {
                hote: hote(&certificat.hote).unwrap_or_else(|| ILLISIBLE.into()),
                expire_le: certificat.pas_apres,
            },
        });
        Detection::Evaluee(alerte.into_iter().collect())
    }

    /// Domaines de traceurs présents dans `apres` et absents de `avant`.
    #[must_use]
    pub fn nouveaux_traceurs(avant: Option<&ReleveTraceurs>, apres: &ReleveTraceurs) -> Detection {
        let Some(avant) = avant else {
            return Detection::NonApplicable;
        };
        if avant.page != apres.page {
            return Detection::ARevoir("les deux relevés ne portent pas sur la même page".into());
        }
        let (Some(anciens), Some(actuels)) = (&avant.domaines, &apres.domaines) else {
            return Detection::ARevoir("page non observée à l'un des deux passages".into());
        };
        let normaliser = |domaines: &BTreeSet<String>| {
            domaines
                .iter()
                .map(|domaine| hote(domaine))
                .collect::<Option<BTreeSet<_>>>()
        };
        let (Some(anciens), Some(actuels)) = (normaliser(anciens), normaliser(actuels)) else {
            return Detection::ARevoir("un relevé contient autre chose qu'un nom d'hôte".into());
        };
        Detection::Evaluee(
            actuels
                .difference(&anciens)
                .map(|domaine| Alerte {
                    controle: CONTROLE_TRACEUR,
                    fait: Fait::NouveauTraceur {
                        page: page_sans_secret(&apres.page),
                        domaine: domaine.clone(),
                    },
                })
                .collect(),
        )
    }

    /// Critères et constats passés de conforme à non conforme entre deux passages.
    ///
    /// Les scanners ne rapportent que des violations : la conformité d'un critère RGAA se lit
    /// dans `criteria`, celle d'un constat explicite dans [`rgaa_remediation::compare`].
    #[must_use]
    pub fn regressions(avant: Option<&AuditBundle>, apres: &AuditBundle) -> Detection {
        let Some(avant) = avant else {
            return Detection::NonApplicable;
        };
        let anciens: HashMap<_, _> = criteres(avant).collect();
        let mut comparable = false;
        let mut non_reevalue = false;
        let mut regressions = IndexSet::new();
        for (cle, statut) in criteres(apres) {
            let Some(ancien) = anciens.get(&cle) else {
                continue;
            };
            if !concluant(statut) {
                non_reevalue |= **ancien == CriterionStatus::Pass;
            } else if concluant(ancien) {
                comparable = true;
                if **ancien == CriterionStatus::Pass && *statut == CriterionStatus::Fail {
                    regressions.insert((cle.0, identifiant(cle.1)));
                }
            }
        }
        let ecarts = rgaa_remediation::compare(avant, apres);
        // Dans `resolved_findings`, seul `Pass` est une correction relue ; un constat disparu
        // y garde son ancien statut et ne prouve pas que la page a été revue.
        comparable |= !ecarts.regressions.is_empty()
            || ecarts.unchanged.iter().any(|c| concluant(&c.status))
            || ecarts
                .resolved_findings
                .iter()
                .any(|c| c.status == CriterionStatus::Pass);
        for constat in &ecarts.regressions {
            let critere = constat.criterion_id.as_ref().map_or_else(
                || identifiant(&constat.rule),
                |id| id.finding_wire_id().into_owned(),
            );
            regressions.insert((constat.url.as_str(), critere));
        }
        if regressions.is_empty() && non_reevalue {
            return Detection::ARevoir("un critère conforme n'a pas pu être réévalué".into());
        }
        if !comparable {
            return Detection::ARevoir("aucun critère comparable entre les deux passages".into());
        }
        Detection::Evaluee(
            regressions
                .into_iter()
                .map(|(page, critere)| Alerte {
                    controle: CONTROLE_REGRESSION,
                    fait: Fait::Regression {
                        page: page_sans_secret(page),
                        critere,
                    },
                })
                .collect(),
        )
    }
}

fn concluant(statut: &CriterionStatus) -> bool {
    matches!(
        statut,
        CriterionStatus::Pass | CriterionStatus::Fail | CriterionStatus::NotApplicable
    )
}

/// `((page, critère), statut)` ; les critères de site sont rattachés à l'URL du bundle.
fn criteres(bundle: &AuditBundle) -> impl Iterator<Item = ((&str, &str), &CriterionStatus)> {
    let site = bundle
        .site_criteria
        .iter()
        .map(|c| (bundle.url.as_str(), c));
    bundle
        .pages
        .iter()
        .flat_map(|page| page.criteria.iter().map(|c| (page.url.as_str(), c)))
        .chain(site)
        .map(|(url, c)| ((url, c.criterion_id.as_str()), &c.status))
}

fn identifiant(brut: &str) -> String {
    brut.parse::<QualifiedId>()
        .map_or_else(|_| ILLISIBLE.into(), |id| id.finding_wire_id().into_owned())
}

fn hote(brut: &str) -> Option<String> {
    Host::parse(brut.trim_end_matches('.'))
        .ok()
        .map(|h| h.to_string())
}

// shortcut: le chemin est conservé pour situer la page ; un jeton placé dans le chemin partirait
// avec. À masquer si la veille s'étend à des pages non publiques (F-VEI-1 : pages publiques).
fn page_sans_secret(brute: &str) -> String {
    match Url::parse(brute) {
        Ok(mut url) if url.has_host() => {
            // N'échouent que sur une URL sans hôte, exclue ci-dessus.
            let _ = url.set_username("");
            let _ = url.set_password(None);
            url.set_query(None);
            url.set_fragment(None);
            url.into()
        }
        _ => ILLISIBLE.into(),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LivraisonError {
    #[error("URL de webhook refusée : HTTPS public, sans identifiants, exigé")]
    UrlRefusee,
    #[error("secret de webhook vide")]
    SecretVide,
    #[error("client HTTP : {0}")]
    Client(String),
    #[error("sérialisation des alertes : {0}")]
    Serialisation(#[from] serde_json::Error),
    #[error("webhook non livré après {essais} essai(s) : {raison}")]
    NonLivre { essais: u32, raison: String },
}

pub struct LivraisonAlertes;

impl LivraisonAlertes {
    /// Poste `{"alertes": [...]}`, signé comme les webhooks de lot (`docs/batch-webhooks.md`).
    /// Au plus trois essais ; liste vide : aucun envoi.
    pub async fn envoyer(
        url: &str,
        secret: &[u8],
        alertes: &[Alerte],
    ) -> Result<(), LivraisonError> {
        if !url.starts_with("https://") || !rgaa_spider::public_http_url(url) {
            return Err(LivraisonError::UrlRefusee);
        }
        let client = shared_client()?;
        livrer(client, url, secret, alertes, Duration::from_secs(1)).await
    }
}

fn client() -> reqwest_egress::ClientBuilder {
    // Un proxy ou une redirection contourneraient la garde réseau.
    reqwest_egress::Client::builder()
        .no_proxy()
        .redirect(reqwest_egress::redirect::Policy::none())
        .timeout(DELAI)
}

/// Client partagé entre envois (pool de connexions, cache DNS, sessions TLS).
/// Construit une fois ; un échec de construction est renvoyé tel quel.
fn shared_client() -> Result<&'static reqwest_egress::Client, LivraisonError> {
    static CLIENT: OnceLock<reqwest_egress::Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client);
    }
    let client = client()
        .dns_resolver(Arc::new(rgaa_spider::PublicResolver))
        .build()
        .map_err(|e| LivraisonError::Client(e.to_string()))?;
    Ok(CLIENT.get_or_init(|| client))
}

async fn livrer(
    client: &reqwest_egress::Client,
    url: &str,
    secret: &[u8],
    alertes: &[Alerte],
    pause: Duration,
) -> Result<(), LivraisonError> {
    if secret.is_empty() {
        return Err(LivraisonError::SecretVide);
    }
    if alertes.is_empty() {
        return Ok(());
    }
    let corps = serde_json::to_vec(&serde_json::json!({ "alertes": alertes }))?;
    let mut essais = 1;
    loop {
        // Resigné à chaque essai : l'horodatage doit rester dans la fenêtre anti-rejeu.
        let signature = webhook::sign(secret, Utc::now().timestamp().unsigned_abs(), &corps);
        let envoi = client
            .post(url)
            .header("content-type", "application/json")
            .header(webhook::SIGNATURE_HEADER, signature)
            .body(corps.clone())
            .send()
            .await;
        let (raison, passager) = match envoi {
            Ok(reponse) if reponse.status().is_success() => return Ok(()),
            Ok(reponse) => {
                let statut = reponse.status();
                (
                    format!("statut {statut}"),
                    statut.is_server_error() || statut.as_u16() == 429,
                )
            }
            // L'URL d'un webhook porte souvent un jeton : elle ne doit pas finir dans un journal.
            Err(erreur) => (erreur.without_url().to_string(), true),
        };
        if !passager || essais == ESSAIS_MAX {
            return Err(LivraisonError::NonLivre { essais, raison });
        }
        tokio::time::sleep(pause * essais).await;
        essais += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webhook::{verify, SignatureError, MAX_TIMESTAMP_SKEW_SECS, SIGNATURE_HEADER};
    use axum::{body::Bytes, http::HeaderMap, http::StatusCode, routing::post, Router};
    use rgaa_collecteur_domaine::{Certificat, Preuve};
    use rgaa_core::{Finding, PageAudit};
    use std::sync::Mutex;

    const SECRET: &[u8] = b"secret-de-test";

    fn collecte(certificat: Lecture<Certificat>) -> Collecte {
        Collecte {
            preuve: Preuve {
                url: "https://exemple.fr/".into(),
                domaine: Some("exemple.fr".into()),
                resolveur: "simulé".into(),
                spf: Lecture::NonApplicable,
                dmarc: Lecture::NonApplicable,
                mx: Lecture::NonApplicable,
                certificat,
                http: Lecture::NonApplicable,
            },
            sha256: String::new(),
            collectee_le: DateTime::UNIX_EPOCH,
        }
    }

    fn expirant_dans(duree: TimeDelta) -> Collecte {
        collecte(Lecture::Lue(Certificat {
            hote: "exemple.fr".into(),
            emetteur: "CN=Test".into(),
            pas_avant: DateTime::UNIX_EPOCH,
            pas_apres: DateTime::UNIX_EPOCH + duree,
            san: vec![],
        }))
    }

    fn releve(domaines: Option<&[&str]>) -> ReleveTraceurs {
        ReleveTraceurs {
            page: "https://exemple.fr/".into(),
            domaines: domaines.map(|d| d.iter().map(|s| (*s).to_owned()).collect()),
        }
    }

    fn bundle(url: &str, statut: CriterionStatus) -> AuditBundle {
        let mut bundle = AuditBundle::new("a", url, Default::default());
        bundle.pages.push(PageAudit {
            page_id: "page-0".into(),
            url: url.into(),
            title: None,
            criteria: vec![serde_json::from_value(serde_json::json!({
                "criterion_id": "1.1",
                "title": "Images",
                "classification": "Deterministe",
                "status": statut,
                "violations": [],
                "confidence": null,
                "justification": "jeton=abc",
                "source": "test",
            }))
            .unwrap()],
            findings: vec![],
            errors: vec![],
            completed: true,
            duration_ms: 0,
        });
        bundle
    }

    fn json(detection: &Detection) -> serde_json::Value {
        match detection {
            Detection::Evaluee(alertes) => serde_json::to_value(alertes).unwrap(),
            autre => panic!("évaluation attendue, obtenu {autre:?}"),
        }
    }

    #[test]
    fn certificat_sous_trente_jours() {
        let sous =
            Detecteurs::certificat(&expirant_dans(TimeDelta::days(30) - TimeDelta::seconds(1)));
        assert_eq!(
            json(&sous),
            serde_json::json!([{
                "controle": CONTROLE_CERTIFICAT,
                "type": "certificat_expirant",
                "hote": "exemple.fr",
                "expire_le": "1970-01-30T23:59:59Z",
            }])
        );
        let expire = Detecteurs::certificat(&expirant_dans(TimeDelta::days(-1)));
        assert_eq!(json(&expire).as_array().unwrap().len(), 1);
        let a_trente_jours = Detecteurs::certificat(&expirant_dans(TimeDelta::days(30)));
        assert_eq!(a_trente_jours, Detection::Evaluee(vec![]));
        assert_eq!(
            Detecteurs::certificat(&collecte(Lecture::NonApplicable)),
            Detection::NonApplicable
        );
        assert_eq!(
            Detecteurs::certificat(&collecte(Lecture::Echec("délai".into()))),
            Detection::ARevoir("délai".into())
        );
    }

    #[test]
    fn nouveau_traceur() {
        let avant = releve(Some(&["connu.test"]));
        let apres = releve(Some(&["connu.test", "Nouveau.test"]));
        assert_eq!(
            json(&Detecteurs::nouveaux_traceurs(Some(&avant), &apres)),
            serde_json::json!([{
                "controle": CONTROLE_TRACEUR,
                "type": "nouveau_traceur",
                "page": "https://exemple.fr/",
                "domaine": "nouveau.test",
            }])
        );
        assert_eq!(
            Detecteurs::nouveaux_traceurs(Some(&apres), &avant),
            Detection::Evaluee(vec![])
        );
        assert_eq!(
            Detecteurs::nouveaux_traceurs(None, &apres),
            Detection::NonApplicable
        );
        for illisible in [releve(None), releve(Some(&["t.test/px?jeton=abc"]))] {
            assert!(matches!(
                Detecteurs::nouveaux_traceurs(Some(&avant), &illisible),
                Detection::ARevoir(_)
            ));
        }
    }

    #[test]
    fn regression_sans_secret() {
        let url = "https://u:motdepasse@exemple.fr/page?jeton=abc#ancre";
        let avant = bundle(url, CriterionStatus::Pass);
        let apres = bundle(url, CriterionStatus::Fail);
        assert_eq!(
            json(&Detecteurs::regressions(Some(&avant), &apres)),
            serde_json::json!([{
                "controle": CONTROLE_REGRESSION,
                "type": "regression",
                "page": "https://exemple.fr/page",
                "critere": "1.1",
            }])
        );
        assert_eq!(
            Detecteurs::regressions(Some(&apres), &avant),
            Detection::Evaluee(vec![])
        );
        assert_eq!(
            Detecteurs::regressions(None, &apres),
            Detection::NonApplicable
        );
        let ailleurs = bundle("https://exemple.fr/autre", CriterionStatus::Fail);
        assert!(matches!(
            Detecteurs::regressions(Some(&avant), &ailleurs),
            Detection::ARevoir(_)
        ));
    }

    #[test]
    fn passage_non_concluant_a_revoir() {
        let url = "https://exemple.fr/";
        let conforme = bundle(url, CriterionStatus::Pass);
        let erreur = bundle(url, CriterionStatus::Error);
        let a_revoir = |avant, apres| {
            matches!(
                Detecteurs::regressions(Some(avant), apres),
                Detection::ARevoir(_)
            )
        };
        assert!(a_revoir(&conforme, &erreur));
        assert!(a_revoir(&erreur, &conforme));

        // Un autre critère comparable ne masque pas le critère conforme non réévalué.
        let (mut avant, mut apres) = (conforme.clone(), erreur.clone());
        for passage in [&mut avant, &mut apres] {
            let mut autre = passage.pages[0].criteria[0].clone();
            autre.criterion_id = "1.2".into();
            autre.status = CriterionStatus::Fail;
            passage.pages[0].criteria.push(autre);
        }
        assert!(a_revoir(&avant, &apres));
    }

    #[test]
    fn regression_d_un_constat_explicite() {
        let avec = |statut| {
            let mut bundle = AuditBundle::new("a", "https://exemple.fr/", Default::default());
            let mut constat = Finding::new("f");
            constat.rule = "image-alt".into();
            constat.url = "https://exemple.fr/".into();
            constat.target = "#img".into();
            constat.status = statut;
            bundle.findings.push(constat);
            bundle
        };
        let detection = Detecteurs::regressions(
            Some(&avec(CriterionStatus::Pass)),
            &avec(CriterionStatus::Fail),
        );
        assert_eq!(json(&detection)[0]["critere"], "image-alt");

        let corrige = Detecteurs::regressions(
            Some(&avec(CriterionStatus::Fail)),
            &avec(CriterionStatus::Pass),
        );
        assert_eq!(corrige, Detection::Evaluee(vec![]));
        let disparu = AuditBundle::new("a", "https://exemple.fr/", Default::default());
        assert!(matches!(
            Detecteurs::regressions(Some(&avec(CriterionStatus::Fail)), &disparu),
            Detection::ARevoir(_)
        ));
    }

    type Recus = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

    async fn serveur(statut: StatusCode) -> (String, Recus) {
        let recus = Recus::default();
        let journal = recus.clone();
        let application = Router::new().route(
            "/",
            post(move |en_tetes: HeaderMap, corps: Bytes| async move {
                let signature = en_tetes[SIGNATURE_HEADER].to_str().unwrap().to_owned();
                journal.lock().unwrap().push((signature, corps.to_vec()));
                statut
            }),
        );
        let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", ecoute.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(ecoute, application).await.unwrap() });
        (url, recus)
    }

    async fn envoi_local(url: &str, secret: &[u8]) -> Result<(), LivraisonError> {
        let Detection::Evaluee(alertes) =
            Detecteurs::certificat(&expirant_dans(TimeDelta::days(1)))
        else {
            panic!("fixture non évaluée");
        };
        let client = client().build().unwrap();
        livrer(&client, url, secret, &alertes, Duration::ZERO).await
    }

    #[tokio::test]
    async fn signature_verifiee_alteree_perimee() {
        let (url, recus) = serveur(StatusCode::NO_CONTENT).await;
        envoi_local(&url, SECRET).await.unwrap();
        let (signature, mut corps) = recus.lock().unwrap().pop().unwrap();
        let maintenant = Utc::now().timestamp().unsigned_abs();
        let verifier = |corps: &[u8], quand| verify(SECRET, Some(&signature), corps, quand);

        assert_eq!(verifier(&corps, maintenant), Ok(()));
        assert!(matches!(
            verifier(&corps, maintenant + MAX_TIMESTAMP_SKEW_SECS + 5),
            Err(SignatureError::StaleTimestamp { .. })
        ));
        corps[0] ^= 1;
        assert_eq!(verifier(&corps, maintenant), Err(SignatureError::Mismatch));
    }

    #[tokio::test]
    async fn reessais_bornes() {
        for (statut, attendus) in [
            (StatusCode::SERVICE_UNAVAILABLE, 3),
            (StatusCode::TOO_MANY_REQUESTS, 3),
            (StatusCode::BAD_REQUEST, 1),
            (StatusCode::FOUND, 1),
        ] {
            let (url, recus) = serveur(statut).await;
            let issue = envoi_local(&url, SECRET).await;
            assert!(
                matches!(issue, Err(LivraisonError::NonLivre { essais, .. }) if essais == attendus),
                "{statut}"
            );
            assert_eq!(recus.lock().unwrap().len(), attendus as usize, "{statut}");
        }
    }

    #[tokio::test]
    async fn refus_avant_tout_envoi() {
        for url in [
            "http://exemple.fr/",
            "https://127.0.0.1/",
            "https://u:p@exemple.fr/",
        ] {
            let issue = LivraisonAlertes::envoyer(url, SECRET, &[]).await;
            assert!(matches!(issue, Err(LivraisonError::UrlRefusee)), "{url}");
        }
        let (url, recus) = serveur(StatusCode::OK).await;
        assert!(matches!(
            envoi_local(&url, b"").await,
            Err(LivraisonError::SecretVide)
        ));
        assert!(recus.lock().unwrap().is_empty());
    }

    #[test]
    fn controles_declares_en_donnees() {
        // Les `capture` désignent du code réel : les références ci-dessous ne compilent plus
        // si une cible est renommée, et `type_name` vérifie l'orthographe des chemins de types.
        let _ = rgaa_collecteur_domaine::CollecteurDomaine::collecter::<
            rgaa_collecteur_domaine::ResolveurPublic,
        >;
        assert_eq!(
            std::any::type_name::<ReleveTraceurs>(),
            "rgaa_api::alertes::ReleveTraceurs"
        );
        assert_eq!(
            std::any::type_name::<rgaa_core::AuditBundle>(),
            "rgaa_core::audit_bundle::AuditBundle"
        );
        let attendus: &[(&str, &str)] = &[
            (
                CONTROLE_CERTIFICAT,
                "rgaa_collecteur_domaine::CollecteurDomaine::collecter",
            ),
            (CONTROLE_TRACEUR, "rgaa_api::alertes::ReleveTraceurs"),
            (CONTROLE_REGRESSION, "rgaa_core::AuditBundle"),
        ];
        let donnees: toml::Table = include_str!("../alertes.toml").parse().unwrap();
        let controles = donnees["controles"].as_array().unwrap();
        let ids: Vec<_> = controles
            .iter()
            .map(|c| c["id"].as_str().unwrap())
            .collect();
        assert_eq!(
            ids,
            [CONTROLE_CERTIFICAT, CONTROLE_TRACEUR, CONTROLE_REGRESSION]
        );
        assert_eq!(
            controles[0]["seuils"][0]["valeur"].as_integer(),
            Some(PREAVIS_CERTIFICAT_JOURS)
        );
        for controle in controles {
            let id = controle["id"].as_str().unwrap();
            let capture = controle["capture"].as_str().unwrap();
            let attendu = attendus
                .iter()
                .find(|(id_attendu, _)| *id_attendu == id)
                .map(|(_, capture)| *capture)
                .expect("contrôle inconnu dans alertes.toml");
            assert_eq!(capture, attendu, "capture du contrôle {id}");
        }
    }
}
