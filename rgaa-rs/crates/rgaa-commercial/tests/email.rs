//! F-COM-3 : e-mail d'accompagnement. Le brouillon n'est produit que depuis une
//! sortie contrôlée (F-CTL-1) ; le point d'entrée d'envoi exige la porte
//! d'approbation (F-CTL-3 / R10) et ne transmet aucun octet ici.

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use rgaa_catalogue::{Catalogue, FourchettePrix, Offre, Validation};
use rgaa_commercial::{
    controle::{Affirmation, Blocage, ControleurSortie, OffreCitee, Sortie},
    email::{envoyer_si_approuve, BrouillonEmail, ErreurEnvoi, RedactionEmail},
};
use rgaa_core::{CriterionStatus, ReviewDecision, ReviewEvent, ReviewSigningKey, ReviewTarget};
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

fn decision(brouillon: &BrouillonEmail, key: &ReviewSigningKey) -> ReviewDecision {
    ReviewDecision {
        target: ReviewTarget::Deliverable {
            deliverable_id: brouillon.piece_jointe_id.clone(),
        },
        account: Some("relectrice-fixture".into()),
        evidence_digest: Some(deliverable_hash(&brouillon.octets())),
        control_version: Some("commercial-v1".into()),
        signature: None,
        business_impact: None,
        carried_from: None,
        event: ReviewEvent {
            status: CriterionStatus::Pass,
            author: "relectrice-fixture".into(),
            reviewed_at: "2026-12-09T00:00:00Z".into(),
            reason: "livrable relu".into(),
            evidence: Vec::new(),
        },
    }
    .sign(key)
}

#[test]
fn aucun_envoi_sans_approbation_des_octets_du_brouillon() {
    let brouillon = brouillon();
    let key = ReviewSigningKey::new(b"reviewer-secret".to_vec());
    let mut decision = decision(&brouillon, &key);
    decision.signature = None;
    assert_eq!(
        envoyer_si_approuve(&brouillon, &decision, &key).expect_err("sans approbation"),
        ErreurEnvoi::NonApprouve
    );
    assert!(!brouillon.octets().is_empty());
}

#[test]
fn approbation_sur_les_octets_exacts_donne_une_demande_denvoi_sans_reseau() {
    let brouillon = brouillon();
    let key = ReviewSigningKey::new(b"reviewer-secret".to_vec());
    let demande =
        envoyer_si_approuve(&brouillon, &decision(&brouillon, &key), &key).expect("approuvé");
    assert_eq!(demande.destinataire, "client@example.test");
    assert_eq!(demande.objet, "Votre brief de compte");
    assert_eq!(demande.piece_jointe_id, "brief-fixture");
    assert_eq!(demande.empreinte, deliverable_hash(&brouillon.octets()));
}

#[test]
fn un_octet_modifié_du_brouillon_invalide_la_demande() {
    let brouillon = brouillon();
    let key = ReviewSigningKey::new(b"reviewer-secret".to_vec());
    let decision = decision(&brouillon, &key);
    let mut modifie = brouillon.clone();
    modifie.corps.push('!');
    assert_eq!(
        envoyer_si_approuve(&modifie, &decision, &key).expect_err("empreinte modifiée"),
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

#[test]
fn une_decision_signee_de_refus_n_autorise_pas_l_envoi() {
    let brouillon = brouillon();
    let key = ReviewSigningKey::new(b"reviewer-secret".to_vec());
    let mut refus = decision(&brouillon, &key);
    refus.event.status = CriterionStatus::Fail;
    let refus = refus.sign(&key);
    assert_eq!(
        envoyer_si_approuve(&brouillon, &refus, &key).expect_err("refus signé"),
        ErreurEnvoi::NonApprouve
    );
}

fn sortie_fixture() -> Sortie {
    Sortie {
        id: "brief-fixture".into(),
        date: NaiveDate::from_ymd_opt(2026, 12, 9).expect("date fixture"),
        affirmations: vec![Affirmation {
            controle: "deliv.spf".into(),
            texte: "État prouvé du domaine.".into(),
            preuves: vec!["sha256:preuve".into()],
            levier_id: Some("levier-fixture".into()),
            offre: None,
        }],
    }
}

#[test]
fn controler_approuvee_exige_une_decision_signee_favorable_sur_le_rendu_exact() {
    let preuves = HashSet::from(["sha256:preuve".to_owned()]);
    let key = ReviewSigningKey::new(b"reviewer-secret".to_vec());
    let controlee =
        ControleurSortie::controler(sortie_fixture(), &preuves, &registre(), &catalogue())
            .expect("sortie contrôlée");
    let mut decision = decision(&brouillon(), &key);
    decision.evidence_digest = Some(deliverable_hash(controlee.to_markdown().as_bytes()));
    let decision = decision.sign(&key);
    let controler = |decision: &ReviewDecision, key: &ReviewSigningKey| {
        ControleurSortie::controler_approuvee(
            sortie_fixture(),
            &preuves,
            &registre(),
            &catalogue(),
            decision,
            key,
        )
    };
    assert!(controler(&decision, &key).is_ok());
    let autre_cle = ReviewSigningKey::new(b"autre".to_vec());
    assert_eq!(
        controler(&decision, &autre_cle).expect_err("autre clé"),
        [Blocage::ApprobationInvalide]
    );
    let mut refus = decision.clone();
    refus.event.status = CriterionStatus::Fail;
    assert_eq!(
        controler(&refus.sign(&key), &key).expect_err("refus signé"),
        [Blocage::ApprobationInvalide]
    );
}
