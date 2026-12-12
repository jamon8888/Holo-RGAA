//! Règles déterministes reliant des constats prouvés aux offres validées.

pub mod cycle;
pub mod forfait;

use std::{cmp::Reverse, collections::HashSet};

use chrono::NaiveDate;
use rgaa_catalogue::{citable_offers, Catalogue, FourchettePrix, Offre};
use rgaa_core::{CriterionStatus, Finding};
use rgaa_leviers::{usable_levers, Registre};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Taille maximale acceptée pour le fichier de règles.
pub const MAX_OPPORTUNITES_BYTES: usize = 1024 * 1024;

/// Règles déterministes versionnées livrées avec le moteur.
pub const REGLES_TOML: &str = include_str!("../opportunites.toml");

/// Charge les règles versionnées livrées dans le dépôt.
pub fn regles_du_depot() -> Result<Regles, ErreurChargement> {
    depuis_toml(REGLES_TOML)
}

const CONTROLES_METIER: &[&str] = &[
    "deliv.spf.present",
    "deliv.dmarc.present",
    "deliv.mx.present",
    "secu.hsts",
    "secu.csp",
    "traceurs.avant-consentement",
    "depot.inventaire",
];

/// Ensemble versionné de règles d'opportunités.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Regles {
    pub schema_version: u32,
    pub regles: Vec<Regle>,
}

/// Règle déterministe de correspondance entre un constat et une offre.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Regle {
    pub id: String,
    #[serde(default)]
    pub controles_rgaa: Vec<String>,
    #[serde(default)]
    pub mecanismes: Vec<String>,
    pub offre_id: String,
    pub levier_id: String,
    pub origine: OrigineConstat,
    #[serde(default)]
    pub pourquoi_maintenant: Option<String>,
}

/// Erreurs de lecture ou de décodage des règles.
#[derive(Debug, Error)]
pub enum ErreurChargement {
    #[error("les règles dépassent la taille maximale de {MAX_OPPORTUNITES_BYTES} octets")]
    TropVolumineux,
    #[error("version de schéma non prise en charge: {0}")]
    VersionInconnue(u32),
    #[error("TOML invalide: {0}")]
    Toml(#[from] toml::de::Error),
}

/// Charge des règles TOML après contrôle de leur taille.
#[must_use = "les erreurs de chargement doivent être traitées"]
pub fn depuis_toml(source: &str) -> Result<Regles, ErreurChargement> {
    if source.len() > MAX_OPPORTUNITES_BYTES {
        return Err(ErreurChargement::TropVolumineux);
    }
    let regles: Regles = toml::from_str(source)?;
    if regles.schema_version != 1 {
        return Err(ErreurChargement::VersionInconnue(regles.schema_version));
    }
    Ok(regles)
}

/// Violations d'invariants dans les règles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    IdentifiantVide,
    IdentifiantDuplique(String),
    AucunDeclencheur(String),
    ControleInvalide { regle: String, controle: String },
    OffreInexistante { regle: String, offre: String },
    ControleInexistant { regle: String, controle: String },
}

