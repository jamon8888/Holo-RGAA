//! Fixtures déterministes des trois familles (F-AUD-11) : aucune horloge, aucun réseau.

use std::collections::HashSet;

use rgaa_audit_contenu::{Automatisation, Constat, ContenuAuditor, Page};
use rgaa_core::CriterionStatus;

const ANNEE: i32 = 2026;

fn page(url: &str, texte: &str) -> Page {
    Page {
        url: url.into(),
        texte: texte.into(),
    }
}

fn constats(pages: &[Page], controle: &str) -> Vec<Constat> {
    ContenuAuditor::auditer(pages, ANNEE)
        .expect("audit")
        .into_iter()
        .filter(|c| c.controle == controle)
        .collect()
}

#[test]
fn les_donnees_declarent_trois_familles_assistees_et_sourcees() {
    let controles = ContenuAuditor::controles().expect("controles.toml");
    let ids: HashSet<_> = controles.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids.len(), controles.len(), "identifiants uniques");
    let familles: HashSet<_> = controles.iter().map(|c| c.famille.as_str()).collect();
    assert_eq!(
        familles,
        HashSet::from([
            "contenu-obsolescence",
            "contenu-doublons",
            "contenu-lisibilite"
        ])
    );
    for c in controles {
        assert_eq!(c.automatisation, Automatisation::Assiste, "{}", c.id);
        assert!(!c.source.trim().is_empty(), "{}", c.id);
        assert!(
            c.seuils.iter().all(|s| !s.source.trim().is_empty()),
            "{}",
            c.id
        );
        assert!(
            c.mentions.iter().all(|m| !m.source.trim().is_empty()),
            "{}",
            c.id
        );
    }
}

#[test]
fn obsolescence_annee_ancienne_proposee_avec_preuve() {
    let vieille = page(
        "https://exemple.fr/actus",
        "Nos actualités. Salon 2019 : venez nous voir. © 2018-2021 Exemple SA",
    );
    let fraiche = page("https://exemple.fr/", "Bienvenue. © 2026 Exemple SA");
    let trouves = constats(&[vieille, fraiche], "contenu.obsolescence.annees");
    assert_eq!(trouves.len(), 1);
    let c = &trouves[0];
    assert_eq!(c.preuve.pages, ["https://exemple.fr/actus"]);
    assert_eq!(c.preuve.mesure.nom, "annee_la_plus_recente");
    assert_eq!(c.preuve.mesure.valeur, 2021.0);
    assert!(c.preuve.extrait.contains("2021"), "{}", c.preuve.extrait);
    assert_eq!(c.preuve.empreintes[0].len(), 64);
}

#[test]
fn obsolescence_seuil_et_annees_futures() {
    // Un an d'écart reste sous le seuil ; une année future n'est pas une année citée valide.
    let pages = [
        page("https://exemple.fr/a", "Tarifs 2025."),
        page("https://exemple.fr/b", "Objectif 2030, bilan 2020."),
    ];
    let trouves = constats(&pages, "contenu.obsolescence.annees");
    assert_eq!(trouves.len(), 1);
    assert_eq!(trouves[0].preuve.pages, ["https://exemple.fr/b"]);
    assert_eq!(trouves[0].preuve.mesure.valeur, 2020.0);
}

#[test]
fn obsolescence_mention_perimee() {
    let pages = [
        page(
            "https://exemple.fr/aide",
            "Pour lire nos vidéos, installez Adobe Flash Player et utilisez Internet Explorer.",
        ),
        page(
            "https://exemple.fr/ok",
            "Compatible avec Windows 70 et tous les navigateurs.",
        ),
    ];
    let trouves = constats(&pages, "contenu.obsolescence.mentions");
    let mesures: Vec<_> = trouves.iter().map(|c| c.preuve.mesure.valeur).collect();
    assert_eq!(mesures, [2020.0, 2022.0]);
    assert!(trouves
        .iter()
        .all(|c| c.preuve.pages == ["https://exemple.fr/aide"]));
    assert!(trouves[0].preuve.extrait.contains("Flash Player"));
}

#[test]
fn doublons_quasi_identiques_et_pages_distinctes() {
    let base = "Notre agence accompagne les collectivités dans la mise en accessibilité de leurs sites. \
                Nous réalisons des audits complets, formons les équipes et suivons les corrections jusqu'à la conformité.";
    let pages = [
        page("https://exemple.fr/a", &format!("{base} Contact : Paris.")),
        page("https://exemple.fr/b", &format!("{base} Contact : Lyon.")),
        page(
            "https://exemple.fr/c",
            "Une page tout à fait différente qui parle de recettes de cuisine, de légumes de saison \
             et de desserts au chocolat pour les fêtes de fin d'année en famille.",
        ),
        page("https://exemple.fr/court", "Accueil"),
        page("https://exemple.fr/court-bis", "Accueil"),
    ];
    let trouves = constats(&pages, "contenu.doublons");
    assert_eq!(trouves.len(), 1, "{trouves:#?}");
    let c = &trouves[0];
    assert_eq!(
        c.preuve.pages,
        ["https://exemple.fr/a", "https://exemple.fr/b"]
    );
    assert_eq!(c.preuve.empreintes.len(), 2);
    assert!(c.preuve.mesure.valeur >= 0.8 && c.preuve.mesure.valeur < 1.0);
}

#[test]
fn lisibilite_texte_difficile_propose_texte_simple_non() {
    let pages = [
        page(
            "https://exemple.fr/simple",
            include_str!("fixtures/lisible.txt"),
        ),
        page(
            "https://exemple.fr/jargon",
            include_str!("fixtures/difficile.txt"),
        ),
        page(
            "https://exemple.fr/court",
            "Réglementation interministérielle institutionnalisée.",
        ),
    ];
    let trouves = constats(&pages, "contenu.lisibilite");
    assert_eq!(trouves.len(), 1, "{trouves:#?}");
    let c = &trouves[0];
    assert_eq!(c.preuve.pages, ["https://exemple.fr/jargon"]);
    assert_eq!(c.preuve.mesure.nom, "indice_kandel_moles");
    assert!(c.preuve.mesure.valeur < 50.0);
    assert!(!c.preuve.extrait.is_empty());
}

#[test]
fn tout_constat_est_a_revoir_et_etiquete_par_famille() {
    let pages = [
        page(
            "https://exemple.fr/x",
            include_str!("fixtures/difficile.txt"),
        ),
        page(
            "https://exemple.fr/y",
            include_str!("fixtures/difficile.txt"),
        ),
        page("https://exemple.fr/z", "Téléchargez Flash Player. © 2015"),
    ];
    let a = ContenuAuditor::auditer(&pages, ANNEE).expect("audit");
    let familles: HashSet<_> = a.iter().map(|c| c.famille.as_str()).collect();
    assert_eq!(familles.len(), 3, "{a:#?}");
    assert!(a.iter().all(|c| c.statut == CriterionStatus::NeedsReview));
    assert_eq!(
        a,
        ContenuAuditor::auditer(&pages, ANNEE).expect("audit"),
        "déterministe"
    );
}
