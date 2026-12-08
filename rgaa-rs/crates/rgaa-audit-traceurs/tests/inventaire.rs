use std::collections::HashMap;

use rgaa_audit_traceurs::{
    empreinte_requete, traceur_connu, Inventaire, Nature, TraceursAuditor, CONTROLE_ID,
};
use rgaa_core::CriterionStatus;
use rgaa_obscura::{CapturedCookie, NetworkCapture, NetworkRequest};

fn requete(url: &str, resource_type: &str, third_party: bool) -> NetworkRequest {
    NetworkRequest {
        id: url.to_owned(),
        url: url.to_owned(),
        status: Some(200),
        resource_type: Some(resource_type.to_owned()),
        transferred_bytes: None,
        decoded_bytes: Some(10),
        third_party,
        response_headers: HashMap::new(),
    }
}

fn page(tiers: &[&str]) -> NetworkCapture {
    let mut requests = vec![
        requete("http://127.0.0.1/", "Document", false),
        requete("http://127.0.0.1/style.css", "Stylesheet", false),
    ];
    requests.extend(tiers.iter().map(|url| requete(url, "Script", true)));
    NetworkCapture {
        requests,
        cookies: Some(Vec::new()),
    }
}

fn categories(inventaire: &Inventaire) -> Vec<Option<&str>> {
    inventaire
        .requetes_tierces
        .iter()
        .map(|r| match r.nature {
            Nature::TraceurConnu(t) => Some(t.categorie),
            Nature::TiersInconnu => None,
        })
        .collect()
}

#[test]
fn page_sans_traceur_passe() {
    let inventaire = TraceursAuditor::auditer(&page(&[]));
    assert_eq!(inventaire.statut, CriterionStatus::Pass);
    assert!(inventaire.requetes_tierces.is_empty());
    assert!(inventaire.empreinte_capture.starts_with("sha256:"));
    // Sans aucun constat, le verdict dit quelles versions des listes il a consultées.
    assert_eq!(inventaire.listes.len(), 6);
    assert!(inventaire
        .listes
        .iter()
        .all(|l| l.starts_with("https://github.com/easylist/easylist/blob/")));
}

#[test]
fn domaine_liste_donne_un_constat_avec_categorie_et_preuve() {
    let capture = page(&[
        "https://ad.doubleclick.net/a.js",
        "https://addtoany.com/b.js",
        "https://www.google-analytics.com/analytics.js",
    ]);
    let inventaire = TraceursAuditor::auditer(&capture);
    assert_eq!(inventaire.statut, CriterionStatus::Fail);
    assert_eq!(
        categories(&inventaire),
        [
            Some("publicite"),
            Some("reseaux-sociaux"),
            Some("mesure-audience-pistage")
        ]
    );
    for constat in &inventaire.requetes_tierces {
        let source = capture.requests.iter().find(|r| r.url == constat.url);
        assert_eq!(
            source.map(empreinte_requete),
            Some(constat.empreinte.clone())
        );
    }
}

#[test]
fn tiers_non_liste_est_inconnu_et_non_traceur() {
    let inventaire = TraceursAuditor::auditer(&page(&["https://cdn.exemple.test/lib.js"]));
    assert_eq!(inventaire.statut, CriterionStatus::Pass);
    assert_eq!(categories(&inventaire), [None]);
    let json = serde_json::to_value(&inventaire).expect("inventaire sérialisable");
    assert_eq!(
        json["requetes_tierces"][0]["nature"]["type"],
        "tiers_inconnu"
    );
    assert!(inventaire
        .libelle
        .contains("0 requête(s) vers un traceur connu, 1 vers un tiers inconnu"));
}

#[test]
fn le_libelle_presente_toujours_un_minimum() {
    for capture in [
        page(&[]),
        page(&["https://www.google-analytics.com/a.js"]),
        NetworkCapture::default(),
    ] {
        let libelle = TraceursAuditor::auditer(&capture).libelle;
        assert!(libelle.starts_with("Inventaire minimum"), "{libelle}");
        assert!(libelle.contains("Au moins"), "{libelle}");
        assert!(libelle.contains("ne prouve pas son absence"), "{libelle}");
    }
}

#[test]
fn page_non_observee_est_a_revoir() {
    let mut refusee = page(&[]);
    refusee.requests.truncate(1);
    refusee.requests[0].status = Some(403);
    for capture in [NetworkCapture::default(), refusee] {
        let inventaire = TraceursAuditor::auditer(&capture);
        assert_eq!(inventaire.statut, CriterionStatus::NeedsReview);
        assert!(inventaire.libelle.contains("à revoir"));
    }
}

#[test]
fn les_cookies_sont_inventories_ou_declares_non_releves() {
    let mut capture = page(&[]);
    capture.cookies = Some(vec![CapturedCookie {
        name: "session".into(),
        domain: "127.0.0.1".into(),
        path: "/".into(),
        secure: false,
        http_only: true,
        session: true,
    }]);
    let inventaire = TraceursAuditor::auditer(&capture);
    let cookies = inventaire.cookies.expect("cookies relevés");
    assert!(cookies[0].empreinte.starts_with("sha256:"));
    assert!(inventaire.libelle.contains("1 cookie(s) déposé(s)"));

    capture.cookies = None;
    let inventaire = TraceursAuditor::auditer(&capture);
    assert_eq!(inventaire.cookies, None);
    assert!(inventaire.libelle.contains("cookies non relevés"));
}

#[test]
fn empreinte_independante_de_l_ordre_des_entetes() {
    let mut a = requete("http://127.0.0.1/", "Document", false);
    let mut b = a.clone();
    for i in 0..20 {
        a.response_headers.insert(format!("h{i}"), "v".into());
        b.response_headers
            .insert(format!("h{}", 19 - i), "v".into());
    }
    assert_eq!(empreinte_requete(&a), empreinte_requete(&b));
    b.url.push('x');
    assert_ne!(empreinte_requete(&a), empreinte_requete(&b));
}

#[test]
fn correspondance_par_domaine_et_listes_sourcees() {
    assert!(traceur_connu("google-analytics.com").is_some());
    assert!(traceur_connu("notgoogle-analytics.com").is_none());
    // Règle `$domain=~addthis.com` : conditionnelle, donc non retenue.
    assert!(traceur_connu("addthiscdn.com").is_none());
    for domaine in ["googletagmanager.com", "ad.doubleclick.net", "xiti.com"] {
        let traceur = traceur_connu(domaine).expect(domaine);
        assert!(!traceur.categorie.is_empty());
        assert!(traceur
            .source
            .starts_with("https://github.com/easylist/easylist/blob/"));
    }
    let listes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("listes");
    for entree in std::fs::read_dir(listes).expect("dossier listes") {
        let texte = std::fs::read_to_string(entree.expect("entrée").path()).expect("liste");
        for cle in ["! categorie: ", "! source: ", "! licence: ", "! date: "] {
            assert!(texte.lines().take(5).any(|l| l.starts_with(cle)), "{cle}");
        }
    }
}

#[test]
fn le_controle_est_declare_en_donnees() {
    let declaration: toml::Value =
        toml::from_str(include_str!("../controles.toml")).expect("controles.toml");
    let controle = &declaration["controles"][0];
    assert_eq!(controle["id"].as_str(), Some(CONTROLE_ID));
    assert_eq!(controle["automatisation"].as_str(), Some("automatique"));
    assert!(controle["source"].as_str().is_some_and(|s| !s.is_empty()));
}
