//! Parcours de consentement (F-MES-6) : analyse pure sur captures synthétiques.
//! Le navigateur réel est exercé par `consentement_e2e.rs`.

use std::collections::HashMap;

use rgaa_audit_traceurs::consentement::{
    cmps, script, Action, Banniere, ParcoursConsentement, CONTROLE_ID,
};
use rgaa_core::CriterionStatus;
use rgaa_obscura::{ActionCapture, CapturedCookie, NetworkCapture, NetworkRequest};
use serde_json::json;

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

fn cookie(name: &str) -> CapturedCookie {
    CapturedCookie {
        name: name.into(),
        domain: "127.0.0.1".into(),
        path: "/".into(),
        secure: false,
        http_only: false,
        session: true,
    }
}

fn page(tiers: &[&str]) -> NetworkCapture {
    let mut requests = vec![requete("http://127.0.0.1/", "Document", false)];
    requests.extend(tiers.iter().map(|url| requete(url, "Script", true)));
    NetworkCapture {
        requests,
        cookies: Some(Vec::new()),
    }
}

/// Session où le script a cliqué ; `apres` ne contient que ce que le clic a déclenché.
fn clic(cmp: &str, tiers_apres: &[&str], cookies_apres: &[&str]) -> ActionCapture {
    ActionCapture {
        avant: page(&[]),
        resultat: Some(json!({"fait": true, "cmp": cmp})),
        apres: Some(NetworkCapture {
            requests: tiers_apres
                .iter()
                .map(|url| requete(url, "Script", true))
                .collect(),
            cookies: Some(cookies_apres.iter().map(|n| cookie(n)).collect()),
        }),
    }
}

fn sans_clic(motif: &str) -> ActionCapture {
    ActionCapture {
        avant: page(&[]),
        resultat: Some(json!({"fait": false, "motif": motif})),
        apres: None,
    }
}

const GA: &str = "https://www.google-analytics.com/analytics.js";

#[test]
fn traceur_apres_acceptation_seulement_passe_et_les_phases_sont_separees() {
    let rapport = ParcoursConsentement::analyser(
        &page(&[]),
        &clic("didomi", &[], &["didomi"]),
        &clic("didomi", &[GA], &["_ga"]),
    );
    assert_eq!(rapport.controle, CONTROLE_ID);
    assert_eq!(rapport.statut, CriterionStatus::Pass);
    assert!(
        matches!(&rapport.banniere, Banniere::Reconnue { cmp, source }
        if cmp == "didomi" && source.contains("autoconsent"))
    );
    assert!(rapport.avant.requetes_tierces.is_empty());
    assert!(rapport.malgre_refus.is_empty());
    assert_eq!(rapport.apres_acceptation.len(), 1);
    assert!(rapport
        .libelle
        .contains("0 malgré le refus, 1 après acceptation"));
}

#[test]
fn traceur_avant_consentement_echoue() {
    let rapport = ParcoursConsentement::analyser(
        &page(&[GA]),
        &clic("onetrust", &[], &[]),
        &clic("onetrust", &[], &[]),
    );
    assert_eq!(rapport.statut, CriterionStatus::Fail);
    assert_eq!(rapport.avant.requetes_tierces.len(), 1);
    assert!(rapport.malgre_refus.is_empty());
}

#[test]
fn traceur_malgre_le_refus_echoue() {
    let rapport = ParcoursConsentement::analyser(
        &page(&[]),
        &clic("tarteaucitron", &[GA], &[]),
        &clic("tarteaucitron", &[GA], &[]),
    );
    assert_eq!(rapport.statut, CriterionStatus::Fail);
    assert!(rapport.avant.requetes_tierces.is_empty());
    assert_eq!(rapport.malgre_refus.len(), 1);
}

