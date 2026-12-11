//! F-COM-2 : proposition et brouillon de devis au format de l'agence. Le modèle
//! rédige (titre, introduction, commentaires), il ne chiffre pas (ADR 0004) :
//! tous les prix viennent du catalogue validé (R9) et la sortie passe F-CTL-1.

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use rgaa_catalogue::{FourchettePrix, Offre, Validation};
use rgaa_commercial::{
    commerce::{Commercial, PropositionEtDevis, Redaction},
    controle::Blocage,
};
use rgaa_leviers::{Levier, Registre};
use rgaa_opportunites::Opportunite;

fn date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 9).expect("date fixture")
}

fn validation() -> Validation {
    Validation {
        relecteur: "relectrice-fixture".into(),
        date: DateTime::<Utc>::from_timestamp(0, 0).expect("date fixture"),
    }
}

fn opportunite(minimum: i64) -> Opportunite {
    let prix = FourchettePrix {
        minimum,
        maximum: minimum + 100,
        devise: "EUR-fixture".into(),
        validation: Some(validation()),
    };
    Opportunite {
        regle_id: "regle-fixture".into(),
        offre: Offre {
            id: "offre-fixture".into(),
            intitule: "Offre fixture".into(),
            description: "Offre de test".into(),
            unite: "forfait".into(),
            validation: Some(validation()),
            prix: Some(prix.clone()),
        },
        actif: "site-fixture".into(),
        levier_id: "levier-fixture".into(),
        pourquoi_maintenant: None,
        preuves: vec!["sha256:preuve".into()],
        impact_relecteur: None,
        proposition_impact_machine: None,
        prix: Some(prix),
    }
}

fn registre() -> Registre {
    Registre {
        schema_version: 1,
        leviers: vec![Levier {
            id: "levier-fixture".into(),
            texte: "Levier fixture".into(),
            etat: "en vigueur".into(),
            date: "2026-01-01".into(),
            source: "https://example.invalid/levier".into(),
            date_revue_humaine: Some("2026-01-02".into()),
        }],
    }
}

fn preuves() -> HashSet<String> {
    HashSet::from(["sha256:preuve".into()])
}

fn redaction() -> Redaction {
    Redaction {
        titre: " proposition fixture ".into(),
        introduction: "Voici notre proposition, rédigée pour le compte.".into(),
        commentaires: vec![(
            "regle-fixture".into(),
            "Un commentaire rédigé par le modèle.".into(),
        )],
    }
}

fn preparer(
    ops: &[Opportunite],
    redaction: &Redaction,
) -> Result<PropositionEtDevis, Vec<Blocage>> {
    let offre_validation = Validation {
        relecteur: "relectrice-fixture".into(),
        date: DateTime::<Utc>::from_timestamp(0, 0).expect("date fixture"),
    };
    let catalogue = rgaa_catalogue::Catalogue {
        offres: vec![Offre {
            id: "offre-fixture".into(),
            intitule: "Offre fixture".into(),
            description: "Offre de test".into(),
            unite: "forfait".into(),
            validation: Some(offre_validation.clone()),
            prix: Some(FourchettePrix {
                minimum: 100,
                maximum: 200,
                devise: "EUR-fixture".into(),
                validation: Some(offre_validation),
            }),
        }],
    };
    Commercial::preparer(
        "Agence fixture",
        ops,
        redaction,
        &preuves(),
        &registre(),
        &catalogue,
        date(),
    )
}

#[test]
fn proposition_et_devis_prennent_le_prix_du_catalogue_valide() {
    let brouillons = preparer(&[opportunite(100)], &redaction()).expect("brouillons conformes");
    let devis = brouillons.devis_markdown();
    let proposition = brouillons.proposition_markdown();
    assert!(proposition.contains("Agence fixture"), "{proposition}");
    assert!(devis.contains("Agence fixture"), "{devis}");
    assert!(proposition.contains("proposition fixture"), "{proposition}");
    assert!(devis.contains("100–200 EUR-fixture"), "{devis}");
    assert_eq!(brouillons.devis.lignes[0].prix, opportunite(100).prix);
}

#[test]
fn le_modele_ne_chiffre_pas_la_rédaction_est_bloquée_si_elle_contient_un_prix() {
    let mut avec_prix_intro = redaction();
    avec_prix_intro.introduction = "Notre tarif est de 999 EUR.".into();
    assert_eq!(
        preparer(&[opportunite(100)], &avec_prix_intro).expect_err("rédaction chiffrée bloquée"),
        [Blocage::PrixHorsCatalogue("regle-fixture".into())]
    );
    let mut avec_prix = redaction();
    avec_prix.commentaires[0].1 = "À partir de 300 €.".into();
    assert!(preparer(&[opportunite(100)], &avec_prix).is_err());
}

#[test]
fn chaque_opportunité_bloquée_bloque_la_proposition_et_le_devis() {
    let mut sans_preuve = opportunite(100);
    sans_preuve.preuves.clear();
    assert_eq!(
        preparer(&[sans_preuve], &redaction()).expect_err("sans preuve"),
        [Blocage::SansPreuve("regle-fixture".into())]
    );
    let prix_invente = opportunite(999);
    assert_eq!(
        preparer(&[prix_invente], &redaction()).expect_err("prix hors catalogue"),
        [Blocage::PrixHorsCatalogue("offre-fixture".into())]
    );
    let mut levier_invente = opportunite(100);
    levier_invente.levier_id = "levier-invente".into();
    assert_eq!(
        preparer(&[levier_invente], &redaction()).expect_err("levier hors registre"),
        [Blocage::LevierHorsRegistre("levier-invente".into())]
    );
}

#[test]
fn rendu_deterministe_et_sans_prix_absent_du_catalogue() {
    let a = preparer(&[opportunite(100)], &redaction()).expect("brouillons");
    let b = preparer(&[opportunite(100)], &redaction()).expect("brouillons");
    assert_eq!(a.proposition_markdown(), b.proposition_markdown());
    assert_eq!(a.devis_markdown(), b.devis_markdown());
    assert!(!a.devis_markdown().contains("999"));
    assert!(!a.devis_markdown().contains("300"));
    assert!(a.devis_markdown().contains("sha256:preuve"));
}

#[test]
fn une_offre_sans_prix_reste_soumise_au_controle_de_citabilite() {
    let mut hors_catalogue = opportunite(100);
    hors_catalogue.offre.id = "offre-inconnue".into();
    hors_catalogue.prix = None;
    assert_eq!(
        preparer(&[hors_catalogue], &redaction()).expect_err("offre non citable"),
        [Blocage::OffreNonCitable("offre-inconnue".into())]
    );
}

#[test]
fn une_proposition_sans_opportunite_ne_laisse_pas_passer_un_prix_du_modele() {
    let mut avec_prix = redaction();
    avec_prix.introduction = "Notre tarif est de 999 EUR.".into();
    assert_eq!(
        preparer(&[], &avec_prix).expect_err("rédaction chiffrée bloquée"),
        [Blocage::PrixHorsCatalogue("rédaction".into())]
    );
    assert!(preparer(&[], &redaction()).is_ok());
}
