//! Configuration des concurrents pour le benchmark passif (#737).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Configuration d'un concurrent pour le benchmark.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CompetitorConfig {
    /// URL de base du concurrent (ex: https://concurrent.fr).
    pub url: String,
    /// Nom d'affichage optionnel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nom: Option<String>,
    /// Source de la déclaration (agence, client, veille).
    #[serde(default)]
    pub source: CompetitorSource,
    /// Métriques spécifiques à collecter pour ce concurrent (vide = toutes).
    #[serde(default)]
    pub metriques_specifiques: Vec<crate::MetriqueBenchmark>,
    /// Activer la collecte GSC pour ce concurrent (nécessite auth).
    #[serde(default)]
    pub inclure_gsc: bool,
}

/// Source de la déclaration du concurrent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum CompetitorSource {
    /// Déclaré par l'agence (contrat client).
    #[default]
    Agence,
    /// Déclaré par le client (brief).
    Client,
    /// Veille concurrentielle (détection automatique).
    Veille,
    /// Import depuis un fichier/CSV.
    Import,
}

/// Registre des concurrents pour un compte/client.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CompetitorRegistry {
    /// Concurrents par compte client (account_id -> liste).
    #[serde(default)]
    pub par_compte: BTreeMap<String, Vec<CompetitorConfig>>,
    /// Plafond global de concurrents par compte (D3: max 3).
    #[serde(
        default = "default_plafond",
        skip_serializing_if = "is_default_plafond"
    )]
    pub plafond_par_compte: usize,
}

fn is_default_plafond(plafond: &usize) -> bool {
    *plafond == 3
}

impl Default for CompetitorRegistry {
    fn default() -> Self {
        Self {
            par_compte: BTreeMap::new(),
            plafond_par_compte: 3,
        }
    }
}

fn default_plafond() -> usize {
    3
}

impl CompetitorRegistry {
    /// Ajoute un concurrent pour un compte.
    pub fn ajouter(&mut self, compte_id: &str, config: CompetitorConfig) -> Result<(), String> {
        let liste = self.par_compte.entry(compte_id.to_string()).or_default();
        if liste.len() >= self.plafond_par_compte {
            return Err(format!(
                "plafond de {} concurrents atteint pour ce compte",
                self.plafond_par_compte
            ));
        }
        // Vérifier doublon par URL
        if liste.iter().any(|c| c.url == config.url) {
            return Err("concurrent déjà enregistré pour cette URL".into());
        }
        liste.push(config);
        Ok(())
    }

    /// Supprime un concurrent d'un compte.
    pub fn supprimer(&mut self, compte_id: &str, url: &str) -> bool {
        if let Some(liste) = self.par_compte.get_mut(compte_id) {
            let len_before = liste.len();
            liste.retain(|c| c.url != url);
            return liste.len() < len_before;
        }
        false
    }

    /// Liste les concurrents d'un compte.
    pub fn lister(&self, compte_id: &str) -> Vec<&CompetitorConfig> {
        self.par_compte
            .get(compte_id)
            .map(|v| v.iter().collect())
            .unwrap_or_default()
    }

    /// Valide la configuration (URLs accessibles, pas de doublons, etc.).
    pub fn valider(&self) -> Result<(), Vec<String>> {
        let mut erreurs = Vec::new();
        for (compte, liste) in &self.par_compte {
            if liste.len() > self.plafond_par_compte {
                erreurs.push(format!(
                    "compte {}: {} concurrents > plafond {}",
                    compte,
                    liste.len(),
                    self.plafond_par_compte
                ));
            }
            let mut urls = std::collections::HashSet::new();
            for c in liste {
                if !urls.insert(&c.url) {
                    erreurs.push(format!("compte {}: URL dupliquée {}", compte, c.url));
                }
                if let Err(e) = valider_url(&c.url) {
                    erreurs.push(format!("compte {}: URL invalide {}: {}", compte, c.url, e));
                }
            }
        }
        if erreurs.is_empty() {
            Ok(())
        } else {
            Err(erreurs)
        }
    }
}

fn valider_url(url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(url).map_err(|e| e.to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("schéma doit être http ou https".into());
    }
    if parsed.host_str().is_none() {
        return Err("hôte manquant".into());
    }
    Ok(())
}

/// Charge un registre depuis un fichier JSON/TOML.
pub fn charger_registre(path: &str) -> Result<CompetitorRegistry, String> {
    let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    if path.ends_with(".toml") {
        toml::from_str(&content).map_err(|e| e.to_string())
    } else if path.ends_with(".json") {
        serde_json::from_str(&content).map_err(|e| e.to_string())
    } else {
        Err("format non supporté (attendu .json ou .toml)".into())
    }
}

/// Sauvegarde un registre vers un fichier.
pub fn sauvegarder_registre(registre: &CompetitorRegistry, path: &str) -> Result<(), String> {
    let content = if path.ends_with(".toml") {
        toml::to_string_pretty(registre).map_err(|e| e.to_string())?
    } else if path.ends_with(".json") {
        serde_json::to_string_pretty(registre).map_err(|e| e.to_string())?
    } else {
        return Err("format non supporté (attendu .json ou .toml)".into());
    };
    std::fs::write(path, content).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registre_respecte_plafond_3() {
        let mut reg = CompetitorRegistry::default();
        let compte = "compte-1";
        for i in 1..=3 {
            assert!(reg
                .ajouter(
                    compte,
                    CompetitorConfig {
                        url: format!("https://concurrent{i}.fr"),
                        nom: None,
                        source: CompetitorSource::Agence,
                        metriques_specifiques: vec![],
                        inclure_gsc: false,
                    }
                )
                .is_ok());
        }
        assert!(reg
            .ajouter(
                compte,
                CompetitorConfig {
                    url: "https://concurrent4.fr".into(),
                    nom: None,
                    source: CompetitorSource::Agence,
                    metriques_specifiques: vec![],
                    inclure_gsc: false,
                }
            )
            .is_err());
    }

    #[test]
    fn registre_detecte_doublons() {
        let mut reg = CompetitorRegistry::default();
        let config = CompetitorConfig {
            url: "https://concurrent.fr".into(),
            nom: None,
            source: CompetitorSource::Agence,
            metriques_specifiques: vec![],
            inclure_gsc: false,
        };
        assert!(reg.ajouter("compte-1", config.clone()).is_ok());
        assert!(reg.ajouter("compte-1", config).is_err());
    }

    #[test]
    fn validation_url() {
        assert!(valider_url("https://example.com").is_ok());
        assert!(valider_url("http://example.com").is_ok());
        assert!(valider_url("ftp://example.com").is_err());
        assert!(valider_url("example.com").is_err());
    }

    #[test]
    fn serialisation_registre() {
        let mut reg = CompetitorRegistry::default();
        reg.ajouter(
            "compte-1",
            CompetitorConfig {
                url: "https://concurrent.fr".into(),
                nom: Some("Concurrent Test".into()),
                source: CompetitorSource::Client,
                metriques_specifiques: vec![],
                inclure_gsc: true,
            },
        )
        .unwrap();

        let json = serde_json::to_string(&reg).unwrap();
        let reg2: CompetitorRegistry = serde_json::from_str(&json).unwrap();
        assert_eq!(reg.par_compte.len(), reg2.par_compte.len());
    }
}
