//! Parcours Auto Research complet **hors ligne** (F-AR-6/7) : export GSC
//! déterministe → clustering → constats prouvés → brief de compte. Aucun
//! réseau, aucun prix, aucune décision de l'agent.

use chrono::NaiveDate;
use rgaa_brief::{assemble, Compte, Passage};
use rgaa_research::{clusteriser, detecter, LigneGsc, Observation, ReglesClustering, Seuils};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

fn export_gsc() -> Vec<LigneGsc> {
    serde_json::from_value(json!([
        {"requete": "calculateur audio", "page": "/calculateur", "impressions": 4200, "position": 7.2, "preuve_sha256": "aaaa"},
        {"requete": "duree ecoute livre", "page": "/calculateur", "impressions": 1800, "position": 11.0, "preuve_sha256": "aaaa"},
        {"requete": "vitesse narration", "page": "/vitesse", "impressions": 900, "position": 10.5, "preuve_sha256": "aaaa"},
        {"requete": "vitesse narration", "page": "/guide-vitesse", "impressions": 400, "position": 12.0, "preuve_sha256": "aaaa"},
        {"requete": "livre audio gratuit", "page": null, "impressions": 1500, "position": 24.0, "preuve_sha256": "aaaa"}
    ]))
    .unwrap()
}

fn observations(lignes: &[LigneGsc]) -> Vec<Observation> {
    let mut par_requete: BTreeMap<String, Observation> = BTreeMap::new();
    for ligne in lignes {
        let entre = par_requete
            .entry(ligne.requete.clone())
            .or_insert_with(|| Observation {
                requete: ligne.requete.clone(),
                pages: BTreeSet::new(),
                impressions: 0,
            });
        if let Some(page) = ligne.page.as_deref().filter(|p| !p.is_empty()) {
            entre.pages.insert(page.into());
        }
        entre.impressions = entre.impressions.max(ligne.impressions);
    }
    par_requete.into_values().collect()
}

fn passage(lignes: &[LigneGsc]) -> Passage {
    Passage {
        date: NaiveDate::from_ymd_opt(2026, 12, 9).unwrap(),
        constats: detecter(lignes, &Seuils::default())
            .iter()
            .map(|constat| rgaa_brief::Constat {
                actif: constat.actif.clone(),
                sujet: constat.mecanisme.clone().unwrap_or_else(|| "seo".into()),
                description: constat.mecanisme.clone().unwrap_or_default(),
                empreinte_preuve: Some(constat.empreinte_preuve.clone()),
            })
            .collect(),
    }
}

fn compte() -> Compte {
    Compte {
        nom: "Client dore".into(),
        prospect: false,
        mandat: true,
        actifs: vec!["/calculateur".into(), "/vitesse".into()],
    }
}

#[test]
fn parcours_rejouable_sans_reseau_et_sans_prix() {
    let lignes = export_gsc();
    let clusters = clusteriser(&observations(&lignes), &ReglesClustering::default());
    assert_eq!(clusters.len(), 3);
    assert!(clusters
        .iter()
        .any(|c| c.cible == rgaa_research::Cible::Consolidation));
    assert!(clusters
        .iter()
        .any(|c| c.cible == rgaa_research::Cible::NouvellePage));

    let constats = detecter(&lignes, &Seuils::default());
    assert!(constats.iter().all(|c| c.empreinte_preuve == "sha256:aaaa"));
    assert!(constats.iter().all(|c| c.impact_relecteur.is_none()));

    let maintenant = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
    let brief = assemble(&compte(), &passage(&lignes), None, &[], maintenant);
    let rendu = brief.to_markdown();
    assert!(rendu.contains("sha256:aaaa"));
    assert!(rendu.contains("seo:"));

    // Deux passages identiques produisent exactement le même livrable.
    assert_eq!(
        clusters,
        clusteriser(&observations(&lignes), &ReglesClustering::default())
    );
    assert_eq!(constats, detecter(&lignes, &Seuils::default()));
    assert_eq!(
        rendu,
        assemble(&compte(), &passage(&lignes), None, &[], maintenant).to_markdown()
    );
}
