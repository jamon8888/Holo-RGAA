//! Jetons d'accès des connecteurs et des dépôts (PRD F-CPT-6).
//!
//! Hors base : un fichier `600` par compte client et par connecteur, sous
//! `~/.rgaa/jetons/` (règle des secrets de F-ASN-6). Le trousseau système n'est
//! pas retenu : sous Linux il s'agit de keyutils, vidé à chaque redémarrage,
//! alors que la veille doit relire ses jetons sans utilisateur.

use crate::restrict_to_owner;
use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const MASQUE: &str = "[jeton masqué]";

/// La valeur d'un jeton. `Debug`, `Display` et `Serialize` la masquent ; seul
/// [`JetonAcces::exposer`] la rend. Volontairement sans `Deserialize`.
pub struct JetonAcces(String);

impl JetonAcces {
    /// # Errors
    /// Refuse une valeur vide.
    pub fn new(valeur: impl Into<String>) -> Result<Self, ErreurJeton> {
        let valeur = valeur.into();
        if valeur.trim().is_empty() {
            return Err(ErreurJeton::Vide);
        }
        Ok(Self(valeur))
    }

    /// La valeur en clair, à passer à l'API appelée et nulle part ailleurs.
    #[must_use]
    pub fn exposer(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for JetonAcces {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(MASQUE)
    }
}

impl fmt::Display for JetonAcces {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(MASQUE)
    }
}

impl serde::Serialize for JetonAcces {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(MASQUE)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ErreurJeton {
    #[error("jeton vide")]
    Vide,
    // La valeur refusée n'est pas reprise : un appelant peut avoir inversé les arguments.
    #[error("nom de connecteur invalide (attendu : a-z minuscules, 0-9, - et _, 64 au plus)")]
    Connecteur,
    #[error("aucun jeton pour ce compte client et ce connecteur")]
    Absent,
    #[error("fichier de jeton refusé : lien, ou lisible par d'autres utilisateurs")]
    Expose,
    #[error("répertoire personnel introuvable ; définir HOME")]
    SansRepertoire,
    #[error("stockage du jeton : {0}")]
    Stockage(#[from] crate::StorageError),
    #[error("stockage du jeton : {0}")]
    Io(#[from] io::Error),
}

/// Le magasin des jetons. L'appelant vérifie au préalable que le compte client
/// appartient à son organisation.
pub struct MagasinJetons {
    racine: PathBuf,
}

impl MagasinJetons {
    #[must_use]
    pub fn new(racine: impl Into<PathBuf>) -> Self {
        Self {
            racine: racine.into(),
        }
    }

    /// `~/.rgaa/jetons`.
    ///
    /// # Errors
    /// Échoue sans répertoire personnel, plutôt que d'écrire ailleurs.
    pub fn par_defaut() -> Result<Self, ErreurJeton> {
        let home = dirs::home_dir().ok_or(ErreurJeton::SansRepertoire)?;
        Ok(Self::new(home.join(".rgaa").join("jetons")))
    }

    /// Enregistre ou remplace (rotation) le jeton.
    ///
    /// # Errors
    /// Nom de connecteur invalide ou écriture impossible.
    pub fn enregistrer(
        &self,
        compte: Uuid,
        connecteur: &str,
        jeton: &JetonAcces,
    ) -> Result<(), ErreurJeton> {
        let chemin = self.chemin(compte, connecteur)?;
        let dossier = self.dossier(compte);
        std::fs::create_dir_all(&dossier)?;
        restrict_to_owner(&self.racine, 0o700)?;
        restrict_to_owner(&dossier, 0o700)?;

        // Créé en 600 puis renommé : jamais lisible par d'autres, jamais tronqué.
        // Le point initial tient le temporaire hors de `lister`.
        let temporaire = dossier.join(format!(".{}", Uuid::new_v4()));
        let ecriture = ecrire_prive(&temporaire, jeton.exposer())
            .and_then(|()| std::fs::rename(&temporaire, &chemin));
        if let Err(erreur) = ecriture {
            let _ = std::fs::remove_file(&temporaire);
            return Err(erreur.into());
        }
        tracing::info!(%compte, connecteur, "jeton d'accès enregistré");
        Ok(())
    }

    /// Lit le jeton pour l'utiliser.
    ///
    /// # Errors
    /// [`ErreurJeton::Absent`] s'il n'existe pas ou a été révoqué,
    /// [`ErreurJeton::Expose`] si le fichier n'est plus privé.
    pub fn lire(&self, compte: Uuid, connecteur: &str) -> Result<JetonAcces, ErreurJeton> {
        let chemin = self.chemin(compte, connecteur)?;
        let metadata = std::fs::symlink_metadata(&chemin).map_err(absent)?;
        if !metadata.is_file() {
            return Err(ErreurJeton::Expose);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o077 != 0 {
                return Err(ErreurJeton::Expose);
            }
        }
        JetonAcces::new(std::fs::read_to_string(&chemin).map_err(absent)?)
    }

    /// Efface le fichier du jeton. La révocation chez le fournisseur reste à la
    /// charge du connecteur.
    ///
    /// # Errors
    /// [`ErreurJeton::Absent`] s'il n'y avait rien à révoquer.
    pub fn revoquer(&self, compte: Uuid, connecteur: &str) -> Result<(), ErreurJeton> {
        std::fs::remove_file(self.chemin(compte, connecteur)?).map_err(absent)?;
        tracing::info!(%compte, connecteur, "jeton d'accès révoqué");
        Ok(())
    }

    /// Les connecteurs du compte client qui ont un jeton, triés, sans valeur.
    ///
    /// # Errors
    /// Répertoire illisible.
    pub fn lister(&self, compte: Uuid) -> Result<Vec<String>, ErreurJeton> {
        let entrees = match std::fs::read_dir(self.dossier(compte)) {
            Ok(entrees) => entrees,
            Err(erreur) if erreur.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(erreur) => return Err(erreur.into()),
        };
        let mut connecteurs = Vec::new();
        for entree in entrees {
            if let Ok(nom) = entree?.file_name().into_string() {
                if connecteur_valide(&nom) {
                    connecteurs.push(nom);
                }
            }
        }
        connecteurs.sort();
        Ok(connecteurs)
    }

    fn dossier(&self, compte: Uuid) -> PathBuf {
        self.racine.join(compte.to_string())
    }

    fn chemin(&self, compte: Uuid, connecteur: &str) -> Result<PathBuf, ErreurJeton> {
        if !connecteur_valide(connecteur) {
            return Err(ErreurJeton::Connecteur);
        }
        Ok(self.dossier(compte).join(connecteur))
    }
}

/// Le nom devient un nom de fichier : aucun séparateur ni point.
fn connecteur_valide(nom: &str) -> bool {
    (1..=64).contains(&nom.len())
        && nom
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
}

fn absent(erreur: io::Error) -> ErreurJeton {
    if erreur.kind() == io::ErrorKind::NotFound {
        ErreurJeton::Absent
    } else {
        erreur.into()
    }
}

fn ecrire_prive(chemin: &Path, valeur: &str) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut fichier = options.open(chemin)?;
    fichier.write_all(valeur.as_bytes())?;
    fichier.sync_all()
}
