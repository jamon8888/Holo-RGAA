//! Les connecteurs déclarés en données, vérifiés au chargement.

use crate::Erreur;
use serde::Deserialize;
use url::Url;

/// Le catalogue livré avec la crate.
pub const CATALOGUE: &str = include_str!("../connecteurs.toml");

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalogue {
    schema_version: u32,
    pub oauth: Fournisseur,
    pub connecteurs: Vec<Definition>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fournisseur {
    pub autorisation: Url,
    pub jeton: Url,
    pub revocation: Url,
    pub source: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub id: String,
    pub actif: bool,
    #[serde(default)]
    pub scopes: Vec<String>,
    pub api: Option<Url>,
    pub source: String,
}

impl Catalogue {
    /// Charge et vérifie un catalogue TOML.
    ///
    /// # Errors
    /// Refuse un scope qui n'est pas en lecture seule, et toute adresse qui
    /// n'est ni en HTTPS ni sur la boucle locale.
    pub fn charger(source: &str) -> Result<Self, Erreur> {
        let catalogue: Self =
            toml::from_str(source).map_err(|e| Erreur::Catalogue(e.to_string()))?;
        if catalogue.schema_version != 1 {
            return Err(Erreur::Catalogue("version de schéma inconnue".into()));
        }
        let oauth = &catalogue.oauth;
        let mut adresses = vec![&oauth.autorisation, &oauth.jeton, &oauth.revocation];
        for definition in &catalogue.connecteurs {
            // shortcut: convention de nommage de Google ; un CRM (`*.read`,
            // `*:read`) demandera sa propre règle quand il sera désigné.
            if let Some(scope) = definition
                .scopes
                .iter()
                .find(|s| !s.ends_with(".readonly") || s.contains(char::is_whitespace))
            {
                return Err(Erreur::ScopeEcriture(scope.clone()));
            }
            if definition.actif && (definition.scopes.is_empty() || definition.api.is_none()) {
                return Err(Erreur::Catalogue(format!(
                    "connecteur actif sans scope ou sans API : {}",
                    definition.id
                )));
            }
            adresses.extend(&definition.api);
        }
        if adresses.iter().any(|url| {
            !(url.scheme() == "https"
                || url.scheme() == "http" && url.host_str() == Some("127.0.0.1"))
        }) {
            return Err(Erreur::Catalogue("adresse sans HTTPS".into()));
        }
        Ok(catalogue)
    }

    /// La définition d'un connecteur utilisable.
    ///
    /// # Errors
    /// [`Erreur::Inconnu`] ou [`Erreur::Desactive`].
    pub fn actif(&self, id: &str) -> Result<&Definition, Erreur> {
        let definition = self
            .connecteurs
            .iter()
            .find(|d| d.id == id)
            .ok_or(Erreur::Inconnu)?;
        if definition.actif {
            Ok(definition)
        } else {
            Err(Erreur::Desactive)
        }
    }
}
