//! Sécurité passive (F-AUD-3) : en-têtes HTTP, certificat TLS, versions exposées.
//!
//! Crate à part : le collecteur Domaine (F-MES-2) ne rend aucun verdict et sert aussi la
//! délivrabilité (F-AUD-2). Cet auditeur lit sa [`Collecte`] et ne fait **aucune requête**
//! (R12). La confiance de la chaîne TLS n'est pas jugée : le collecteur ne la vérifie pas.

mod certificat;
mod en_tetes;

use std::collections::HashSet;

use rgaa_collecteur_domaine::{Collecte, Lecture};
use rgaa_core::CriterionStatus;
use serde::{Deserialize, Serialize};

const CONTROLES: &str = include_str!("../controles.toml");

#[derive(Debug, thiserror::Error)]
pub enum ErreurAudit {
    #[error("référentiel TOML invalide : {0}")]
    Toml(#[from] toml::de::Error),
    #[error("référentiel refusé : {0}")]
    Referentiel(String),
    #[error("l'empreinte de la collecte ne correspond pas à sa preuve")]
    Empreinte,
    #[error(transparent)]
    Collecte(#[from] rgaa_collecteur_domaine::CollecteError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Automatisation {
    Automatique,
}

/// Partie de la collecte que le contrôle lit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capture {
    Http,
    Certificat,
}

/// Calcul d'un contrôle et ses seuils.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "regle", rename_all = "kebab-case")]
pub enum Regle {
    Hsts {
        max_age_min: Option<u64>,
    },
    Csp,
    Nosniff,
    Encadrement,
    ReferrerPolicy {
        valeurs: Vec<String>,
        valeurs_a_revoir: Vec<String>,
    },
    CertificatValidite,
    CertificatEcheance {
        jours: Option<u16>,
    },
    CertificatNomHote,
    VersionExposee {
        en_tetes: Vec<String>,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub struct Controle {
    pub id: String,
    pub source: String,
    pub capture: Capture,
    pub automatisation: Automatisation,
    #[serde(flatten)]
    pub regle: Regle,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Referentiel {
    pub schema_version: u32,
    pub controles: Vec<Controle>,
}

impl Referentiel {
    /// Le référentiel livré avec la crate (`controles.toml`).
    pub fn integre() -> Result<Self, ErreurAudit> {
        Self::charger(CONTROLES)
    }

    /// Charge un référentiel, par exemple celui d'une agence qui fixe ses seuils.
    pub fn charger(source: &str) -> Result<Self, ErreurAudit> {
        let referentiel: Self = toml::from_str(source)?;
        let refus = |message: String| Err(ErreurAudit::Referentiel(message));
        if referentiel.schema_version != 1 {
            return refus("version de schéma non prise en charge".into());
        }
        let mut ids = HashSet::new();
        for controle in &referentiel.controles {
            if !controle.id.starts_with("secu.") || !ids.insert(&controle.id) {
                return refus(format!(
                    "identifiant non qualifié ou répété : {}",
                    controle.id
                ));
            }
            if controle.source.trim().is_empty() {
                return refus(format!("source absente : {}", controle.id));
            }
        }
        Ok(referentiel)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Verdict {
    pub controle: String,
    pub statut: CriterionStatus,
    pub constat: String,
    /// Chaînes lues dans la collecte, telles quelles.
    pub observe: Vec<String>,
    /// SHA-256 de la collecte qui fonde le verdict (R4).
    pub empreinte_collecte: String,
}

/// Résultat d'une règle, avant rattachement au contrôle.
struct Issue {
    statut: CriterionStatus,
    constat: String,
    observe: Vec<String>,
}

impl Issue {
    fn new(statut: CriterionStatus, constat: impl Into<String>) -> Self {
        Self {
            statut,
            constat: constat.into(),
            observe: Vec::new(),
        }
    }

    fn avec(mut self, observe: impl IntoIterator<Item = String>) -> Self {
        self.observe.extend(observe);
        self
    }
}

/// Applique la règle si la lecture a abouti.
fn lue<T>(lecture: &Lecture<T>, regle: impl FnOnce(&T) -> Issue) -> Issue {
    match lecture {
        Lecture::Lue(valeur) => regle(valeur),
        Lecture::NonApplicable => {
            Issue::new(CriterionStatus::NotApplicable, "sans objet pour cette URL")
        }
        Lecture::Echec(raison) => Issue::new(
            CriterionStatus::NeedsReview,
            format!("non observé : {raison}"),
        ),
    }
}

pub struct AuditeurSecurite;

impl AuditeurSecurite {
    /// Un verdict par contrôle, dans l'ordre du référentiel.
    pub fn auditer(
        referentiel: &Referentiel,
        collecte: &Collecte,
    ) -> Result<Vec<Verdict>, ErreurAudit> {
        if collecte.preuve.sha256()? != collecte.sha256 {
            return Err(ErreurAudit::Empreinte);
        }
        let http = &collecte.preuve.http;
        let certificat = &collecte.preuve.certificat;
        let date = collecte.collectee_le;
        Ok(referentiel
            .controles
            .iter()
            .map(|controle| {
                let issue = match &controle.regle {
                    Regle::Hsts { max_age_min } => lue(http, |r| en_tetes::hsts(r, *max_age_min)),
                    Regle::Csp => lue(http, en_tetes::csp),
                    Regle::Nosniff => lue(http, en_tetes::nosniff),
                    Regle::Encadrement => lue(http, en_tetes::encadrement),
                    Regle::ReferrerPolicy {
                        valeurs,
                        valeurs_a_revoir,
                    } => lue(http, |r| {
                        en_tetes::referrer_policy(r, valeurs, valeurs_a_revoir)
                    }),
                    Regle::VersionExposee { en_tetes: noms } => {
                        lue(http, |r| en_tetes::version_exposee(r, noms))
                    }
                    Regle::CertificatValidite => lue(certificat, |c| certificat::validite(c, date)),
                    Regle::CertificatEcheance { jours } => {
                        lue(certificat, |c| certificat::echeance(c, date, *jours))
                    }
                    Regle::CertificatNomHote => lue(certificat, certificat::nom_hote),
                };
                Verdict {
                    controle: controle.id.clone(),
                    statut: issue.statut,
                    constat: issue.constat,
                    observe: issue.observe,
                    empreinte_collecte: collecte.sha256.clone(),
                }
            })
            .collect())
    }
}
