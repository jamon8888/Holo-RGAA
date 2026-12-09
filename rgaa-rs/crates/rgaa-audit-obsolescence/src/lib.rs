//! Obsolescence (F-AUD-4) : un composant détecté (F-CAR-3) est-il en fin de vie ?
//!
//! Niveau **Automatique**, mais seulement sur ce que la liste datée sourcée
//! (`data/fins-de-vie.toml`, même format que celle du collecteur Dépôt) couvre : `fail` si la
//! date de fin de la ligne qui couvre la version est dépassée, `pass` si elle ne l'est pas,
//! `review` pour tout le reste (version non exposée, produit ou cycle absent de la liste, fin
//! donnée au mois). Aucune version ni date n'est déduite ou estimée. L'inventaire de stack est
//! un minimum : l'absence d'un composant ne prouve rien, et aucun verdict n'est rendu sur lui.
//! Aucune requête réseau, aucune horloge : la date de référence est un paramètre.

use std::collections::HashSet;

use chrono::NaiveDate;
use rgaa_collecteur_depot::{EtatFin, FinsDeVie};
use rgaa_collecteur_domaine::Composant;
use rgaa_core::CriterionStatus;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const CONTROLES: &str = include_str!("../controles.toml");
const FINS_DE_VIE: &str = include_str!("../data/fins-de-vie.toml");

#[derive(Debug, thiserror::Error)]
pub enum ErreurAudit {
    #[error("référentiel TOML invalide : {0}")]
    Toml(#[from] toml::de::Error),
    #[error("référentiel refusé : {0}")]
    Referentiel(String),
    #[error("liste de fins de vie refusée : {0}")]
    FinsDeVie(String),
    #[error("inventaire non sérialisable : {0}")]
    Inventaire(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Automatisation {
    Automatique,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "regle", rename_all = "kebab-case")]
pub enum Regle {
    FinDeVie,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Controle {
    pub id: String,
    pub source: String,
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

    pub fn charger(source: &str) -> Result<Self, ErreurAudit> {
        let referentiel: Self = toml::from_str(source)?;
        let refus = |message: String| Err(ErreurAudit::Referentiel(message));
        if referentiel.schema_version != 1 {
            return refus("version de schéma non prise en charge".into());
        }
        let mut ids = HashSet::new();
        for controle in &referentiel.controles {
            if !controle.id.starts_with("obso.") || !ids.insert(&controle.id) {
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
    pub composant: String,
    pub version: Option<String>,
    pub statut: CriterionStatus,
    pub constat: String,
    /// Preuve du détecteur de stack, telle quelle (en-tête, marqueur HTML ou URL).
    pub observe: Vec<String>,
    /// Date de fin et source de la ligne de la liste qui fonde le verdict, copiées telles quelles.
    pub fin: Option<String>,
    pub source: Option<String>,
    /// SHA-256 de l'inventaire de composants lu (R4).
    pub empreinte_composants: String,
}

pub struct AuditeurObsolescence;

impl AuditeurObsolescence {
    /// La liste de fins de vie livrée avec la crate.
    pub fn fins_de_vie_integrees() -> Result<FinsDeVie, ErreurAudit> {
        FinsDeVie::charger(FINS_DE_VIE).map_err(|e| ErreurAudit::FinsDeVie(e.to_string()))
    }

    /// Un verdict par contrôle et par composant, dans l'ordre du référentiel puis de l'inventaire.
    pub fn auditer(
        referentiel: &Referentiel,
        fins: &FinsDeVie,
        composants: &[Composant],
        date: NaiveDate,
    ) -> Result<Vec<Verdict>, ErreurAudit> {
        let empreinte = hex(&Sha256::digest(serde_json::to_vec(composants)?));
        let mut verdicts = Vec::new();
        for controle in &referentiel.controles {
            let Regle::FinDeVie = controle.regle;
            for c in composants {
                let ligne = c.version.as_deref().and_then(|v| fins.ligne(&c.nom, v));
                let version = c.version.as_deref().unwrap_or("non exposée");
                let (statut, constat) = match (ligne, ligne.map(|l| l.etat(date))) {
                    (Some(l), Some(EtatFin::Depassee)) => (
                        CriterionStatus::Fail,
                        format!("{} {version} : fin de vie le {}", c.nom, l.fin),
                    ),
                    (Some(l), Some(EtatFin::Maintenue)) => (
                        CriterionStatus::Pass,
                        format!(
                            "{} {version} : fin de vie le {}, non atteinte",
                            c.nom, l.fin
                        ),
                    ),
                    (Some(l), _) => (
                        CriterionStatus::NeedsReview,
                        format!(
                            "{} {version} : fin de vie en {}, date du jour à vérifier",
                            c.nom, l.fin
                        ),
                    ),
                    (None, _) => (
                        CriterionStatus::NeedsReview,
                        if c.version.is_none() {
                            format!("{} : version non exposée, fin de vie inconnue", c.nom)
                        } else if fins.connait(&c.nom) {
                            format!(
                                "{} {version} : cycle absent de la liste des fins de vie",
                                c.nom
                            )
                        } else {
                            format!(
                                "{} {version} : produit absent de la liste des fins de vie",
                                c.nom
                            )
                        },
                    ),
                };
                verdicts.push(Verdict {
                    controle: controle.id.clone(),
                    composant: c.nom.clone(),
                    version: c.version.clone(),
                    statut,
                    constat,
                    observe: vec![c.preuve.clone()],
                    fin: ligne.map(|l| l.fin.clone()),
                    source: ligne.map(|l| l.source.clone()),
                    empreinte_composants: empreinte.clone(),
                });
            }
        }
        Ok(verdicts)
    }
}

fn hex(octets: &[u8]) -> String {
    octets.iter().map(|o| format!("{o:02x}")).collect()
}
