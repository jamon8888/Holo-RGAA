//! Test d'egress (critère #749) : le moteur Auto Research ne contient aucun
//! client HTTP et n'appelle jamais directement un front Google ou Bing.
//!
//! Les données Search Console arrivent déjà hachées depuis `rgaa-connecteurs`,
//! qui est le seul à parler à l'API Google sous mandat (ADR-101). Ce test
//! verrouille cette frontière : ajouter un client HTTP dans ce crate le casse.

const MANIFESTE: &str = include_str!("../Cargo.toml");

#[test]
fn aucun_client_http_dans_le_moteur() {
    for client in [
        "reqwest",
        "reqwest_egress",
        "hyper",
        "hyper-util",
        "tokio-tungstenite",
    ] {
        assert!(
            !MANIFESTE.contains(client),
            "le moteur ne doit pas dépendre de {client} : les données viennent de rgaa-connecteurs"
        );
    }
}

#[test]
fn aucun_front_google_ou_bing_dans_le_code() {
    for source in [
        include_str!("../src/lib.rs"),
        include_str!("../src/cluster.rs"),
        include_str!("../src/regles.rs"),
        include_str!("../src/plan.rs"),
        include_str!("../src/contenu.rs"),
    ] {
        for front in [
            "google.com",
            "bing.com",
            "www.googleapis.com",
            "fonts.googleapis.com",
        ] {
            assert!(
                !source.contains(front),
                "aucun appel direct vers {front} depuis le moteur"
            );
        }
    }
}
