//! Snapshot stable du rapport (critère #753) : le rendu Markdown du brief ne
//! bouge pas sans décision explicite. Aucune dépendance `insta` : un fichier
//! doré versionné suffit et reste lisible en revue.

use chrono::NaiveDate;
use rgaa_brief::{assemble, Compte, Passage};
use rgaa_research::detecter;

const GOLDEN: &str = include_str!("snapshots/brief_auto_research.md");

#[test]
fn le_rendu_du_brief_est_stable() {
    let lignes: Vec<rgaa_research::LigneGsc> = serde_json::from_str(
        r#"[{"requete":"calculateur audio","page":"/calculateur","impressions":4200,"position":7.2,"preuve_sha256":"aaaa"},{"requete":"vitesse narration","page":"/vitesse","impressions":900,"position":10.5,"preuve_sha256":"bbbb"}]"#,
    )
    .expect("fixture GSC");
    let date = NaiveDate::from_ymd_opt(2026, 12, 9).expect("date");
    let passage = Passage {
        date,
        constats: detecter(&lignes, &rgaa_research::Seuils::default())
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
