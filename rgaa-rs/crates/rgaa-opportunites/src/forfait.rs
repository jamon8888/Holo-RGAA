//! Opportunités transformées en forfaits ESN (PRD Compte F-ESN-2).
//!
//! Un forfait renvoie toujours à une opportunité (règle + actif) et ne porte que le prix validé du
//! catalogue (DC-5, R9) : celui de l'opportunité n'est jamais recopié. L'appariement avec les
//! compétences n'a lieu que si l'ESN fournit sa base.

use rgaa_catalogue::{citable_offers, Catalogue, FourchettePrix};
use serde::Deserialize;
use thiserror::Error;

use crate::Opportunite;

/// Base de compétences fournie par l'ESN.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BaseCompetences {
    pub competences: Vec<Competence>,
}

/// Compétence de l'ESN et offres du catalogue qu'elle sait livrer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Competence {
    pub id: String,
    pub offres: Vec<String>,
    /// Personnes disponibles ; zéro exclut la compétence de l'appariement.
    pub disponibles: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Forfait {
    /// Identifie l'opportunité d'origine avec `actif`.
    pub regle_id: String,
    pub actif: String,
    pub offre_id: String,
    pub intitule: String,
    pub unite: String,
    pub preuves: Vec<String>,
    /// Fourchette validée du catalogue, sinon rien (DC-5).
    pub prix: Option<FourchettePrix>,
    /// `None` : aucune base fournie ; `Some(vide)` : aucune compétence disponible.
    pub competences: Option<Vec<String>>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ErreurForfait {
    #[error("offre absente du catalogue ou non validée, non citable (R9) : {0}")]
    OffreNonCitable(String),
}

pub struct Forfaits;

impl Forfaits {
    /// Un forfait par opportunité, dans l'ordre reçu.
    #[must_use = "les forfaits calculés doivent être utilisés"]
    pub fn depuis_opportunites(
        opportunites: &[Opportunite],
        catalogue: &Catalogue,
        base: Option<&BaseCompetences>,
    ) -> Result<Vec<Forfait>, ErreurForfait> {
        opportunites
            .iter()
            .map(|opportunite| {
                let id = &opportunite.offre.id;
                let offre = citable_offers(catalogue)
                    .find(|offre| &offre.id == id)
                    .ok_or_else(|| ErreurForfait::OffreNonCitable(id.clone()))?;
                Ok(Forfait {
                    regle_id: opportunite.regle_id.clone(),
                    actif: opportunite.actif.clone(),
                    offre_id: offre.id.clone(),
                    intitule: offre.intitule.clone(),
                    unite: offre.unite.clone(),
                    preuves: opportunite.preuves.clone(),
                    prix: offre.prix.clone().filter(|p| p.validation.is_some()),
                    competences: base.map(|base| {
                        base.competences
                            .iter()
                            .filter(|c| c.disponibles > 0 && c.offres.contains(id))
                            .map(|c| c.id.clone())
                            .collect()
                    }),
                })
            })
            .collect()
    }
}
