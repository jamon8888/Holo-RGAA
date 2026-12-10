//! F-ESN-2 : sur un compte doré ESN, chaque forfait renvoie à une opportunité existante et ne
//! porte aucun prix hors du catalogue validé (DC-5).

use chrono::NaiveDate;
use rgaa_catalogue::{Catalogue, FourchettePrix};
use rgaa_leviers::Registre;
use rgaa_opportunites::{
    evaluate,
    forfait::{BaseCompetences, ErreurForfait, Forfaits},
    Constat, Opportunite, OrigineConstat, Regles,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct CompteEsn {
    registre: Registre,
    catalogue: Catalogue,
    regles: Regles,
    competences: BaseCompetences,
}

fn compte() -> CompteEsn {
    toml::from_str(include_str!("fixtures/compte_esn.toml")).unwrap()
}

fn constat(mecanisme: &str, actif: &str, empreinte: &str) -> Constat {
    Constat {
        controle_rgaa: None,
        mecanisme: Some(mecanisme.into()),
        actif: actif.into(),
        origine: OrigineConstat::VerdictAutomatique,
        empreinte_preuve: empreinte.into(),
        impact_relecteur: None,
        proposition_impact_machine: None,
    }
}

fn opportunites(compte: &CompteEsn) -> Vec<Opportunite> {
    let constats = [
        constat("dependance-obsolete", "depot-api", "sha256:fixture-1"),
        constat("dependance-obsolete", "depot-front", "sha256:fixture-2"),
        constat("en-tete-absent", "site-public", "sha256:fixture-3"),
    ];
    evaluate(
        &compte.regles,
        &compte.catalogue,
        &compte.registre,
        &constats,
        NaiveDate::from_ymd_opt(2026, 12, 9).unwrap(),
    )
}

#[test]
fn chaque_forfait_renvoie_a_une_opportunite_et_au_seul_prix_valide() {
    let compte = compte();
    let opportunites = opportunites(&compte);
    assert_eq!(opportunites.len(), 3);
    let forfaits = Forfaits::depuis_opportunites(&opportunites, &compte.catalogue, None).unwrap();
    assert_eq!(forfaits.len(), opportunites.len());

    for forfait in &forfaits {
        let origine = opportunites
            .iter()
            .find(|o| o.regle_id == forfait.regle_id && o.actif == forfait.actif)
            .expect("forfait sans opportunité");
        assert_eq!(forfait.offre_id, origine.offre.id);
        assert_eq!(forfait.preuves, origine.preuves);
        // DC-5 : le prix est celui, validé, du catalogue ; sinon aucun.
        let offre = compte
            .catalogue
            .offres
            .iter()
            .find(|o| o.id == forfait.offre_id)
            .unwrap();
        let attendu = offre.prix.clone().filter(|p| p.validation.is_some());
        assert_eq!(forfait.prix, attendu, "{}", forfait.offre_id);
        // Sans base fournie, aucun appariement et aucune erreur.
        assert_eq!(forfait.competences, None);
    }
    assert!(forfaits
        .iter()
        .any(|f| f.offre_id == "offre-fixture-durcissement" && f.prix.is_none()));
    assert!(forfaits
        .iter()
        .any(|f| f.offre_id == "offre-fixture-migration" && f.prix.is_some()));
}

#[test]
fn prix_injecte_dans_l_opportunite_jamais_recopie() {
    let compte = compte();
    let mut opportunites = opportunites(&compte);
    let forge = FourchettePrix {
        minimum: 1,
        maximum: 2,
        devise: "EUR-forge".into(),
        validation: None,
    };
    for opportunite in &mut opportunites {
        opportunite.prix = Some(forge.clone());
        opportunite.offre.prix = Some(forge.clone());
    }
    let forfaits = Forfaits::depuis_opportunites(&opportunites, &compte.catalogue, None).unwrap();
    for forfait in forfaits {
        match forfait.offre_id.as_str() {
            "offre-fixture-migration" => {
                assert_eq!(
                    forfait.prix.map(|p| (p.minimum, p.maximum)),
                    Some((123, 456))
                )
            }
            _ => assert_eq!(forfait.prix, None),
        }
    }
}

#[test]
fn appariement_avec_les_competences_disponibles() {
    let compte = compte();
    let forfaits = Forfaits::depuis_opportunites(
        &opportunites(&compte),
        &compte.catalogue,
        Some(&compte.competences),
    )
    .unwrap();
    for forfait in &forfaits {
        let attendu: Vec<String> = match forfait.offre_id.as_str() {
            "offre-fixture-migration" => vec!["competence-fixture-java".into()],
            // Seule compétence possible, mais personne de disponible.
            _ => vec![],
        };
        assert_eq!(forfait.competences.as_ref(), Some(&attendu));
    }
}

#[test]
fn offre_non_citable_refusee() {
    let compte = compte();
    let opportunites = opportunites(&compte);
    let mut catalogue = compte.catalogue.clone();
    catalogue
        .offres
        .retain(|o| o.id != "offre-fixture-durcissement");
    assert_eq!(
        Forfaits::depuis_opportunites(&opportunites, &catalogue, None),
        Err(ErreurForfait::OffreNonCitable(
            "offre-fixture-durcissement".into()
        ))
    );
}