/// Vérifie les identifiants, déclencheurs, critères RGAA ou contrôles métier et offres référencées.
#[must_use = "les violations doivent être corrigées avant publication"]
pub fn validate(regles: &Regles, catalogue: &Catalogue) -> Result<(), Vec<Violation>> {
    let mut violations = Vec::new();
    let mut ids = HashSet::with_capacity(regles.regles.len());
    for regle in &regles.regles {
        if regle.id.trim().is_empty() {
            violations.push(Violation::IdentifiantVide);
        } else if !ids.insert(&regle.id) {
            violations.push(Violation::IdentifiantDuplique(regle.id.clone()));
        }
        if regle.controles_rgaa.is_empty() && regle.mecanismes.is_empty() {
            violations.push(Violation::AucunDeclencheur(regle.id.clone()));
        }
        for controle in &regle.controles_rgaa {
            if CONTROLES_METIER.contains(&controle.as_str())
                || rgaa_core::RgaaCriteria::find(controle).is_some()
            {
                continue;
            }
            let mut parties = controle.split('.');
            let valide = parties.next().is_some_and(|partie| {
                !partie.is_empty() && partie.bytes().all(|b| b.is_ascii_digit())
            }) && parties.next().is_some_and(|partie| {
                !partie.is_empty() && partie.bytes().all(|b| b.is_ascii_digit())
            }) && parties.next().is_none();
            if !valide {
                violations.push(Violation::ControleInvalide {
                    regle: regle.id.clone(),
                    controle: controle.clone(),
                });
            } else {
                violations.push(Violation::ControleInexistant {
                    regle: regle.id.clone(),
                    controle: controle.clone(),
                });
            }
        }
        if !catalogue
            .offres
            .iter()
            .any(|offre| offre.id == regle.offre_id)
        {
            violations.push(Violation::OffreInexistante {
                regle: regle.id.clone(),
                offre: regle.offre_id.clone(),
            });
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// Origine du déclencheur constaté.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrigineConstat {
    VerdictAutomatique,
    DecisionRevue,
}

/// Constat et impact explicitement saisis ou attribués par le relecteur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Constat {
    pub controle_rgaa: Option<String>,
    pub mecanisme: Option<String>,
    pub actif: String,
    pub origine: OrigineConstat,
    pub empreinte_preuve: String,
    pub impact_relecteur: Option<i32>,
    pub proposition_impact_machine: Option<i32>,
}

/// Type de blocker pour une opportunité (F-AR-8, #829).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockerType {
    A11y,
    Perf,
    Contenu,
    Reglementaire,
    Eaa,
}

/// Blocker attaché à une opportunité : un constat bloquant sur la page cible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocker {
    pub type_bloqueur: BlockerType,
    pub actif: String,
    pub empreinte_preuve: String,
    pub severite: i32,
}

/// Opportunité issue d'une règle, avec les éléments commerciaux validés en source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opportunite {
    pub regle_id: String,
    pub offre: Offre,
    pub actif: String,
    pub levier_id: String,
    pub pourquoi_maintenant: Option<String>,
    pub preuves: Vec<String>,
    pub impact_relecteur: Option<i32>,
    /// Proposition d'affichage éventuelle ; elle ne participe jamais au classement.
    pub proposition_impact_machine: Option<i32>,
    /// Copie exacte de la fourchette de l'offre du catalogue.
    pub prix: Option<FourchettePrix>,
    /// Blockers a11y/perf/contenu/reglementaire/eaa sur la page cible (F-AR-8, #829).
    pub blockers: Vec<Blocker>,
}

