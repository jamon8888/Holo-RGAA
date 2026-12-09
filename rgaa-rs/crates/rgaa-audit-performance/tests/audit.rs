use rgaa_audit_performance::AuditeurPerformance;
use rgaa_core::CriterionStatus;
use rgaa_obscura::{NetworkCapture, NetworkRequest};
use std::collections::HashMap;

fn req(bytes: u64, kind: &str, content_type: &str, status: Option<u16>) -> NetworkRequest {
    NetworkRequest {
        id: bytes.to_string(),
        url: "https://example.test/a".into(),
        status,
        resource_type: Some(kind.into()),
        transferred_bytes: None,
        decoded_bytes: Some(bytes),
        third_party: false,
        response_headers: HashMap::from([(String::from("Content-Type"), content_type.into())]),
    }
}

#[test]
fn fixture_legere_passe_et_expose_les_formats() {
    let capture = NetworkCapture {
        requests: vec![
            req(100, "Document", "text/html", Some(200)),
            req(200, "Image", "image/avif", Some(200)),
        ],
        cookies: None,
    };
    let rapport = AuditeurPerformance::auditer(&capture);
    assert_eq!(rapport.statut, CriterionStatus::Pass);
    assert_eq!(rapport.formats_images, ["image/avif"]);
    assert!(rapport.libelle.contains("octets décompressés"));
}

#[test]
fn fixture_lourde_echoue_et_ne_revendiqe_pas_des_indicateurs_de_rendu() {
    let capture = NetworkCapture {
        requests: vec![req(
            3 * 1024 * 1024,
            "Script",
            "application/javascript",
            Some(200),
        )],
        cookies: None,
    };
    let rapport = AuditeurPerformance::auditer(&capture);
    assert_eq!(rapport.statut, CriterionStatus::Fail);
    let json = serde_json::to_string(&rapport).unwrap();
    for forbidden in ["Core Web Vitals", "LCP", "INP", "CLS"] {
        assert!(!json.contains(forbidden));
    }
}

#[test]
fn redirections_et_echecs_sont_hors_perimetre() {
    let capture = NetworkCapture {
        requests: vec![
            req(3 * 1024 * 1024, "Document", "text/html", Some(302)),
            req(
                3 * 1024 * 1024,
                "Script",
                "application/javascript",
                Some(503),
            ),
            req(100, "Document", "text/html", Some(200)),
        ],
        cookies: None,
    };
    let rapport = AuditeurPerformance::auditer(&capture);
    assert_eq!(rapport.nombre_requetes, 1);
    assert_eq!(rapport.poids_decompresse, 100);
    assert_eq!(rapport.statut, CriterionStatus::Pass);
}

#[test]
fn le_controle_est_declare_en_donnees() {
    let declaration: toml::Value =
        toml::from_str(include_str!("../controles.toml")).expect("controles.toml");
    let controle = &declaration["controles"][0];
    assert_eq!(controle["id"].as_str(), Some("perf.structure"));
    assert_eq!(controle["automatisation"].as_str(), Some("automatique"));
    assert!(controle["capture"].as_str().is_some_and(|s| !s.is_empty()));
}
