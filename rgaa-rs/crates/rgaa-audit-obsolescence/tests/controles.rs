//! Fixtures pass / fail / à revoir pour `obso.fin-de-vie`, sans réseau.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::NaiveDate;
use rgaa_audit_obsolescence::{AuditeurObsolescence, Referentiel, Verdict};
use rgaa_collecteur_depot::FinsDeVie;
use rgaa_collecteur_domaine::{Composant, DetecteurStack, Observation, SourceStack};
use rgaa_core::CriterionStatus::{self, Fail, NeedsReview, Pass};
use serde::Deserialize;

const ID: &str = "obso.fin-de-vie";

fn date(texte: &str) -> NaiveDate {
    texte.parse().unwrap()
}

fn composant(nom: &str, version: Option<&str>) -> Composant {
    Composant {
        nom: nom.into(),
        version: version.map(Into::into),
        source: SourceStack::EnTete,
        preuve: format!("x-powered-by: {nom}/{}", version.unwrap_or("")),
    }
}

/// Table fixture : seuls ces chiffres comptent pour les cas ci-dessous.
fn table() -> FinsDeVie {
    FinsDeVie::charger(
        r#"schema_version = 1
releve_le = "2026-12-09"
fins = [
  { produit = "php", version = "7.4", fin = "2022-11-28", source = "https://exemple.test/php" },
  { produit = "php", version = "8.5", fin = "2029-12-31", source = "https://exemple.test/php" },
  { produit = "php", version = "8", fin = "2000-01", source = "https://exemple.test/php-8" },
  { produit = "nginx", version = "1.29", fin = "2026-12", source = "https://exemple.test/nginx" },
]"#,
    )
    .unwrap()
}

fn auditer(c: &[Composant]) -> Vec<Verdict> {
    AuditeurObsolescence::auditer(
        &Referentiel::integre().unwrap(),
        &table(),
        c,
        date("2026-12-09"),
    )
    .unwrap()
}

fn statut(nom: &str, version: Option<&str>) -> CriterionStatus {
    let v = auditer(&[composant(nom, version)]);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].controle, ID);
    v[0].statut.clone()
}

#[test]
fn fin_de_vie_passee_echoue_et_cite_la_ligne() {
    let v = auditer(&[composant("php", Some("7.4.33"))]);
    assert_eq!(v[0].statut, Fail);
    assert_eq!(v[0].fin.as_deref(), Some("2022-11-28"));
    assert_eq!(v[0].source.as_deref(), Some("https://exemple.test/php"));
    assert_eq!(v[0].observe, ["x-powered-by: php/7.4.33"]);
}

#[test]
fn fin_de_vie_a_venir_passe() {
    assert_eq!(statut("php", Some("8.5.1")), Pass);
    // Le jour même de la fin n'est pas une fin dépassée.
    let v = AuditeurObsolescence::auditer(
        &Referentiel::integre().unwrap(),
        &table(),
        &[composant("php", Some("7.4.1"))],
        date("2022-11-28"),
    )
    .unwrap();
    assert_eq!(v[0].statut, Pass);
}

#[test]
fn ce_qui_n_est_pas_date_reste_a_revoir_jamais_conforme() {
    assert_eq!(statut("php", None), NeedsReview, "version non exposée");
    assert_eq!(
        statut("wordpress", Some("6.4.2")),
        NeedsReview,
        "produit absent"
    );
    assert_eq!(
        statut("php", Some("7.40")),
        NeedsReview,
        "7.4 ne couvre pas 7.40"
    );
    assert_eq!(statut("php", Some("9.0.1")), NeedsReview, "cycle absent");
    // Fin donnée au mois : le mois en cours n'autorise ni « conforme » ni « échec ».
    assert_eq!(
        statut("nginx", Some("1.29.0")),
        NeedsReview,
        "fin 2026-12, jour 2026-12-09"
    );
    // La ligne la plus précise l'emporte (8.5 avant 8), quel que soit l'ordre du fichier.
    assert_eq!(statut("php", Some("8.5.0")), Pass);
    assert_eq!(statut("php", Some("8.2.0")), Fail);
}

