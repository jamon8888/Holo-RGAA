//! Détections deterministes et règles d'opportunités (F-AR-4/5, décisions D10/D17).
//!
//! Les constats produits ici sont consommés par `rgaa_opportunites::evaluate` :
//! aucune opportunité n'est créée directement et aucun prix n'est calculé
//! (ADR-0004, DC-5, R8/R9).

use rgaa_opportunites::{Constat, OrigineConstat};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub const MECANISME_STRIKING: &str = "seo:striking-distance";
pub const MECANISME_CANNIBALISATION: &str = "seo:cannibalisation";
pub const MECANISME_GAP: &str = "seo:gap-couverture";

/// Seuils par défaut : position 5-20 et au moins 100 impressions (D10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seuils {
    pub position_min: u8,
    pub position_max: u8,
    pub impressions_min: u64,
}

impl Default for Seuils {
    fn default() -> Self {
        Self {
            position_min: 5,
            position_max: 20,
            impressions_min: 100,
        }
    }
}

/// Ligne normalisée : la requête est pseudonymisée avant de quitter l'importeur.
#[derive(Clone, PartialEq, Serialize)]
pub struct LigneGsc {
    #[serde(skip_serializing)]
    pub(crate) requete: String,
    pub(crate) requete_sha256: String,
    /// `None` ou chaîne vide : la requête n'a pas de page sur le site.
    pub page: Option<String>,
    pub impressions: u64,
    pub position: f64,
    /// Empreinte SHA-256 de l'export (sans le préfixe `sha256:`).
    pub preuve_sha256: String,
}

impl fmt::Debug for LigneGsc {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LigneGsc")
            .field("requete_sha256", &self.requete_sha256)
            .field("page", &self.page)
            .field("impressions", &self.impressions)
            .field("position", &self.position)
            .field("preuve_sha256", &self.preuve_sha256)
            .finish()
    }
}

impl LigneGsc {
    pub fn requete_sha256(&self) -> &str {
        &self.requete_sha256
    }
}

impl LigneGsc {
    pub(crate) fn new(
        requete: &str,
        page: Option<String>,
        impressions: u64,
        position: f64,
        preuve_sha256: &str,
    ) -> Self {
        Self {
            requete: requete.to_owned(),
            requete_sha256: empreinte_requete(requete),
            page,
            impressions,
            position,
            preuve_sha256: preuve_sha256.to_owned(),
        }
    }
}

pub(crate) fn empreinte_requete(requete: &str) -> String {
    format!("{:x}", Sha256::digest(requete.as_bytes()))
}

pub(crate) fn constat(mecanisme: &str, actif: &str, preuve: &str) -> Constat {
    Constat {
        controle_rgaa: None,
        mecanisme: Some(mecanisme.into()),
        actif: actif.into(),
        origine: OrigineConstat::VerdictAutomatique,
        empreinte_preuve: format!("sha256:{preuve}"),
        impact_relecteur: None,
        proposition_impact_machine: None,
    }
}

/// Détecte les constats GSC indépendants d'une vérification de page candidate.
#[must_use]
pub fn detecter(lignes: &[LigneGsc], seuils: &Seuils) -> Vec<Constat> {
    let mut vus: BTreeSet<(String, String, String)> = BTreeSet::new();
    let mut constats = Vec::new();
    let mut ajouter = |mecanisme: &str, actif: &str, preuve: &str| {
        let cle = (mecanisme.into(), actif.into(), preuve.into());
        if vus.insert(cle) {
            constats.push(constat(mecanisme, actif, preuve));
        }
    };

    let mut par_requete: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for ligne in lignes {
        if ligne.impressions < seuils.impressions_min {
            continue;
        }
        if let Some(page) = ligne.page.as_deref().filter(|p| !p.is_empty()) {
            par_requete
                .entry(ligne.requete_sha256.as_str())
                .or_default()
                .insert(page);
            let dans_la_cible = ligne.position >= f64::from(seuils.position_min)
                && ligne.position <= f64::from(seuils.position_max);
            if dans_la_cible {
                ajouter(MECANISME_STRIKING, page, &ligne.preuve_sha256);
            }
        }
    }

    for (requete, pages) in par_requete {
        if pages.len() >= 2 {
            // Une seule constat par requête : la consolidation est une action.
            let preuve = lignes
                .iter()
                .find(|ligne| ligne.requete_sha256 == requete)
                .map_or("", |ligne| ligne.preuve_sha256.as_str());
            ajouter(
                MECANISME_CANNIBALISATION,
                &format!("sha256:{requete}"),
                preuve,
            );
        }
    }

    constats.sort_by(|a, b| {
        a.mecanisme
            .cmp(&b.mecanisme)
            .then_with(|| a.actif.cmp(&b.actif))
            .then_with(|| a.empreinte_preuve.cmp(&b.empreinte_preuve))
    });
    constats
}

