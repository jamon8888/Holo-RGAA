use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::Mutex,
};

use chrono::NaiveDate;
use rgaa_collecteur_depot::*;
use rgaa_core::CriterionStatus;
use serde_json::{json, Value};

fn fixture(nom: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(nom)
}

fn date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 7).unwrap()
}

/// Client injecté : enregistre chaque requête sortante et signale `vue` comme vulnérable.
#[derive(Default)]
struct Espion(Mutex<Vec<Value>>);

impl ClientHttp for Espion {
    async fn poster(&self, url: &str, corps: &Value) -> Result<Value, String> {
        assert_eq!(url, URL_OSV);
        self.0.lock().unwrap().push(corps.clone());
        let resultats: Vec<Value> = corps["queries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| match q["package"]["name"].as_str() {
                Some("vue") if q["page_token"].is_null() => {
                    json!({"vulns": [{"id": "TEST-2"}], "next_page_token": "p2"})
                }
                Some("vue") => json!({"vulns": [{"id": "TEST-1"}]}),
                _ => json!({}),
            })
            .collect();
        Ok(json!({ "results": resultats }))
    }
}

/// `écosystème:nom version D|T`, suivi de `autre` hors registre public.
fn lignes(inventaire: &Inventaire) -> Vec<String> {
    inventaire
        .dependances
        .iter()
        .map(|d| {
            format!(
                "{}:{} {} {}{}",
                serde_json::to_value(d.ecosysteme)
                    .unwrap()
                    .as_str()
                    .unwrap(),
                d.nom,
                d.version.as_deref().unwrap_or("-"),
                if d.directe { "D" } else { "T" },
                if d.origine == Origine::Autre {
                    " autre"
                } else {
                    ""
                },
            )
        })
        .collect()
}

fn statut(rapport: &Rapport, id: &str) -> CriterionStatus {
    let controle = rapport.controles.iter().find(|c| c.id == id).unwrap();
    controle.statut.clone()
}

#[test]
fn depot_rust() {
    let inventaire = CollecteurDepot::inventorier(&fixture("rust")).unwrap();
    assert_eq!(
        lignes(&inventaire),
        [
            "cargo:libc 0.2.150 T",
            "cargo:outil 0.1.0 D autre",
            "cargo:prive 0.3.0 D autre",
            "cargo:rand 0.7.3 D",
            "cargo:rand 0.8.5 D",
            "cargo:serde 1.0.200 D",
            "cargo:tempfile 3.10.1 D",
        ]
    );
    assert_eq!(inventaire.fichiers.len(), 4);
    assert!(inventaire.lacunes.is_empty(), "{:?}", inventaire.lacunes);
}

#[test]
fn depot_node() {
    let inventaire = CollecteurDepot::inventorier(&fixture("node")).unwrap();
    assert_eq!(
        lignes(&inventaire),
        [
            "npm:angular 1.8.3 D",
            "npm:csstype 3.1.3 T",
            "npm:interne - D autre",
            "npm:left-pad 1.3.0 D",
            "npm:typescript 5.4.5 D",
            "npm:vue 2.7.16 D",
        ]
    );
    assert!(inventaire.lacunes.is_empty(), "{:?}", inventaire.lacunes);
}

#[test]
fn depot_mixte_python_php_java() {
    let inventaire = CollecteurDepot::inventorier(&fixture("mixte")).unwrap();
    assert_eq!(
        lignes(&inventaire),
        [
            "composer:laravel/framework 11.9.2 D",
            "composer:php - D autre",
            "composer:phpunit/phpunit 10.5.20 D",
            "composer:psr/log 3.0.0 T",
            "composer:symfony/framework-bundle 6.4.8 D",
            "maven:com.fasterxml.jackson.core:jackson-databind 2.17.1 D",
            "maven:junit:junit - D",
            "maven:org.slf4j:slf4j-api 2.0.13 D",
            "pip:./paquet_local - D autre",
            "pip:celery 5.4.0 D",
            "pip:django 3.2.25 D",
            "pip:httpx - D",
            "pip:outil - D autre",
            "pip:pillow 10.3.0 D",
            "pip:pytest 8.2.0 D",
            "pip:python - D autre",
            "pip:pyyaml 6.0.1 D",
            "pip:requests - D",
        ]
    );
    assert!(inventaire.lacunes.is_empty(), "{:?}", inventaire.lacunes);
}

