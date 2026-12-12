//! Plan de recherche, états et estimation (F-AR-1, décisions D7/D11).

use rgaa_core::ApprovalState;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// États d'un plan de recherche. L'approbation n'est **pas** une transition
/// accessible au moteur : elle est posée par un relecteur hors du client agent
/// (R10, F-CTL-3/#573).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EtatPlan {
    Draft,
    Estimated,
    PendingApproval,
    Approved,
    Running,
    Completed,
    PartiallyCompleted,
    Refused,
    Cancelled,
}

impl EtatPlan {
    /// Convertit l'état interne en ApprovalState partagé (R7/#573).
    #[must_use]
    pub fn to_approval_state(&self) -> ApprovalState {
        match self {
            Self::PendingApproval => ApprovalState::PendingApproval,
            Self::Approved => ApprovalState::Approved {
                approver: String::new(),
                approved_at: String::new(),
                token: None,
            },
            Self::Refused => ApprovalState::Refused {
                reviewer: String::new(),
                refused_at: String::new(),
                reason: String::new(),
            },
            Self::Cancelled => ApprovalState::Cancelled {
                cancelled_by: String::new(),
                cancelled_at: String::new(),
                reason: String::new(),
            },
            _ => ApprovalState::NotRequired,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ErreurTransition {
    #[error("transition interdite : {0:?} -> {1:?}")]
    Interdite(EtatPlan, EtatPlan),
}

impl EtatPlan {
    /// Avance d'un état. Refuse toute transition d'approbation : un agent ne
    /// peut jamais faire passer `PendingApproval` à `Approved` (D7).
    ///
    /// # Errors
    /// [`ErreurTransition::Interdite`] si la transition n'est pas autorisée.
    pub fn avancer(self, suivant: Self) -> Result<(), ErreurTransition> {
        let autorise = matches!(
            (self, suivant),
            (Self::Draft, Self::Estimated)
                | (Self::Estimated, Self::PendingApproval)
                | (Self::Approved, Self::Running)
                | (Self::Running, Self::Completed)
                | (Self::Running, Self::PartiallyCompleted)
                | (Self::Running, Self::Cancelled)
                | (Self::PendingApproval, Self::Refused)
                | (Self::PendingApproval, Self::Cancelled)
        );
        if autorise {
            Ok(())
        } else {
            Err(ErreurTransition::Interdite(self, suivant))
        }
    }
}

/// plan de recherche proposé à partir d'un compte client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PlanRecherche {
    pub id: String,
    pub compte: String,
    pub description: String,
    pub marche: String,
    pub langue: String,
    /// Concurrents déclarés par l'agence, jamais découverts activement (R12, D3).
    pub concurrents: Vec<String>,
    /// Axes proposés par le modèle, vérifiables et éditables avant estimation.
    pub seeds: Vec<String>,
    pub etat: EtatPlan,
}

/// Estimation affichée avant l'engagement. Le prix par page vient de la
/// configuration de l'instance : le moteur n'invente aucun montant (R9).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Estimation {
    pub pages: u32,
    pub requetes: u32,
    pub appels_gsc: u32,
    pub cout_estime: f64,
}

/// Plafond quotidien Search Console par type de rapport (D15). Au-delà, un
/// export ne peut pas être complet et le plan passe en `PartiallyCompleted`.
pub const PLAFOND_GSC_LIGNES: usize = 50_000;

/// Degré de complétude d'une collecte GSC (D15/D19). La preuve porte ce degré :
/// le moteur ne promet jamais plus que ce que l'API a réellement renvoyé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComplétudeCollecte {
    /// Export complet : aucun avertissement.
    Complete,
    /// Troncature sous le plafond : avertissement, statut non dégradé (D19).
    Avertissement,
    /// Plafond des 50 000 lignes atteint : statut dégradé (D15).
    Partielle,
}

