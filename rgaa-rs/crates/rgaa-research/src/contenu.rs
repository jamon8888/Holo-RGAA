//! Croisement avec l'auditeur de contenu (F-AR-4/5, #751, dépendance PR #742).
//!
//! Le domaine Contenu est **Assisté** : il propose, il ne conclut jamais. Ce
//! module ne fait que traduire ses constats d'obsolescence et de doublons en
//! constats consommables par `rgaa_opportunites`, en conservant leur preuve
//! hachée (R8). Aucune horloge, aucun réseau : `annee_reference` est fourni
//! par l'appelant pour garantir la rejouabilité.
//!
//! Aucun prix n'est calculé et aucune règle n'est créée ici (ADR-0004, R9) :
//! les offres viennent du catalogue validé via `rgaa_opportunites::evaluate`.

use rgaa_audit_contenu::{ContenuAuditor, Page};
use rgaa_opportunites::{Constat, OrigineConstat};
use std::collections::BTreeSet;

/// Famille « obsolescence » du domaine Contenu.
pub const MECANISME_OBSOLESCENCE: &str = "contenu:obsolescence";
/// Famille « doublons » du domaine Contenu.
pub const MECANISME_DOUBLONS: &str = "contenu:doublons";

/// Traduit les constats déterministes de contenu en constats de recherche.
///
/// Seules les familles obsolescence et doublons sont retenues : la lisibilité
/// n'est pas une opportunité SEO (D17). Les pages sont celles observées via
/// Search Console et collectées par l'appelant — aucun texte n'est chargé ici.
///
/// # Errors
///
/// Renvoie une erreur si `controles.toml` est illisible ou déclare un contrôle
/// sans implémentation.
pub fn constats_contenu(
    pages: &[Page],
    annee_reference: i32,
) -> Result<Vec<Constat>, rgaa_audit_contenu::AuditError> {
    let mut vus: BTreeSet<(String, String, String)> = BTreeSet::new();
    let mut constats = Vec::new();

    for brut in ContenuAuditor::auditer(pages, annee_reference)? {
        let mecanisme = match brut.controle.as_str() {
            "contenu.obsolescence.annees" | "contenu.obsolescence.mentions" => {
                MECANISME_OBSOLESCENCE
            }
            "contenu.doublons" => MECANISME_DOUBLONS,
            // Lisibilité : hors périmètre des opportunités SEO.
            _ => continue,
        };

        // R8 : sans preuve hachée, aucun constat n'est émis. L'auditeur renvoie
        // des hexadécimaux bruts (sha256 du texte) ; on les préfixe comme le
        // fait `detecter` pour que `rgaa_opportunites` les accepte.
        let Some(hex) = brut.preuve.empreintes.first() else {
            continue;
        };
        if hex.is_empty() {
            continue;
        }
        let empreinte_preuve = if hex.starts_with("sha256:") {
            hex.clone()
        } else {
            format!("sha256:{hex}")
        };

        // Un doublon porte deux pages : l'actif est la paire ordonnée, stable.
        // L'obsolescence porte une page : l'actif est cette page.
        let actif = if mecanisme == MECANISME_DOUBLONS && brut.preuve.pages.len() >= 2 {
            format!("{}|{}", brut.preuve.pages[0], brut.preuve.pages[1])
        } else {
            brut.preuve
                .pages
                .first()
                .cloned()
                .unwrap_or_else(|| brut.proposition.clone())
        };

        let cle = (mecanisme.into(), actif.clone(), empreinte_preuve.clone());
        if vus.insert(cle) {
            constats.push(Constat {
                controle_rgaa: None,
                mecanisme: Some(mecanisme.into()),
                actif,
                // Le signal est déterministe ; le niveau Assisté reste porté
                // par la proposition dans la page de revue.
                origine: OrigineConstat::VerdictAutomatique,
                empreinte_preuve,
                impact_relecteur: None,
                proposition_impact_machine: None,
            });
        }
    }

    Ok(constats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obsolescence_et_doublons_deviennent_des_constats_prouves() {
        let pages = vec![
            Page {
                url: "https://exemple.fr/actus".into(),
                texte: "Nos actualités. Salon 2019 : venez nous voir. © 2018-2021 Exemple SA"
                    .into(),
            },
            Page {
                url: "https://exemple.fr/a".into(),
                texte: "Un texte suffisamment long pour etre compare. ".repeat(6),
            },
            Page {
                url: "https://exemple.fr/b".into(),
                texte: "Un texte suffisamment long pour etre compare. ".repeat(6),
            },
        ];
        let constats = constats_contenu(&pages, 2026).expect("audit");
        assert!(constats
            .iter()
            .any(|c| c.mecanisme.as_deref() == Some(MECANISME_OBSOLESCENCE)));
        assert!(constats
            .iter()
            .any(|c| c.mecanisme.as_deref() == Some(MECANISME_DOUBLONS)));
        for constat in &constats {
            assert!(constat.empreinte_preuve.starts_with("sha256:"));
            assert!(constat.empreinte_preuve.len() > "sha256:".len());
            assert_eq!(constat.origine, OrigineConstat::VerdictAutomatique);
        }
    }

    #[test]
    fn lisibilite_est_ignoree_et_la_sortie_est_rejouable() {
        let pages = vec![Page {
            url: "https://exemple.fr/lisible".into(),
            texte: "Une phrase courte. Une autre phrase courte. ".repeat(20),
        }];
        let premier = constats_contenu(&pages, 2026).expect("audit");
        let second = constats_contenu(&pages, 2026).expect("audit");
        assert_eq!(premier, second);
        assert!(premier
            .iter()
            .all(|c| c.mecanisme.as_deref() != Some("contenu:lisibilite")));
    }

    #[test]
    fn sans_page_aucun_constat() {
        assert!(constats_contenu(&[], 2026).expect("audit").is_empty());
    }
}
