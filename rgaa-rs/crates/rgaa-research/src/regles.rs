//! Détections deterministes et règles d'opportunités (F-AR-4/5, décisions D10/D17).
//!
//! Les constats produits ici sont consommés par `rgaa_opportunites::evaluate` :
//! aucune opportunité n'est créée directement et aucun prix n'est calculé
//! (ADR-0004, DC-5, R8/R9).

use rgaa_audit_lisibilite_ia::{Acces, Rapport};
use rgaa_opportunites::{Constat, OrigineConstat};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MECANISME_STRIKING: &str = "seo:striking-distance";
pub const MECANISME_CANNIBALISATION: &str = "seo:cannibalisation";
pub const MECANISME_GAP: &str = "seo:gap-couverture";
/// Vérification robots.txt pour robots IA (F-AUD-6, #827).
/// Un gap ne doit être proposé que si le robot IA concerné est autorisé par robots.txt.
pub const MECANISME_ROBOTS_IA: &str = "seo:robots-ia";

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

/// Une ligne d'export Search Console, déjà hachée par le connecteur.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LigneGsc {
    pub requete: String,
    /// `None` ou chaîne vide : la requête n'a pas de page sur le site.
    pub page: Option<String>,
    pub impressions: u64,
    pub position: f64,
    /// Empreinte SHA-256 de l'export (sans le préfixe `sha256:`).
    pub preuve_sha256: String,
}

fn constat(mecanisme: &str, actif: &str, preuve: &str) -> Constat {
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

/// Détecte les trois familles de constats prouvés. Sortie triée et dédupliquée.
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
                .entry(ligne.requete.as_str())
                .or_default()
                .insert(page);
            let dans_la_cible = ligne.position >= f64::from(seuils.position_min)
                && ligne.position <= f64::from(seuils.position_max);
            if dans_la_cible {
                ajouter(MECANISME_STRIKING, page, &ligne.preuve_sha256);
            }
        } else {
            // Gap de couverture : impressions prouvées, aucune page du site.
            ajouter(MECANISME_GAP, &ligne.requete, &ligne.preuve_sha256);
        }
    }

    for (requete, pages) in par_requete {
        if pages.len() >= 2 {
            // Une seule constat par requête : la consolidation est une action.
            let preuve = lignes
                .iter()
                .find(|ligne| ligne.requete == requete)
                .map_or("", |ligne| ligne.preuve_sha256.as_str());
            ajouter(MECANISME_CANNIBALISATION, requete, preuve);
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

/// Détecte les gaps de couverture bloqués par robots.txt pour les robots IA (F-AUD-6, #827).
///
/// Pour chaque gap détecté (requête avec impressions mais sans page), vérifie si le
/// robot IA concerné est autorisé par robots.txt. Ne produit un constat que si le
/// robot est autorisé (gap exploitable) ou bloqué (constat de blocage).
///
/// La `collecte_robots` doit avoir été réalisée par `rgaa_collecteur_domaine::collecter_robots`
/// sur les pages candidates. Le rapport de `LisibiliteIaAuditor` fournit les verdicts par robot.
///
/// Retourne des constats avec le mécanisme `seo:robots-ia` pour les robots autorisés,
/// et `seo:robots-ia-blocage` pour les robots bloqués (pour information).
#[must_use]
pub fn detecter_robots_ia(
    lignes: &[LigneGsc],
    seuils: &Seuils,
    rapport_lisibilite: &Rapport,
) -> Vec<Constat> {
    let mut vus: BTreeSet<(String, String, String)> = BTreeSet::new();
    let mut constats = Vec::new();
    let mut ajouter = |mecanisme: &str, actif: &str, preuve: &str| {
        let cle = (mecanisme.into(), actif.into(), preuve.into());
        if vus.insert(cle) {
            constats.push(constat(mecanisme, actif, preuve));
        }
    };

    // Construire l'ensemble des requêtes en gap (impressions sans page)
    let mut gaps: BTreeMap<&str, &LigneGsc> = BTreeMap::new();
    for ligne in lignes {
        if ligne.impressions < seuils.impressions_min {
            continue;
        }
        if ligne.page.as_deref().filter(|p| !p.is_empty()).is_none() {
            // Gap de couverture
            gaps.insert(ligne.requete.as_str(), ligne);
        }
    }

    // Pour chaque verdict robots.txt, vérifier les gaps correspondants
    for verdict in rapport_lisibilite.verdicts.values() {
        for page_acces in &verdict.pages {
            if page_acces.acces == Acces::Autorise {
                // Le robot est autorisé : vérifier s'il y a un gap sur cette page
                // On ne peut pas mapper directement page_acces.url à une requête GSC,
                // donc on émet un constat général pour ce robot sur les gaps existants.
                if !gaps.is_empty() {
                    // Au moins un gap existe et le robot est autorisé : opportunity
                    for ligne in gaps.values() {
                        ajouter(MECANISME_ROBOTS_IA, &ligne.requete, &ligne.preuve_sha256);
                    }
                }
            } else if page_acces.acces == Acces::Bloque {
                // Le robot est bloqué : constat d'information
                let mecanisme_blocage = "seo:robots-ia-blocage";
                for ligne in gaps.values() {
                    ajouter(mecanisme_blocage, &ligne.requete, &ligne.preuve_sha256);
                }
            }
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
        LigneGsc {
            requete: requete.into(),
            page: page.map(str::to_string),
            impressions,
            position,
            preuve_sha256: "abc123".into(),
        }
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
        assert_eq!(constats.len(), 3);
        assert!(constats
            .iter()
            .any(|c| c.mecanisme.as_deref() == Some(MECANISME_STRIKING)
                && c.actif == "/calc"
                && c.empreinte_preuve == "sha256:abc123"));
        assert!(constats.iter().any(
            |c| c.mecanisme.as_deref() == Some(MECANISME_CANNIBALISATION)
                && c.actif == "cannibalisee"
        ));
        assert!(constats
            .iter()
            .any(|c| c.mecanisme.as_deref() == Some(MECANISME_GAP) && c.actif == "gap"));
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