/// Évalue les règles sans effet de bord et classe par impact du relecteur uniquement.
#[must_use = "les opportunités calculées doivent être utilisées"]
pub fn evaluate(
    regles: &Regles,
    catalogue: &Catalogue,
    leviers: &Registre,
    constats: &[Constat],
    now: NaiveDate,
) -> Vec<Opportunite> {
    let offres: Vec<_> = citable_offers(catalogue).collect();
    let leviers: Vec<_> = usable_levers(leviers, now).collect();
    let mut opportunites = Vec::new();
    for regle in &regles.regles {
        let Some(offre) = offres.iter().find(|offre| offre.id == regle.offre_id) else {
            continue;
        };
        let Some(levier) = leviers.iter().find(|levier| levier.id == regle.levier_id) else {
            continue;
        };
        let mut par_actif: Vec<(String, Vec<&Constat>)> = Vec::new();
        for constat in constats {
            if !constat.empreinte_preuve.starts_with("sha256:")
                || constat.empreinte_preuve.len() == "sha256:".len()
                || constat.origine != regle.origine
            {
                continue;
            }
            let correspond = regle
                .controles_rgaa
                .iter()
                .any(|id| constat.controle_rgaa.as_ref() == Some(id))
                || regle
                    .mecanismes
                    .iter()
                    .any(|id| constat.mecanisme.as_ref() == Some(id));
            if correspond {
                if let Some((_, matching)) = par_actif
                    .iter_mut()
                    .find(|(actif, _)| actif == &constat.actif)
                {
                    matching.push(constat);
                } else {
                    par_actif.push((constat.actif.clone(), vec![constat]));
                }
            }
        }
        for (actif, constats_actif) in par_actif {
            let preuves: Vec<_> = constats_actif
                .iter()
                .map(|constat| constat.empreinte_preuve.clone())
                .collect();
            if preuves.is_empty() {
                continue;
            }
            let impact_relecteur = constats_actif
                .iter()
                .filter_map(|constat| constat.impact_relecteur)
                .max();
            let proposition_impact_machine = constats_actif
                .iter()
                .filter_map(|constat| constat.proposition_impact_machine)
                .max();
            let mut offre = (*offre).clone();
            offre.prix = offre.prix.filter(|prix| prix.validation.is_some());
            let prix = offre.prix.clone();
            opportunites.push(Opportunite {
                regle_id: regle.id.clone(),
                offre,
                actif,
                levier_id: levier.id.clone(),
                pourquoi_maintenant: regle.pourquoi_maintenant.clone(),
                preuves,
                impact_relecteur,
                proposition_impact_machine,
                prix,
                blockers: Vec::new(),
            });
        }
    }
    opportunites.sort_by_key(|opportunite| Reverse(opportunite.impact_relecteur));
    opportunites
}

