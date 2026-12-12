//! Snapshot stable du rapport (critère #753) : le rendu Markdown du brief ne
//! bouge pas sans décision explicite. Aucune dépendance `insta` : un fichier
//! doré versionné suffit et reste lisible en revue.

use chrono::NaiveDate;
use rgaa_brief::{assemble, Compte, Passage};

const GOLDEN: &str = include_str!("snapshots/brief_auto_research.md");

#[test]
fn le_rendu_du_brief_est_stable() {
    let export = serde_json::json!({
        "version": 1,
        "dimensions": ["query", "page"],
        "rapport": {
            "lignes": [
                {"cles": ["calculateur audio", "/calculateur"], "clicks": 0.0, "impressions": 4200.0, "ctr": 0.0, "position": 7.2},
                {"cles": ["vitesse narration", "/vitesse"], "clicks": 0.0, "impressions": 900.0, "ctr": 0.0, "position": 10.5}
            ],
            "preuve_sha256": "aaaa",
            "nombre_lignes": 2,
            "nombre_appels": 1,
            "tronque": false
        }
    });
    let bytes = serde_json::to_vec(&export).expect("fixture JSON");
    let export = rgaa_research::importer_json(&bytes).expect("fixture GSC");
    let date = NaiveDate::from_ymd_opt(2026, 12, 9).expect("date");
    let passage = Passage {
        date,
        constats: export
            .constats(&rgaa_research::Seuils::default())
            .expect("rapport complet")
            .iter()
            .map(|c| rgaa_brief::Constat {
                actif: c.actif.clone(),
                sujet: c.mecanisme.clone().unwrap_or_default(),
                description: c.mecanisme.clone().unwrap_or_default(),
                empreinte_preuve: Some(c.empreinte_preuve.clone()),
            })
            .collect(),
    };
    let compte = Compte {
        nom: "Client dore".into(),
        prospect: false,
        mandat: true,
        actifs: vec!["/calculateur".into(), "/vitesse".into()],
    };
    let rendu = assemble(&compte, &passage, None, &[], date).to_markdown();
    assert_eq!(rendu.trim_end(), GOLDEN.trim_end());
}
