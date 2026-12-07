use std::{collections::BTreeMap, fs, path::Path};

use rgaa_core::EvidenceRef;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{manifestes, ErreurCollecte};

/// Au-delà, le fichier est déclaré en lacune plutôt que chargé en mémoire.
const MAX_OCTETS: u64 = 20 * 1024 * 1024;

/// Dépendances installées ou produits de build : leurs manifestes ne sont pas ceux du dépôt.
const DOSSIERS_IGNORES: [&str; 7] = [
    ".git",
    ".venv",
    "__pycache__",
    "node_modules",
    "target",
    "vendor",
    "venv",
];

/// Fichiers de dépendances que le collecteur voit mais ne sait pas lire.
const NON_PRIS_EN_CHARGE: [&str; 12] = [
    "Gemfile",
    "Gemfile.lock",
    "Pipfile",
    "Pipfile.lock",
    "build.gradle",
    "build.gradle.kts",
    "go.mod",
    "pnpm-lock.yaml",
    "poetry.lock",
    "setup.py",
    "uv.lock",
    "yarn.lock",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Ecosysteme {
    Cargo,
    Composer,
    Maven,
    Npm,
    Pip,
}

/// Seules les dépendances d'un registre public sont envoyées à une base tierce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origine {
    Registre,
    Autre,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceVersion {
    /// Version lue dans un lockfile.
    Verrou,
    /// Version exacte écrite dans le manifeste, sans lockfile.
    Epinglage,
}

// L'ordre des champs est l'ordre de tri : il fixe la sérialisation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Dependance {
    pub ecosysteme: Ecosysteme,
    pub nom: String,
    pub version: Option<String>,
    pub manifeste: String,
    /// Section déclarante ; vide pour une dépendance transitive.
    pub portee: String,
    pub directe: bool,
    pub contrainte: Option<String>,
    pub source_version: Option<SourceVersion>,
    pub origine: Origine,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fichier {
    pub chemin: String,
    pub sha256: String,
}

/// Ce que l'inventaire n'a pas pu couvrir : une lacune interdit de conclure « conforme ».
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Lacune {
    pub chemin: String,
    pub motif: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Inventaire {
    pub schema_version: u32,
    pub fichiers: Vec<Fichier>,
    pub dependances: Vec<Dependance>,
    pub lacunes: Vec<Lacune>,
}

pub(crate) fn empreinte(octets: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(octets))
}

impl Inventaire {
    /// Preuve vérifiable : SHA-256 de la sérialisation JSON compacte de l'inventaire.
    #[must_use = "la preuve doit être versée au bundle"]
    pub fn preuve(&self) -> Result<EvidenceRef, ErreurCollecte> {
        Ok(EvidenceRef::new(
            "inventaire_depot",
            empreinte(&serde_json::to_vec(self)?),
        ))
    }
}

pub struct CollecteurDepot;

impl CollecteurDepot {
    /// Inventorie le dépôt local `racine`. Les liens symboliques ne sont jamais suivis.
    #[must_use = "l'inventaire doit être traité"]
    pub fn inventorier(racine: &Path) -> Result<Inventaire, ErreurCollecte> {
        let mut textes = BTreeMap::new();
        let mut lacunes = Vec::new();
        // Une racine illisible est une erreur ; un sous-dossier illisible est une lacune.
        let mut dossiers = vec![(String::new(), fs::read_dir(racine)?)];

        while let Some((prefixe, entrees)) = dossiers.pop() {
            for entree in entrees {
                let entree = entree?;
                let nom = entree.file_name().to_string_lossy().into_owned();
                let chemin = format!("{prefixe}{nom}");
                let genre = entree.file_type()?;
                let reconnu = manifestes::est_reconnu(&nom);
                if genre.is_symlink() && !reconnu && !NON_PRIS_EN_CHARGE.contains(&nom.as_str()) {
                    if entree.path().is_dir() && !DOSSIERS_IGNORES.contains(&nom.as_str()) {
                        lacunes.push(lacune(&chemin, "lien symbolique vers un dossier non suivi"));
                    }
                } else if genre.is_dir() {
                    if !DOSSIERS_IGNORES.contains(&nom.as_str()) {
                        match fs::read_dir(entree.path()) {
                            Ok(sous) => dossiers.push((format!("{chemin}/"), sous)),
                            Err(e) => lacunes.push(lacune(&chemin, e.to_string())),
                        }
                    }
                } else if NON_PRIS_EN_CHARGE.contains(&nom.as_str()) {
                    lacunes.push(lacune(&chemin, "format non pris en charge"));
                } else if reconnu && genre.is_symlink() {
                    lacunes.push(lacune(&chemin, "lien symbolique non suivi"));
                } else if reconnu && genre.is_file() {
                    if entree.metadata()?.len() > MAX_OCTETS {
                        lacunes.push(lacune(&chemin, "fichier trop volumineux"));
                        continue;
                    }
                    match fs::read_to_string(entree.path()) {
                        Ok(texte) => {
                            textes.insert(chemin, texte);
                        }
                        Err(e) => lacunes.push(lacune(&chemin, e.to_string())),
                    }
                }
            }
        }

        let mut dependances = manifestes::analyser(&textes, &mut lacunes);
        dependances.sort();
        dependances.dedup();
        lacunes.sort();
        lacunes.dedup();
        Ok(Inventaire {
            schema_version: 1,
            fichiers: textes
                .iter()
                .map(|(chemin, texte)| Fichier {
                    chemin: chemin.clone(),
                    sha256: empreinte(texte.as_bytes()),
                })
                .collect(),
            dependances,
            lacunes,
        })
    }
}

pub(crate) fn lacune(chemin: &str, motif: impl Into<String>) -> Lacune {
    Lacune {
        chemin: chemin.to_string(),
        motif: motif.into(),
    }
}

impl Dependance {
    /// Clé `<écosystème>:<nom>` de la table des fins de vie.
    pub(crate) fn cle_produit(&self) -> String {
        let ecosysteme = match self.ecosysteme {
            Ecosysteme::Cargo => "cargo",
            Ecosysteme::Composer => "composer",
            Ecosysteme::Maven => "maven",
            Ecosysteme::Npm => "npm",
            Ecosysteme::Pip => "pip",
        };
        format!("{ecosysteme}:{}", self.nom)
    }
}