#[test]
fn banniere_non_reconnue_est_a_revoir_sans_conclure() {
    let rapport = ParcoursConsentement::analyser(
        &page(&[]),
        &sans_clic("aucune_banniere_reconnue"),
        &sans_clic("aucune_banniere_reconnue"),
    );
    assert_eq!(rapport.statut, CriterionStatus::NeedsReview);
    assert!(matches!(rapport.banniere, Banniere::NonReconnue { .. }));
    assert!(rapport.libelle.contains("bannière non reconnue, à revoir"));
    assert!(rapport.malgre_refus.is_empty() && rapport.apres_acceptation.is_empty());
}

#[test]
fn parcours_incomplet_ou_refus_payant_est_a_revoir() {
    for (refus, accept) in [
        (sans_clic("refus_payant"), clic("didomi", &[], &[])),
        (clic("didomi", &[], &[]), sans_clic("bouton_absent")),
        (clic("didomi", &[], &[]), clic("axeptio", &[], &[])),
        (ActionCapture::default(), ActionCapture::default()),
    ] {
        let rapport = ParcoursConsentement::analyser(&page(&[]), &refus, &accept);
        assert_eq!(rapport.statut, CriterionStatus::NeedsReview);
        assert!(rapport.libelle.contains("à revoir"), "{}", rapport.libelle);
    }
}

#[test]
fn un_traceur_avant_reste_un_echec_meme_si_la_banniere_est_inconnue() {
    let rapport = ParcoursConsentement::analyser(
        &page(&[GA]),
        &sans_clic("aucune_banniere_reconnue"),
        &sans_clic("aucune_banniere_reconnue"),
    );
    assert_eq!(rapport.statut, CriterionStatus::Fail);
}

#[test]
fn page_non_observee_ne_passe_pas() {
    let rapport = ParcoursConsentement::analyser(
        &NetworkCapture::default(),
        &clic("didomi", &[], &[]),
        &clic("didomi", &[], &[]),
    );
    assert_eq!(rapport.statut, CriterionStatus::NeedsReview);
}

#[test]
fn les_cookies_nouveaux_sont_listes_sans_decider_du_statut() {
    let mut refus = clic("didomi", &[], &["choix", "_ga"]);
    refus.avant.cookies = Some(vec![cookie("choix")]);
    let rapport = ParcoursConsentement::analyser(&page(&[]), &refus, &clic("didomi", &[], &[]));
    let noms: Vec<_> = rapport
        .cookies_apres_refus
        .iter()
        .flatten()
        .map(|c| c.cookie.name.as_str())
        .collect();
    assert_eq!(noms, ["_ga"]);
    assert_eq!(rapport.statut, CriterionStatus::Pass);
}

#[test]
fn cmp_toml_couvre_les_cinq_cmp_avec_source_et_selecteurs() {
    let cmps = cmps().expect("cmp.toml");
    let noms: Vec<_> = cmps.iter().map(|c| c.nom.as_str()).collect();
    assert_eq!(
        noms,
        [
            "didomi",
            "onetrust",
            "axeptio",
            "tarteaucitron",
            "cookiebot"
        ]
    );
    for cmp in cmps {
        assert!(cmp.source.starts_with("https://github.com/"), "{}", cmp.nom);
        assert!(!cmp.banniere.is_empty() && !cmp.accepter.is_empty() && !cmp.refuser.is_empty());
        if let Some(motif) = &cmp.refus_payant {
            assert!(!motif.is_empty());
        }
    }
    let script = script(Action::Refuser).expect("script");
    assert!(script.contains("#didomi-notice-disagree-button") && script.ends_with("\"refuser\")"));
}

#[test]
fn le_controle_est_declare_en_donnees() {
    let declaration: toml::Value =
        toml::from_str(include_str!("../controles.toml")).expect("controles.toml");
    let controle = declaration["controles"]
        .as_array()
        .and_then(|c| c.iter().find(|c| c["id"].as_str() == Some(CONTROLE_ID)))
        .expect("contrôle déclaré");
    assert_eq!(controle["automatisation"].as_str(), Some("assisté"));
    assert!(controle["source"]
        .as_str()
        .is_some_and(|s| s.contains("F-MES-6")));
}