#[tokio::test]
async fn sans_mandat_zero_requete() {
    for depot in ["rust", "node", "mixte"] {
        let espion = Espion::default();
        let rapport = auditer(&fixture(depot), Mandat::default(), &espion, date())
            .await
            .unwrap();
        assert!(espion.0.lock().unwrap().is_empty(), "{depot}");
        assert_eq!(rapport.vulnerabilites, RequeteVulnerabilites::NonAutorisee);
        assert_eq!(
            statut(&rapport, "depot.vulnerabilites"),
            CriterionStatus::NeedsReview
        );
        assert_eq!(rapport.preuves.len(), 1);
        assert_eq!(rapport.notes, [NOTE_CRA]);
    }
}

#[tokio::test]
async fn avec_mandat_seuls_les_paquets_publics_partent() {
    let mandat = Mandat {
        vulnerabilites_tierces: true,
    };
    let espion = Espion::default();
    let rapport = auditer(&fixture("rust"), mandat, &espion, date())
        .await
        .unwrap();
    let envoye = serde_json::to_string(&*espion.0.lock().unwrap()).unwrap();
    assert!(envoye.contains("crates.io"));
    assert!(!envoye.contains("prive") && !envoye.contains("outil"));
    assert_eq!(
        statut(&rapport, "depot.vulnerabilites"),
        CriterionStatus::NeedsReview,
        "des paquets privés n'ont pas été interrogés"
    );

    let espion = Espion::default();
    let rapport = auditer(&fixture("node"), mandat, &espion, date())
        .await
        .unwrap();
    assert_eq!(espion.0.lock().unwrap().len(), 2, "pagination suivie");
    let RequeteVulnerabilites::Faite { vulnerabilites, .. } = &rapport.vulnerabilites else {
        panic!("{:?}", rapport.vulnerabilites);
    };
    assert_eq!(vulnerabilites.len(), 1);
    assert_eq!(vulnerabilites[0].ids, ["TEST-1", "TEST-2"]);
    assert_eq!(
        statut(&rapport, "depot.vulnerabilites"),
        CriterionStatus::Fail
    );
    assert_eq!(rapport.preuves.len(), 2);
}

#[tokio::test]
async fn fin_de_vie_detectee_depuis_le_fichier_de_donnees() {
    let rapport = auditer(
        &fixture("mixte"),
        Mandat::default(),
        &Espion::default(),
        date(),
    )
    .await
    .unwrap();
    let etat = |produit: &str| {
        let constat = rapport.fins_de_vie.iter().find(|c| c.produit == produit);
        let constat = constat.unwrap();
        (constat.etat, constat.fin.clone(), constat.source.clone())
    };
    assert_eq!(
        etat("pip:django"),
        (
            EtatFin::Depassee,
            Some("2024-04-01".into()),
            Some("https://www.djangoproject.com/download/".into())
        )
    );
    assert_eq!(etat("composer:laravel/framework").0, EtatFin::Depassee);
    assert_eq!(
        etat("composer:symfony/framework-bundle").0,
        EtatFin::Maintenue
    );
    assert_eq!(
        etat("composer:php").0,
        EtatFin::ARevoir,
        "version non déterminée"
    );
    assert_eq!(statut(&rapport, "depot.fin_de_vie"), CriterionStatus::Fail);
    assert_eq!(statut(&rapport, "depot.inventaire"), CriterionStatus::Pass);
    assert_eq!(
        statut(&rapport, "depot.criticite"),
        CriterionStatus::NeedsReview
    );
    assert_eq!(rapport.controles.len(), controles().unwrap().len());
}