#[test]
fn un_verdict_par_composant_dans_l_ordre_avec_l_empreinte_de_l_inventaire() {
    let composants = [composant("php", Some("8.5.1")), composant("nginx", None)];
    let v = auditer(&composants);
    assert_eq!(
        v.iter().map(|v| v.composant.as_str()).collect::<Vec<_>>(),
        ["php", "nginx"]
    );
    assert_eq!(v[0].empreinte_composants, v[1].empreinte_composants);
    assert_ne!(
        v[0].empreinte_composants,
        auditer(&composants[..1])[0].empreinte_composants
    );
    assert!(
        auditer(&[]).is_empty(),
        "aucun composant, aucun verdict : l'inventaire est un minimum"
    );
}

#[test]
fn referentiel_sans_source_ou_en_double_refuse() {
    let controle = |source: &str| {
        format!(
            "[[controles]]\nid = \"obso.fin-de-vie\"\nregle = \"fin-de-vie\"\nsource = \"{source}\"\n\
             automatisation = \"automatique\"\n"
        )
    };
    let charger = |corps: String| Referentiel::charger(&format!("schema_version = 1\n{corps}"));
    assert!(charger(controle("endoflife.date")).is_ok());
    assert!(charger(controle(" ")).is_err());
    assert!(charger(controle("endoflife.date").repeat(2)).is_err());
    assert!(charger(controle("x").replace("obso.", "secu.")).is_err());
    assert!(charger(controle("x").replace("automatique", "assiste")).is_err());
}

#[test]
fn table_embarquee_chaque_ligne_est_sourcee_et_datee() {
    let table = FinsDeVie::charger(include_str!("../data/fins-de-vie.toml")).unwrap();
    assert!(!table.fins.is_empty());
    for ligne in &table.fins {
        assert!(
            ligne.source.starts_with("https://endoflife.date/"),
            "{ligne:?}"
        );
        assert!(ligne.source.ends_with(&ligne.produit), "{ligne:?}");
    }
}

#[derive(Deserialize)]
struct StackDoree {
    url: String,
    en_tetes: BTreeMap<String, Vec<String>>,
    html: String,
    requetes: Vec<String>,
}

/// Sur les stacks dorées : aucun `pass` ni `fail` sans une ligne de la table qui couvre
/// exactement la version lue, et la date et la source du verdict sont celles de cette ligne.
#[test]
fn les_stacks_dorees_n_inventent_aucune_version_ni_date() {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rgaa-test-corpus/golden-stacks");
    let table = FinsDeVie::charger(include_str!("../data/fins-de-vie.toml")).unwrap();
    let referentiel = Referentiel::integre().unwrap();
    let (mut fails, mut revoir) = (Vec::new(), 0);
    for entree in std::fs::read_dir(corpus).unwrap() {
        let chemin = entree.unwrap().path();
        if chemin.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let compte: StackDoree =
            serde_json::from_str(&std::fs::read_to_string(&chemin).unwrap()).unwrap();
        let composants = DetecteurStack::detecter(Observation {
            url: &compte.url,
            en_tetes: &compte.en_tetes,
            html: &compte.html,
            requetes: &compte.requetes,
        });
        let verdicts =
            AuditeurObsolescence::auditer(&referentiel, &table, &composants, date("2026-12-09"))
                .unwrap();
        assert_eq!(verdicts.len(), composants.len());
        for (v, c) in verdicts.iter().zip(&composants) {
            let ligne = c
                .version
                .as_deref()
                .and_then(|ver| table.ligne(&c.nom, ver));
            match v.statut {
                Pass | Fail => {
                    let ligne = ligne.unwrap_or_else(|| panic!("verdict sans ligne : {v:?}"));
                    assert_eq!(v.fin.as_deref(), Some(ligne.fin.as_str()));
                    assert_eq!(v.source.as_deref(), Some(ligne.source.as_str()));
                    if v.statut == Fail {
                        fails.push(format!(
                            "{} {} {}",
                            chemin.file_stem().unwrap().to_string_lossy(),
                            c.nom,
                            ligne.version
                        ));
                    }
                }
                _ => revoir += 1,
            }
        }
    }
    // atelier-accessible expose PHP 8.1.2 : la ligne « 8.1 » (fin 2025-12-31) est dépassée.
    assert!(
        fails.iter().any(|f| f == "atelier-accessible php 8.1"),
        "{fails:?}"
    );
    assert!(revoir > 0);
}
