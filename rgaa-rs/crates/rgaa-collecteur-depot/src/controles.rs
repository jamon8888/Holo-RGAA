use rgaa_core::CriterionStatus;
use serde::{Deserialize, Serialize};

use crate::{ConstatFin, ErreurCollecte, EtatFin, Inventaire, RequeteVulnerabilites};

const DONNEES: &str = include_str!("../data/controles.toml");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Automatisation {
    Automatique,
    Assiste,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Controle {
    pub id: String,
    pub reference: String,
    pub source_capture: String,
    pub seuil: String,
    pub automatisation: Automatisation,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResultatControle {
    pub id: String,
    pub automatisation: Automatisation,
    pub statut: CriterionStatus,
    pub motif: String,
}

/// Contrôles déclarés en données (F-REF-1).
#[must_use = "les contrôles déclarés doivent être traités"]
pub fn controles() -> Result<Vec<Controle>, ErreurCollecte> {
    #[derive(Deserialize)]
    struct Fichier {
        controles: Vec<Controle>,
    }
    toml::from_str::<Fichier>(DONNEES)
        .map(|f| f.controles)
        .map_err(|e| ErreurCollecte::Donnees(e.to_string()))
}

pub(crate) fn conclure(
    inventaire: &Inventaire,
    fins: &[ConstatFin],
    vulnerabilites: &RequeteVulnerabilites,
) -> Result<Vec<ResultatControle>, ErreurCollecte> {
    controles()?
        .into_iter()
        .map(|c| {
            let (statut, motif) = match c.id.as_str() {
                "depot.inventaire" => complet(inventaire),
                "depot.fin_de_vie" => fin_de_vie(inventaire, fins),
                "depot.vulnerabilites" => vulnerables(inventaire, vulnerabilites),
                _ if inventaire.dependances.is_empty() => sans_objet(inventaire),
                _ => revoir("criticité à juger par un relecteur".into()),
            };
            Ok(ResultatControle {
                id: c.id,
                automatisation: c.automatisation,
                statut,
                motif,
            })
        })
        .collect()
}

type Verdict = (CriterionStatus, String);

fn revoir(motif: String) -> Verdict {
    (CriterionStatus::NeedsReview, motif)
}

/// Sans dépendance : non applicable, sauf si une lacune a pu en cacher.
fn sans_objet(inventaire: &Inventaire) -> Verdict {
    if inventaire.lacunes.is_empty() {
        (CriterionStatus::NotApplicable, "aucune dépendance".into())
    } else {
        revoir("inventaire incomplet".into())
    }
}

fn complet(inventaire: &Inventaire) -> Verdict {
    if !inventaire.lacunes.is_empty() {
        revoir(format!("{} lacune(s)", inventaire.lacunes.len()))
    } else if inventaire.fichiers.is_empty() {
        (CriterionStatus::NotApplicable, "aucun manifeste".into())
    } else {
        (
            CriterionStatus::Pass,
            format!("{} fichier(s) lu(s)", inventaire.fichiers.len()),
        )
    }
}

fn fin_de_vie(inventaire: &Inventaire, fins: &[ConstatFin]) -> Verdict {
    let depassees = fins.iter().filter(|f| f.etat == EtatFin::Depassee).count();
    if depassees > 0 {
        return (
            CriterionStatus::Fail,
            format!("{depassees} dépendance(s) en fin de vie"),
        );
    }
    if inventaire.dependances.is_empty() {
        return sans_objet(inventaire);
    }
    let couvertes = fins.iter().filter(|f| f.etat == EtatFin::Maintenue).count();
    if couvertes == inventaire.dependances.len() && inventaire.lacunes.is_empty() {
        (CriterionStatus::Pass, "toutes maintenues".into())
    } else {
        revoir(format!(
            "{} dépendance(s) sans date de fin sourcée ou sans version, {} lacune(s)",
            inventaire.dependances.len() - couvertes,
            inventaire.lacunes.len()
        ))
    }
}

fn vulnerables(inventaire: &Inventaire, requete: &RequeteVulnerabilites) -> Verdict {
    match requete {
        _ if inventaire.dependances.is_empty() => sans_objet(inventaire),
        RequeteVulnerabilites::NonAutorisee => {
            revoir("requête tierce non autorisée par le mandat".into())
        }
        RequeteVulnerabilites::Echec {
            vulnerabilites,
            motif,
        } => {
            if vulnerabilites.is_empty() {
                revoir(format!("requête OSV en échec: {motif}"))
            } else {
                (
                    CriterionStatus::Fail,
                    format!(
                        "{} paquet(s) vulnérable(s) (requête incomplète)",
                        vulnerabilites.len()
                    ),
                )
            }
        }
        RequeteVulnerabilites::Faite {
            vulnerabilites,
            non_interrogees,
            ..
        } => {
            if !vulnerabilites.is_empty() {
                (
                    CriterionStatus::Fail,
                    format!("{} paquet(s) vulnérable(s)", vulnerabilites.len()),
                )
            } else if *non_interrogees > 0 || !inventaire.lacunes.is_empty() {
                revoir(format!(
                    "{non_interrogees} dépendance(s) non interrogée(s), {} lacune(s)",
                    inventaire.lacunes.len()
                ))
            } else {
                (
                    CriterionStatus::Pass,
                    "aucune vulnérabilité connue d'OSV".into(),
                )
            }
        }
    }
}