/// Trois familles de règles prêtes à être chargées par
/// `rgaa_opportunites::depuis_toml`. L'agence fournit les identifiants
/// d'offres et de leviers de son catalogue validé : aucun prix n'est inventé.
#[must_use]
pub fn regles_par_defaut(
    striking: (&str, &str),
    cannibalisation: (&str, &str),
    gap: (&str, &str),
) -> String {
    // Minor 4: escape catalogue identifiers for TOML (backslash, quote, newline)
    fn esc(s: &str) -> String {
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
            .replace('\t', "\\t")
    }
    let offre_s = esc(striking.0);
    let levier_s = esc(striking.1);
    let offre_c = esc(cannibalisation.0);
    let levier_c = esc(cannibalisation.1);
    let offre_g = esc(gap.0);
    let levier_g = esc(gap.1);
    format!(
        "schema_version = 1\n\
         \n[[regles]]\n\
         id = \"seo-striking-distance\"\n\
         controles_rgaa = []\n\
         mecanismes = [\"{MECANISME_STRIKING}\"]\n\
         offre_id = \"{offre_s}\"\n\
         levier_id = \"{levier_s}\"\n\
         origine = \"verdict_automatique\"\n\
         pourquoi_maintenant = \"Page deja en position cible avec des impressions prouvees\"\n\
         \n[[regles]]\n\
         id = \"seo-cannibalisation\"\n\
         controles_rgaa = []\n\
         mecanismes = [\"{MECANISME_CANNIBALISATION}\"]\n\
         offre_id = \"{offre_c}\"\n\
         levier_id = \"{levier_c}\"\n\
         origine = \"verdict_automatique\"\n\
         pourquoi_maintenant = \"Plusieurs pages du site captent la meme requete\"\n\
         \n[[regles]]\n\
         id = \"seo-gap-couverture\"\n\
         controles_rgaa = []\n\
         mecanismes = [\"{MECANISME_GAP}\"]\n\
         offre_id = \"{offre_g}\"\n\
         levier_id = \"{levier_g}\"\n\
         origine = \"verdict_automatique\"\n\
         pourquoi_maintenant = \"Impressions prouvees sans page correspondante\"\n",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ligne(requete: &str, page: Option<&str>, impressions: u64, position: f64) -> LigneGsc {
        LigneGsc::new(
            requete,
            page.map(str::to_string),
            impressions,
            position,
            "abc123",
        )
    }

    #[test]
    fn trois_familles_avec_seuils_et_preuve() {
        let lignes = vec![
            ligne("calculateur", Some("/calc"), 1000, 8.0),
            ligne("cannibalisee", Some("/a"), 500, 3.0),
            ligne("cannibalisee", Some("/b"), 400, 3.0),
            ligne("gap", None, 300, 30.0),
            ligne("bruit", Some("/x"), 10, 8.0),
        ];
        constats_detects(&lignes);
    }

    fn constats_detects(lignes: &[LigneGsc]) {
        let constats = detecter(lignes, &Seuils::default());
        assert_eq!(constats.len(), 2);
        assert!(constats
            .iter()
            .any(|c| c.mecanisme.as_deref() == Some(MECANISME_STRIKING)
                && c.actif == "/calc"
                && c.empreinte_preuve == "sha256:abc123"));
        assert!(constats.iter().any(
            |c| c.mecanisme.as_deref() == Some(MECANISME_CANNIBALISATION)
                && c.actif
                    == format!(
                        "sha256:{}",
                        ligne("cannibalisee", None, 0, 0.0).requete_sha256
                    )
        ));
        assert!(!constats
            .iter()
            .any(|c| c.mecanisme.as_deref() == Some(MECANISME_GAP)));
        assert!(!constats.iter().any(|c| c.actif == "/x"));
        assert_eq!(constats, detecter(lignes, &Seuils::default()));
    }

    #[test]
    fn regles_par_defaut_sont_chargeables_sans_prix() {
        let toml = regles_par_defaut(
            ("offre-maj", "levier-seo"),
            ("offre-consolide", "levier-seo"),
            ("offre-nouveau", "levier-seo"),
        );
        let regles = rgaa_opportunites::depuis_toml(&toml).unwrap();
        assert_eq!(regles.regles.len(), 3);
        assert!(regles
            .regles
            .iter()
            .all(|r| r.controles_rgaa.is_empty() && !r.mecanismes.is_empty()));
        assert!(!toml.contains("prix"));
    }

    #[test]
    fn regles_par_defaut_echappent_les_identifiants_du_catalogue() {
        let toml = regles_par_defaut(
            ("offre\"x\"\\y", "levier\nz"),
            ("offre-c", "levier-c"),
            ("offre-g", "levier-g"),
        );
        let regles = rgaa_opportunites::depuis_toml(&toml).unwrap();
        assert_eq!(regles.regles.len(), 3);
        assert_eq!(regles.regles[0].offre_id, "offre\"x\"\\y");
        assert_eq!(regles.regles[0].levier_id, "levier\nz");
    }
}
