//! Parcours Auto Research complet **hors ligne** (F-AR-6/7) : export GSC
//! déterministe → clustering → constats prouvés → brief de compte. Aucun
//! réseau, aucun prix, aucune décision de l'agent.

use chrono::NaiveDate;
use rgaa_brief::{assemble, Compte, Passage};
use rgaa_research::{ExportGsc, ReglesClustering, Seuils};
use serde_json::json;

fn export_gsc() -> ExportGsc {
    let bytes = serde_json::to_vec(&json!({
        "version": 1,
        "dimensions": ["query", "page"],
        "rapport": {
            "lignes": [
                {"cles": ["calculateur audio", "/calculateur"], "clicks": 0.0, "impressions": 4200.0, "ctr": 0.0, "position": 7.2},
                {"cles": ["duree ecoute livre", "/calculateur"], "clicks": 0.0, "impressions": 1800.0, "ctr": 0.0, "position": 11.0},
                {"cles": ["vitesse narration", "/vitesse"], "clicks": 0.0, "impressions": 900.0, "ctr": 0.0, "position": 10.5},
                {"cles": ["vitesse narration", "/guide-vitesse"], "clicks": 0.0, "impressions": 400.0, "ctr": 0.0, "position": 12.0},
                {"cles": ["livre audio gratuit", ""], "clicks": 0.0, "impressions": 1500.0, "ctr": 0.0, "position": 24.0}
            ],
            "preuve_sha256": "aaaa",
            "nombre_lignes": 5,
            "nombre_appels": 1,
            "tronque": false
        }
    })).unwrap();
    rgaa_research::importer_json(&bytes).unwrap()
}

fn passage(export: &ExportGsc) -> Passage {
    Passage {
        date: NaiveDate::from_ymd_opt(2026, 12, 9).unwrap(),
        constats: export
            .constats(&Seuils::default())
            .unwrap()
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
    let export = export_gsc();
    let clusters = export.clusters(&ReglesClustering::default()).unwrap();
    assert_eq!(clusters.len(), 3);
    assert!(clusters
        .iter()
        .any(|c| c.cible == rgaa_research::Cible::Consolidation));
    assert!(clusters
        .iter()
        .any(|c| c.cible == rgaa_research::Cible::NouvellePage));

    let constats = export.constats(&Seuils::default()).unwrap();
    assert!(constats
        .iter()
        .all(|c| c.empreinte_preuve == format!("sha256:{}", export.empreinte_sha256())));
    assert!(constats.iter().all(|c| c.impact_relecteur.is_none()));

    // #751 : le croisement avec l'auditeur de contenu (PR #742) ajoute ses
    // propres constats prouvés, sans réseau ni horloge, au même parcours.
    let pages = vec![
        rgaa_audit_contenu::Page {
            url: "https://exemple.fr/calculateur".into(),
            texte: "Nos actualités. Salon 2019. © 2018-2021 Exemple SA".into(),
        },
        rgaa_audit_contenu::Page {
            url: "https://exemple.fr/vitesse-a".into(),
            texte: "Une phrase suffisamment longue pour etre comparee. ".repeat(6),
        },
        rgaa_audit_contenu::Page {
            url: "https://exemple.fr/vitesse-b".into(),
            texte: "Une phrase suffisamment longue pour etre comparee. ".repeat(6),
        },
    ];
    let constats_contenu = rgaa_research::constats_contenu(&pages, 2026).expect("audit");
    assert!(constats_contenu
        .iter()
        .any(|c| c.mecanisme.as_deref() == Some(rgaa_research::MECANISME_OBSOLESCENCE)));
    assert!(constats_contenu
        .iter()
        .any(|c| c.mecanisme.as_deref() == Some(rgaa_research::MECANISME_DOUBLONS)));

    let maintenant = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
    let brief = assemble(&compte(), &passage(&export), None, &[], maintenant);
    let rendu = brief.to_markdown();
    assert!(rendu.contains(&format!("sha256:{}", export.empreinte_sha256())));
    assert!(!rendu.contains("calculateur audio"));
    assert!(rendu.contains("seo:"));

    // Deux passages identiques produisent exactement le même livrable.
    assert_eq!(
        clusters,
        export.clusters(&ReglesClustering::default()).unwrap()
    );
    assert_eq!(constats, export.constats(&Seuils::default()).unwrap());
    assert_eq!(
        rendu,
        assemble(&compte(), &passage(&export), None, &[], maintenant).to_markdown()
    );
}