#[test]
fn precision_au_mois_et_ligne_sans_source() {
    let inventaire = CollecteurDepot::inventorier(&fixture("node")).unwrap();
    let table = FinsDeVie::embarquee().unwrap();
    let etat = |annee, mois, jour| {
        let date = NaiveDate::from_ymd_opt(annee, mois, jour).unwrap();
        let constats = table.evaluer(&inventaire, date);
        constats
            .iter()
            .find(|c| c.produit == "npm:angular")
            .unwrap()
            .etat
    };
    assert_eq!(etat(2021, 12, 31), EtatFin::Maintenue);
    assert_eq!(etat(2022, 1, 15), EtatFin::ARevoir);
    assert_eq!(etat(2022, 2, 1), EtatFin::Depassee);

    let sans_source = "schema_version = 1\nreleve_le = \"2026-12-06\"\n\
        fins = [{ produit = \"npm:x\", version = \"1\", fin = \"2020-01-01\", source = \"\" }]";
    assert!(FinsDeVie::charger(sans_source).is_err());
}

#[tokio::test]
async fn depot_vide_non_applicable_et_manifeste_illisible_a_revoir() {
    let depot = tempfile::tempdir().unwrap();
    let rapport = auditer(depot.path(), Mandat::default(), &Espion::default(), date())
        .await
        .unwrap();
    assert!(rapport
        .controles
        .iter()
        .all(|c| c.statut == CriterionStatus::NotApplicable));

    fs::write(depot.path().join("package.json"), "{").unwrap();
    fs::write(depot.path().join("yarn.lock"), "").unwrap();
    fs::create_dir(depot.path().join("node_modules")).unwrap();
    fs::write(depot.path().join("node_modules/package.json"), "{}").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(fixture("mixte/api/pom.xml"), depot.path().join("pom.xml")).unwrap();
    let rapport = auditer(depot.path(), Mandat::default(), &Espion::default(), date())
        .await
        .unwrap();
    assert!(rapport.inventaire.dependances.is_empty());
    assert_eq!(rapport.inventaire.fichiers.len(), 1);
    assert_eq!(
        rapport.inventaire.lacunes.len(),
        if cfg!(unix) { 3 } else { 2 }
    );
    assert!(rapport
        .controles
        .iter()
        .all(|c| c.statut == CriterionStatus::NeedsReview));
}

#[test]
fn inventaire_deterministe_hache_et_sans_secret() {
    let un = CollecteurDepot::inventorier(&fixture("rust")).unwrap();
    let deux = CollecteurDepot::inventorier(&fixture("rust")).unwrap();
    assert_eq!(un.preuve().unwrap(), deux.preuve().unwrap());
    assert!(un.preuve().unwrap().hash.starts_with("sha256:"));
    for depot in ["rust", "mixte"] {
        let inventaire = CollecteurDepot::inventorier(&fixture(depot)).unwrap();
        let json = serde_json::to_string(&inventaire).unwrap();
        assert!(!json.contains("jeton-secret"), "{depot}");
    }
}

#[tokio::test]
async fn client_reel_contre_un_serveur_local() {
    let ecoute = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", ecoute.local_addr().unwrap());
    let serveur = std::thread::spawn(move || {
        for reponse in ["200 OK", "500 Internal Server Error"] {
            let (mut flux, _) = ecoute.accept().unwrap();
            let mut tampon = [0; 4096];
            let mut recu = Vec::new();
            while !recu.ends_with(b"{\"queries\":[]}") {
                let lus = flux.read(&mut tampon).unwrap();
                assert!(lus > 0);
                recu.extend_from_slice(&tampon[..lus]);
            }
            write!(
                flux,
                "HTTP/1.1 {reponse}\r\ncontent-type: application/json\r\n\
                 content-length: 14\r\nconnection: close\r\n\r\n{{\"results\":[]}}"
            )
            .unwrap();
        }
    });
    let client = ClientReqwest::new().unwrap();
    let corps = json!({ "queries": [] });
    assert_eq!(
        client.poster(&url, &corps).await.unwrap(),
        json!({ "results": [] })
    );
    assert!(client.poster(&url, &corps).await.is_err());
    serveur.join().unwrap();
}
