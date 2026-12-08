//! F-AUD-12 : mesures de parcours sur fixtures, et refus de toute route hors du poste
//! (mode `managed` compris) pour un parcours authentifié (NF-1). Aucun réseau.

use rgaa_core::parcours::{analyser, Parcours};
use rgaa_core::provider::LlmSettings;
use rgaa_core::RgaaError;

fn fixture(nom: &str) -> Parcours {
    let chemin = format!(
        "{}/tests/fixtures/parcours/{nom}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let texte = std::fs::read_to_string(&chemin).expect(&chemin);
    serde_json::from_str(&texte).expect(&chemin)
}

fn route(pairs: &[(&str, &str)]) -> LlmSettings {
    let pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    LlmSettings::from_env_with(move |k| {
        pairs
            .iter()
            .find(|(name, _)| name == k)
            .map(|(_, v)| v.clone())
    })
    .expect("route valide")
}

fn refus_code(resultat: Result<String, RgaaError>) -> Option<String> {
    match resultat {
        Err(RgaaError::Llm { code, .. }) => code,
        autre => panic!("refus attendu, obtenu {autre:?}"),
    }
}

#[test]
fn mesures_du_parcours_public() {
    let analyse = analyser(&fixture("inscription-publique"));
    assert_eq!(analyse.longueur, 3);
    assert_eq!(analyse.formulaires, 1);
    assert_eq!(analyse.champs, 3);
    assert_eq!(analyse.champs_obligatoires, 1);
    assert!(analyse.impasses.is_empty());
    // La page newsletter ne mène pas à « merci » par un lien capturé.
    assert_eq!(analyse.ruptures, ["https://exemple.fr/newsletter"]);
    assert!(analyse.a_revoir);
}

#[test]
fn mesures_du_parcours_authentifie() {
    let analyse = analyser(&fixture("espace-client-authentifie"));
    assert_eq!(analyse.longueur, 4);
    assert_eq!(analyse.formulaires, 2);
    assert_eq!(analyse.champs, 10);
    assert_eq!(analyse.champs_obligatoires, 8);
    assert_eq!(analyse.impasses, ["https://exemple.fr/compte/adresses"]);
    assert!(analyse.ruptures.is_empty());
    assert!(analyse.a_revoir, "niveau Assisté : jamais de verdict");
}

#[test]
fn page_authentifiee_refusee_en_managed_et_vers_tout_fournisseur_distant() {
    let parcours = fixture("espace-client-authentifie");
    let distantes: &[&[(&str, &str)]] = &[
        // Passerelle managed, même si elle tourne sur ce poste.
        &[
            ("RGAA_LLM_MODE", "managed"),
            ("RGAA_LLM_PROVIDER", "myia"),
            ("RGAA_LLM_API_KEY", "k"),
            ("RGAA_LLM_BASE_URL", "https://passerelle.holo.example/v1"),
        ],
        &[
            ("RGAA_LLM_MODE", "managed"),
            ("RGAA_LLM_PROVIDER", "custom"),
            ("RGAA_LLM_MODEL", "m"),
            ("RGAA_LLM_BASE_URL", "http://127.0.0.1:8080/v1"),
        ],
        // byok vers un fournisseur hébergé.
        &[("RGAA_LLM_PROVIDER", "myia"), ("RGAA_LLM_API_KEY", "k")],
        // Préréglage « local » redirigé hors du poste.
        &[
            ("RGAA_LLM_PROVIDER", "ollama"),
            ("RGAA_LLM_MODEL", "m"),
            ("RGAA_LLM_BASE_URL", "http://192.168.1.20:11434/v1"),
        ],
        &[
            ("RGAA_LLM_PROVIDER", "custom"),
            ("RGAA_LLM_MODEL", "m"),
            (
                "RGAA_LLM_BASE_URL",
                "https://localhost.attaquant.example/v1",
            ),
        ],
    ];
    for pairs in distantes {
        let route = route(pairs);
        assert_eq!(
            refus_code(parcours.contenu_pour_modele(&route)).as_deref(),
            Some("AUTHENTICATED_PAGE_EXTERNAL_API"),
            "{route:?}"
        );
    }
}

#[test]
fn page_authentifiee_acceptee_par_un_modele_local_en_byok() {
    let parcours = fixture("espace-client-authentifie");
    for base in [
        "http://localhost:11434/v1",
        "http://127.0.0.1:8000/v1",
        "http://[::1]:1234/v1",
    ] {
        let route = route(&[
            ("RGAA_LLM_PROVIDER", "custom"),
            ("RGAA_LLM_MODEL", "m"),
            ("RGAA_LLM_BASE_URL", base),
        ]);
        let contenu = parcours.contenu_pour_modele(&route).expect(base);
        assert!(contenu.contains("Mes adresses"));
    }
}

#[test]
fn page_publique_passe_par_la_passerelle_managed() {
    let route = route(&[
        ("RGAA_LLM_MODE", "managed"),
        ("RGAA_LLM_PROVIDER", "myia"),
        ("RGAA_LLM_API_KEY", "k"),
        ("RGAA_LLM_BASE_URL", "https://passerelle.holo.example/v1"),
    ]);
    assert!(fixture("inscription-publique")
        .contenu_pour_modele(&route)
        .is_ok());
}