/// Attache les blockers aux opportunités en fonction des constats d'audit présents
/// dans le bundle (F-AR-8, #829).
///
/// Pour chaque opportunité, cherche dans le bundle les constats bloquants (a11y, perf,
/// contenu, reglementaire, eaa) qui concernent la même page (actif). Les blockers
/// partagent le même bundle de preuve que l'audit de la page cible (F-CYC-2).
pub fn attacher_blockers(opportunites: &mut [Opportunite], bundle: &rgaa_core::AuditBundle) {
    // Indexer les constats par actif (page URL)
    let mut constats_par_actif: std::collections::HashMap<String, Vec<&Finding>> =
        std::collections::HashMap::new();
    for finding in &bundle.findings {
        constats_par_actif
            .entry(finding.url.clone())
            .or_default()
            .push(finding);
    }

    // Mapper les critères RGAA vers les types de blockers
    let criterion_to_blocker_type = |criterion_id: &str| -> Option<BlockerType> {
        if criterion_id.starts_with("1.")
            || criterion_id.starts_with("2.")
            || criterion_id.starts_with("3.")
            || criterion_id.starts_with("4.")
            || criterion_id.starts_with("5.")
            || criterion_id.starts_with("6.")
            || criterion_id.starts_with("7.")
            || criterion_id.starts_with("8.")
            || criterion_id.starts_with("9.")
            || criterion_id.starts_with("10.")
            || criterion_id.starts_with("11.")
            || criterion_id.starts_with("12.")
            || criterion_id.starts_with("13.")
        {
            Some(BlockerType::A11y)
        } else if criterion_id.starts_with("perf.") {
            Some(BlockerType::Perf)
        } else if criterion_id.starts_with("contenu.") {
            Some(BlockerType::Contenu)
        } else if criterion_id.starts_with("secu.") || criterion_id.starts_with("deliv.") {
            Some(BlockerType::Reglementaire)
        } else if criterion_id.starts_with("eaa.") {
            Some(BlockerType::Eaa)
        } else {
            None
        }
    };

    for opportunite in opportunites {
        let Some(constats_page) = constats_par_actif.get(&opportunite.actif) else {
            continue;
        };
        let mut blockers = Vec::new();
        for finding in constats_page {
            // Seul un constat en échec bloque : un critère conforme n'est pas un blocker.
            if finding.status != CriterionStatus::Fail {
                continue;
            }
            if let Some(criterion_id) = &finding.criterion_id {
                let criterion_str = criterion_id.finding_wire_id();
                let criterion_str: &str = criterion_str.as_ref();
                if let Some(blocker_type) = criterion_to_blocker_type(criterion_str) {
                    // Déduire la sévérité du finding
                    let severite = finding
                        .severity
                        .as_deref()
                        .map(|s| match s {
                            "Critical" => 4,
                            "High" => 3,
                            "Medium" => 2,
                            "Low" => 1,
                            _ => 1,
                        })
                        .unwrap_or(1);
                    blockers.push(Blocker {
                        type_bloqueur: blocker_type,
                        actif: opportunite.actif.clone(),
                        empreinte_preuve: rgaa_core::FindingFingerprint::from_finding(finding),
                        severite,
                    });
                }
            }
        }
        if !blockers.is_empty() {
            opportunite.blockers = blockers;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};
    use rgaa_catalogue::{Catalogue, Validation};
    use rgaa_leviers::{Levier, Registre};

    // Fixtures fictives : elles ne représentent aucune offre ni aucun levier commercial réel.
    fn offre(validee: bool, prix: Option<FourchettePrix>) -> Offre {
        Offre {
            id: "offre-fixture".into(),
            intitule: "offre fictive".into(),
            description: "fixture fictive".into(),
            unite: "test".into(),
            validation: validee.then(|| Validation {
                relecteur: "relecteur-fixture".into(),
                date: DateTime::<Utc>::from_timestamp(0, 0).unwrap(),
            }),
            prix,
        }
    }
    fn prix() -> FourchettePrix {
        FourchettePrix {
            minimum: 123,
            maximum: 456,
            devise: "EUR-fixture".into(),
            validation: Some(Validation {
                relecteur: "relecteur-fixture".into(),
                date: DateTime::<Utc>::from_timestamp(0, 0).unwrap(),
            }),
        }
    }
    fn catalogue(validee: bool) -> Catalogue {
        Catalogue {
            offres: vec![offre(validee, Some(prix()))],
        }
    }
    fn leviers(revu: bool) -> Registre {
        Registre {
            schema_version: 1,
            leviers: vec![Levier {
                id: "levier-fixture".into(),
                texte: "levier fictif".into(),
                etat: "fixture".into(),
                date: "2026-01-01".into(),
                source: "fixture".into(),
                date_revue_humaine: revu.then(|| "2026-01-02".into()),
            }],
        }
    }
    fn regles() -> Regles {
        Regles {
            schema_version: 1,
            regles: vec![Regle {
                id: "regle-fixture".into(),
                controles_rgaa: vec!["1.1".into()],
                mecanismes: vec![],
                offre_id: "offre-fixture".into(),
                levier_id: "levier-fixture".into(),
                origine: OrigineConstat::VerdictAutomatique,
                pourquoi_maintenant: Some("motif fictif".into()),
            }],
        }
    }
    fn constat(actif: &str, hash: &str, impact: Option<i32>, proposition: Option<i32>) -> Constat {
        Constat {
            controle_rgaa: Some("1.1".into()),
            mecanisme: None,
            actif: actif.into(),
            origine: OrigineConstat::VerdictAutomatique,
            empreinte_preuve: hash.into(),
            impact_relecteur: impact,
            proposition_impact_machine: proposition,
        }
    }
    fn eval(catalogue: &Catalogue, leviers: &Registre, constats: &[Constat]) -> Vec<Opportunite> {
        evaluate(
            &regles(),
            catalogue,
            leviers,
            constats,
            NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
        )
    }

    #[test]
    fn conditions_prix_et_classement_table_driven() {
        let preuve = [constat("actif-fixture", "sha256:fixture", Some(1), None)];
        let cas = [
            (
                "offre non validée",
                catalogue(false),
                leviers(true),
                vec![],
                0,
            ),
            (
                "levier non revu",
                catalogue(true),
                leviers(false),
                vec![],
                0,
            ),
            ("sans preuve", catalogue(true), leviers(true), vec![], 0),
            (
                "valide avec preuve",
                catalogue(true),
                leviers(true),
                preuve.to_vec(),
                1,
            ),
        ];
        for (nom, catalogue, leviers, constats, attendu) in cas {
            assert_eq!(
                eval(&catalogue, &leviers, &constats).len(),
                attendu,
                "{nom}"
            );
        }
        let sortie = eval(&catalogue(true), &leviers(true), &preuve);
        assert_eq!(sortie[0].prix, catalogue(true).offres[0].prix);

        let actifs = [
            constat("actif-bas", "sha256:hash-bas", Some(2), Some(99)),
            constat("actif-haut", "sha256:hash-haut", Some(9), Some(-1)),
        ];
        let sortie = eval(&catalogue(true), &leviers(true), &actifs);
        assert_eq!(
            sortie.iter().map(|o| o.actif.as_str()).collect::<Vec<_>>(),
            ["actif-haut", "actif-bas"]
        );
        let egalite = [
            constat("actif-z", "sha256:hash-z", Some(4), None),
            constat("actif-a", "sha256:hash-a", Some(4), None),
        ];
        let sortie = eval(&catalogue(true), &leviers(true), &egalite);
        assert_eq!(
            sortie.iter().map(|o| o.actif.as_str()).collect::<Vec<_>>(),
            ["actif-z", "actif-a"]
        );

        let mut regles_revue = regles();
        regles_revue.regles[0].origine = OrigineConstat::DecisionRevue;
        let mut decision = preuve[0].clone();
        decision.origine = OrigineConstat::DecisionRevue;
        assert_eq!(
            evaluate(
                &regles_revue,
                &catalogue(true),
                &leviers(true),
                &[decision],
                NaiveDate::from_ymd_opt(2026, 2, 1).unwrap()
            )
            .len(),
            1
        );
    }

    #[test]
    fn rejette_controle_au_format_invalide_et_offre_inexistante() {
        let mut regles = regles();
        regles.regles[0].controles_rgaa = vec!["999".into()];
        regles.regles[0].offre_id = "absente".into();
        let erreurs = validate(&regles, &catalogue(true)).unwrap_err();
        assert!(erreurs
            .iter()
            .any(|v| matches!(v, Violation::ControleInvalide { .. })));
        assert!(erreurs
            .iter()
            .any(|v| matches!(v, Violation::OffreInexistante { .. })));
    }

    #[test]
    fn chargement_refuse_champ_inconnu() {
        let source = "schema_version = 1\nchamp = true\n";
        assert!(matches!(
            depuis_toml(source),
            Err(ErreurChargement::Toml(_))
        ));
    }

    #[test]
    fn regles_du_depot_citent_des_controles_et_offres_existants() {
        let regles = regles_du_depot().expect("règles livrées valides");
        let catalogue = rgaa_catalogue::gabarits().expect("gabarits livrés valides");
        assert!(validate(&regles, &catalogue).is_ok());
        assert!(!regles.regles.is_empty());
    }

    #[test]
    fn attacher_blockers_ignore_les_constats_non_en_echec() {
        let finding = |id: &str, status: &str| -> rgaa_core::Finding {
            serde_json::from_value(serde_json::json!({
                "id": id, "rule": "r", "criterion_id": "1.1", "url": "actif-fixture",
                "target": id, "component_path": null, "evidence": [], "status": status,
                "severity": "High", "description": null, "remediation": null,
            }))
            .unwrap()
        };
        let mut bundle = rgaa_core::AuditBundle::new("a", "actif-fixture", Default::default());
        bundle.findings = vec![finding("ok", "pass"), finding("ko", "fail")];
        let mut opportunites = eval(
            &catalogue(true),
            &leviers(true),
            &[constat("actif-fixture", "sha256:fixture", Some(1), None)],
        );
        attacher_blockers(&mut opportunites, &bundle);
        assert_eq!(opportunites[0].blockers.len(), 1);
        assert_eq!(opportunites[0].blockers[0].severite, 3);
    }
}
