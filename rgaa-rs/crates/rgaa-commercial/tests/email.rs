//! F-COM-3 : e-mail d'accompagnement. Le brouillon n'est produit que depuis une
//! sortie contrôlée (F-CTL-1) ; le point d'entrée d'envoi exige la porte
//! d'approbation (F-CTL-3 / R10) et ne transmet aucun octet ici.

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use rgaa_catalogue::{Catalogue, FourchettePrix, Offre, Validation};
use rgaa_commercial::{
    controle::{Affirmation, Blocage, ControleurSortie, OffreCitee, Sortie},
    email::{
        envoyer_si_approuve, BrouillonEmail, ErreurApprobation, ErreurEnvoi, PorteApprobation,
        RedactionEmail,
    },
};
use rgaa_leviers::{Levier, Registre};
use rgaa_remediation::deliverable_hash;

fn validation() -> Validation {
    Validation {
        relecteur: "relectrice-fixture".into(),
        date: DateTime::<Utc>::from_timestamp(0, 0).expect("date fixture"),
    }
}

fn catalogue() -> Catalogue {
    Catalogue {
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

fn brouillon() -> BrouillonEmail {
    let sortie = Sortie {
        id: "brief-fixture".into(),
        date: NaiveDate::from_ymd_opt(2026, 12, 9).expect("date fixture"),
        affirmations: vec![Affirmation {
            controle: "deliv.spf".into(),
            texte: "État prouvé du domaine.".into(),
            preuves: vec!["sha256:preuve".into()],
            levier_id: Some("levier-fixture".into()),
            offre: Some(OffreCitee {
                id: "offre-fixture".into(),
                prix: Some(FourchettePrix {
                    minimum: 100,
                    maximum: 200,
                    devise: "EUR-fixture".into(),
                    validation: Some(validation()),
                }),
            }),
        }],
    };
    let preuves = HashSet::from(["sha256:preuve".to_owned()]);
    let controlee = ControleurSortie::controler(sortie, &preuves, &registre(), &catalogue())
        .expect("sortie contrôlée");
    BrouillonEmail::rediger(
        &controlee,
        &RedactionEmail {
            objet: "Votre brief de compte".into(),
            corps: "Veuillez trouver le livrable ci-joint.".into(),
        },
        "client@example.test",
        "brief-fixture",
    )
    .expect("brouillon sans prix")
}

struct PorteFixture {
    empreinte_attendue: String,
}

impl PorteApprobation for PorteFixture {
    fn ensure_approved(&self, livrable_id: &str, octets: &[u8]) -> Result<(), ErreurApprobation> {
        if livrable_id != "brief-fixture" {
            return Err(ErreurApprobation::NonApprouve);
        }
        if deliverable_hash(octets) != self.empreinte_attendue {
            return Err(ErreurApprobation::NonApprouve);
        }
        Ok(())
    }
}

struct PorteRefusante;

impl PorteApprobation for PorteRefusante {
    fn ensure_approved(&self, _: &str, _: &[u8]) -> Result<(), ErreurApprobation> {
        Err(ErreurApprobation::NonApprouve)
    }
}

#[test]
fn aucun_envoi_sans_approbation_des_octets_du_brouillon() {
    let brouillon = brouillon();
    assert_eq!(
        envoyer_si_approuve(&brouillon, &PorteRefusante).expect_err("sans approbation"),
        ErreurEnvoi::NonApprouve
    );
    assert!(!brouillon.octets().is_empty());
}

#[test]
fn approbation_sur_les_octets_exacts_donne_une_demande_denvoi_sans_reseau() {
    let brouillon = brouillon();
    let empreinte_attendue = deliverable_hash(&brouillon.octets());
    let demande =
        envoyer_si_approuve(&brouillon, &PorteFixture { empreinte_attendue }).expect("approuvé");
    assert_eq!(demande.destinataire, "client@example.test");
    assert_eq!(demande.objet, "Votre brief de compte");
    assert_eq!(demande.piece_jointe_id, "brief-fixture");
    assert_eq!(demande.empreinte, deliverable_hash(&brouillon.octets()));
}

#[test]
fn un_octet_modifié_du_brouillon_invalide_la_demande() {
    let brouillon = brouillon();
    let empreinte_attendue = deliverable_hash(&brouillon.octets());
    let gate = PorteFixture { empreinte_attendue };
    let mut modifie = brouillon.clone();
    modifie.corps.push('!');
    assert_eq!(
        envoyer_si_approuve(&modifie, &gate).expect_err("empreinte modifiée"),
        ErreurEnvoi::NonApprouve
    );
}

#[test]
fn le_brouillon_ne_peut_naitre_que_d_une_sortie_controlee() {
    let brouillon = brouillon();
    assert!(brouillon.corps.contains("Veuillez trouver"));
    assert!(brouillon.octets().windows(9).any(|w| w == b"deliv.spf"));
    assert!(brouillon.octets().windows(7).any(|w| w == b"sha256:"));
}

#[test]
fn deplacer_la_frontiere_objet_corps_change_les_octets() {
    let mut a = brouillon();
    a.objet = "A\ncorps:B".into();
    a.corps = "C".into();
    let mut b = brouillon();
    b.objet = "A".into();
    b.corps = "B\ncorps:C".into();
    assert_ne!(a.octets(), b.octets());
}

#[test]
fn un_prix_dans_l_objet_ou_le_corps_de_l_email_bloque_le_brouillon() {
    let sortie = Sortie {
        id: "brief-fixture".into(),
        date: NaiveDate::from_ymd_opt(2026, 12, 9).expect("date fixture"),
        affirmations: vec![Affirmation {
            controle: "deliv.spf".into(),
            texte: "État prouvé du domaine.".into(),
            preuves: vec!["sha256:preuve".into()],
            levier_id: None,
            offre: None,
        }],
    };
    let preuves = HashSet::from(["sha256:preuve".to_owned()]);
    let controlee = ControleurSortie::controler(sortie, &preuves, &registre(), &catalogue())
        .expect("sortie contrôlée");
    for (objet, corps) in [
        ("Offre à 999 €", "Ci-joint."),
        ("Votre brief", "Tarif : 999 euros."),
    ] {
        let redaction = RedactionEmail {
            objet: objet.into(),
            corps: corps.into(),
        };
        assert_eq!(
            BrouillonEmail::rediger(
                &controlee,
                &redaction,
                "client@example.test",
                "brief-fixture"
            )
            .expect_err("e-mail chiffré bloqué"),
            Blocage::PrixHorsCatalogue("brief-fixture".into())
        );
    }
}
