//! F-CTL-2 : la relecture d'agent porte sur les formulations (alarmisme,
//! promesse de conformité, jargon). Ses remarques sont jointes à la demande de
//! validation ; elle ne décide, n'approuve et ne chiffre rien (DC-4, R1–R14).

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use rgaa_catalogue::{Catalogue, FourchettePrix, Offre, Validation};
use rgaa_commercial::{
    controle::{Affirmation, ControleurSortie, Sortie},
    relecture::{CategorieRemarque, DemandeValidation, RemarqueFormulation},
};
use rgaa_leviers::{Levier, Registre};

const AGENT: &str =
    include_str!("../../../plugins/rgaa-consultant/agents/verification-reviewer.md");

fn validation() -> Validation {
    Validation {
        relecteur: "relectrice-fixture".into(),
        date: DateTime::<Utc>::from_timestamp(0, 0).expect("date fixture"),
    }
}

fn demande() -> DemandeValidation {
    let sortie = Sortie {
        id: "brief-fixture".into(),
        date: NaiveDate::from_ymd_opt(2026, 12, 9).expect("date fixture"),
        affirmations: vec![Affirmation {
            controle: "deliv.spf".into(),
            texte: "Le domaine présente un écart.".into(),
            preuves: vec!["sha256:preuve".into()],
            levier_id: Some("levier-fixture".into()),
            offre: None,
        }],
    };
    let preuves = HashSet::from(["sha256:preuve".to_owned()]);
    let leviers = Registre {
        schema_version: 1,
        leviers: vec![Levier {
            id: "levier-fixture".into(),
            texte: "Levier fixture".into(),
            etat: "en vigueur".into(),
            date: "2026-01-01".into(),
            source: "https://example.invalid/levier".into(),
            date_revue_humaine: Some("2026-01-02".into()),
        }],
    };
    let catalogue = Catalogue {
        offres: vec![Offre {
            id: "offre-fixture".into(),
            intitule: "Offre fixture".into(),
            description: "Offre de test".into(),
            unite: "forfait".into(),
            validation: Some(validation()),
            prix: Some(FourchettePrix {
                minimum: 100,
                maximum: 200,
                devise: "EUR-fixture".into(),
                validation: Some(validation()),
            }),
        }],
    };
    let controlee = ControleurSortie::controler(sortie, &preuves, &leviers, &catalogue)
        .expect("sortie contrôlée");
    let rendu_avant = controlee.to_markdown();
    let demande = DemandeValidation::preparer(
        controlee,
        vec![
            RemarqueFormulation {
                categorie: CategorieRemarque::Alarmisme,
                passage: "Un risque majeur".into(),
                suggestion: "Présenter le constat sans dramatiser.".into(),
            },
            RemarqueFormulation {
                categorie: CategorieRemarque::PromesseConformite,
                passage: "Site conforme".into(),
                suggestion: "Remplacer par l'état prouvé du contrôle.".into(),
            },
            RemarqueFormulation {
                categorie: CategorieRemarque::Jargon,
                passage: "Durcissement SPF".into(),
                suggestion: "Expliquer en termes simples.".into(),
            },
        ],
    );
    assert_eq!(demande.sortie().to_markdown(), rendu_avant);
    demande
}

#[test]
fn les_remarques_sont_jointes_a_la_demande_de_validation() {
    let demande = demande();
    assert_eq!(demande.remarques().len(), 3);
    let rendu = demande.to_markdown();
    assert!(rendu.contains("Demande de validation"), "{rendu}");
    assert!(rendu.contains("Alarmisme"), "{rendu}");
    assert!(rendu.contains("Promesse de conformité"), "{rendu}");
    assert!(rendu.contains("Jargon"), "{rendu}");
    assert!(rendu.contains("sha256:preuve"), "{rendu}");
    assert!(
        rendu.contains("Présenter le constat sans dramatiser."),
        "{rendu}"
    );
}

#[test]
fn la_relecture_ne_produit_ni_decision_ni_prix() {
    let demande = demande();
    let rendu = demande.to_markdown();
    assert!(!rendu.contains("approuvé"), "{rendu}");
    assert!(!rendu.contains("EUR-fixture"), "{rendu}");
    assert_eq!(CategorieRemarque::Alarmisme.as_str(), "Alarmisme");
    assert_eq!(
        CategorieRemarque::PromesseConformite.as_str(),
        "Promesse de conformité"
    );
    assert_eq!(CategorieRemarque::Jargon.as_str(), "Jargon");
}

#[test]
fn l_agent_verification_reviewer_relit_les_formulations() {
    assert!(AGENT.contains("F-CTL-2"), "agent non étendu");
    assert!(AGENT.contains("alarmisme"), "catégorie absente");
    assert!(
        AGENT.contains("promesse de conformité"),
        "catégorie absente"
    );
    assert!(AGENT.contains("jargon"), "catégorie absente");
    assert!(
        AGENT.contains("DemandeValidation"),
        "remarques non jointes à la demande de validation"
    );
    assert!(
        AGENT.contains("ne décide ni n'approuve"),
        "garde-fou absent"
    );
}