/// Décide de l'état final et du degré de complétude après une collecte GSC.
///
/// `tronque` vient du connecteur ; `nombre_lignes` est le nombre de lignes
/// réellement renvoyées. Seul le plafond API dégrade le plan (D15) ; une
/// troncature sous le plafond ne produit qu'un avertissement (D19).
/// Aucune horloge, aucun réseau, aucun prix.
#[must_use]
pub fn etat_apres_collecte(tronque: bool, nombre_lignes: usize) -> (EtatPlan, ComplétudeCollecte) {
    if tronque && nombre_lignes >= PLAFOND_GSC_LIGNES {
        (EtatPlan::PartiallyCompleted, ComplétudeCollecte::Partielle)
    } else if tronque {
        (EtatPlan::Completed, ComplétudeCollecte::Avertissement)
    } else {
        (EtatPlan::Completed, ComplétudeCollecte::Complete)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("research cost estimate is not representable")]
pub struct ErreurEstimation;

/// Calcule l'estimation de façon déterministe (D1 : pas de montant avant
/// F-EVAL-3 ; le tarif est un paramètre, pas une constante du code).
pub fn estimer(
    pages: u32,
    requetes: u32,
    cout_par_page: f64,
    lignes_par_appel: u32,
) -> Result<Estimation, ErreurEstimation> {
    let par_appel = lignes_par_appel.max(1);
    let appels_gsc = requetes.div_ceil(par_appel);
    let total = f64::from(pages) * cout_par_page;
    if !total.is_finite() {
        return Err(ErreurEstimation);
    }
    let cout_estime = if total.abs() <= f64::MAX / 100.0 {
        (total * 100.0).round() / 100.0
    } else {
        total
    };
    Ok(Estimation {
        pages,
        requetes,
        appels_gsc,
        cout_estime,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approbation_jamais_a_la_portee_d_un_agent() {
        assert!(EtatPlan::Draft.avancer(EtatPlan::Estimated).is_ok());
        assert!(EtatPlan::Estimated
            .avancer(EtatPlan::PendingApproval)
            .is_ok());
        assert!(matches!(
            EtatPlan::PendingApproval.avancer(EtatPlan::Approved),
            Err(ErreurTransition::Interdite(
                EtatPlan::PendingApproval,
                EtatPlan::Approved
            ))
        ));
        // Une fois approuvé par un humain, le moteur peut lancer le run.
        assert!(EtatPlan::Approved.avancer(EtatPlan::Running).is_ok());
        assert!(EtatPlan::Running
            .avancer(EtatPlan::PartiallyCompleted)
            .is_ok());
        assert!(EtatPlan::Completed.avancer(EtatPlan::Running).is_err());
    }

    #[test]
    fn troncature_au_plafond_degrade_le_plan_sous_plafond_avertit_seulement() {
        // D15 : le plafond API dégrade le plan.
        assert_eq!(
            etat_apres_collecte(true, PLAFOND_GSC_LIGNES),
            (EtatPlan::PartiallyCompleted, ComplétudeCollecte::Partielle)
        );
        assert_eq!(
            etat_apres_collecte(true, PLAFOND_GSC_LIGNES + 1),
            (EtatPlan::PartiallyCompleted, ComplétudeCollecte::Partielle)
        );
        // D19 : sous le plafond, simple avertissement, statut non dégradé.
        assert_eq!(
            etat_apres_collecte(true, PLAFOND_GSC_LIGNES - 1),
            (EtatPlan::Completed, ComplétudeCollecte::Avertissement)
        );
        // Export complet : aucun avertissement.
        assert_eq!(
            etat_apres_collecte(false, 100),
            (EtatPlan::Completed, ComplétudeCollecte::Complete)
        );
    }

    #[test]
    fn estimation_bornee_et_deterministe() {
        let e = estimer(10, 60_000, 0.13, 25_000).unwrap();
        assert_eq!(e.appels_gsc, 3);
        assert_eq!(e.cout_estime, 1.3);
        assert_eq!(e, estimer(10, 60_000, 0.13, 25_000).unwrap());
        assert_eq!(estimer(0, 0, 0.13, 25_000).unwrap().appels_gsc, 0);
        assert_eq!(estimer(1, 0, 1e307, 25_000).unwrap().cout_estime, 1e307);
        assert!(estimer(u32::MAX, u32::MAX, f64::MAX, 1).is_err());
    }
}
