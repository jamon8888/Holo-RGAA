//! F-AUD-12 — UX et parcours, sous mandat (niveau *Assisté*).
//!
//! Un parcours est capturé sur le poste de l'agence ; il peut contenir des pages
//! authentifiées. [`analyser`] en tire des mesures déterministes (étapes,
//! formulaires, impasses, longueur) **sans rendre de verdict** : tout passe en revue
//! (R3). La seule sortie vers un modèle est [`Parcours::contenu_pour_modele`], qui
//! refuse toute route hors du poste pour un parcours authentifié (NF-1).

use serde::{Deserialize, Serialize};

use crate::error::RgaaError;
use crate::provider::LlmSettings;

/// Parcours capturé, dans l'ordre où l'utilisateur l'a suivi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parcours {
    pub nom: String,
    /// Au moins une étape derrière une connexion : le parcours ne quitte pas le poste.
    pub authentifie: bool,
    pub etapes: Vec<EtapeParcours>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EtapeParcours {
    pub url: String,
    pub titre: String,
    #[serde(default)]
    pub formulaires: Vec<Formulaire>,
    /// URL atteignables depuis l'étape (liens, boutons, soumissions).
    #[serde(default)]
    pub sorties: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Formulaire {
    pub champs: u32,
    pub obligatoires: u32,
}

/// Mesures d'un parcours. Niveau *Assisté* : propositions à revoir, jamais un verdict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalyseParcours {
    /// Nombre d'étapes.
    pub longueur: usize,
    pub formulaires: usize,
    pub champs: u32,
    pub champs_obligatoires: u32,
    /// URL des étapes sans aucune sortie, hors étape finale (le but atteint).
    pub impasses: Vec<String>,
    /// Étapes dont aucune sortie ne mène à l'étape suivante du parcours capturé.
    pub ruptures: Vec<String>,
    /// Toujours `true` : le relecteur pose l'impact (R3).
    pub a_revoir: bool,
}

/// Mesures déterministes d'un parcours ; aucun appel réseau, aucun modèle.
#[must_use]
pub fn analyser(parcours: &Parcours) -> AnalyseParcours {
    let etapes = &parcours.etapes;
    let formulaires = etapes.iter().flat_map(|e| &e.formulaires);
    let mut impasses = Vec::new();
    let mut ruptures = Vec::new();
    for (etape, suivante) in etapes.iter().zip(etapes.iter().skip(1)) {
        if etape.sorties.is_empty() {
            impasses.push(etape.url.clone());
        } else if !etape.sorties.contains(&suivante.url) {
            ruptures.push(etape.url.clone());
        }
    }
    AnalyseParcours {
        longueur: etapes.len(),
        formulaires: formulaires.clone().count(),
        champs: formulaires.clone().map(|f| f.champs).sum(),
        champs_obligatoires: formulaires.map(|f| f.obligatoires).sum(),
        impasses,
        ruptures,
        a_revoir: true,
    }
}

impl Parcours {
    /// Contenu du parcours pour un modèle, pour la proposition *Assistée*.
    ///
    /// # Errors
    /// Parcours authentifié et route hors du poste (mode `managed` ou tout
    /// fournisseur distant) : voir [`LlmSettings::ensure_accepts_authenticated_page`].
    /// [`RgaaError::Analysis`] si la sérialisation échoue.
    pub fn contenu_pour_modele(&self, route: &LlmSettings) -> Result<String, RgaaError> {
        if self.authentifie {
            route.ensure_accepts_authenticated_page()?;
        }
        serde_json::to_string(self).map_err(|e| RgaaError::Analysis {
            plugin: "parcours".to_string(),
            message: e.to_string(),
        })
    }
}
