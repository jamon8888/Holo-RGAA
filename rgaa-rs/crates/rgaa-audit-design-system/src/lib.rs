//! Inventaire déterministe du design réellement observé dans le DOM (F-AUD-9).

use rgaa_analysis::DomSnapshot;
use rgaa_core::CriterionStatus;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;

pub const CONTROLE_ID: &str = "design-system.inventaire";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InventaireDesign {
    pub controle: &'static str,
    pub statut: CriterionStatus,
    pub couleurs: Vec<String>,
    pub polices: Vec<String>,
    pub composants: Vec<String>,
    pub libelle: String,
}

pub struct AuditeurDesignSystem;

impl AuditeurDesignSystem {
    #[must_use]
    pub fn auditer(snapshot: &DomSnapshot) -> InventaireDesign {
        let mut couleurs = BTreeSet::new();
        let mut polices = BTreeSet::new();
        let mut composants = BTreeSet::new();
        let valeur = serde_json::from_str::<Value>(&snapshot.json).ok();
        if let Some(value) = &valeur {
            collect(value, &mut couleurs, &mut polices, &mut composants);
        }
        let couleurs: Vec<_> = couleurs.into_iter().collect();
        let polices: Vec<_> = polices.into_iter().collect();
        let composants: Vec<_> = composants.into_iter().collect();
        let statut = valeur.map_or(CriterionStatus::NeedsReview, |_| CriterionStatus::Pass);
        let libelle = format!("Inventaire des éléments réellement utilisés : {} couleur(s), {} police(s), {} composant(s).", couleurs.len(), polices.len(), composants.len());
        InventaireDesign {
            controle: CONTROLE_ID,
            statut,
            couleurs,
            polices,
            composants,
            libelle,
        }
    }
}

fn collect(
    value: &Value,
    couleurs: &mut BTreeSet<String>,
    polices: &mut BTreeSet<String>,
    composants: &mut BTreeSet<String>,
) {
    match value {
        Value::Object(object) => {
            for (key, value) in object {
                if let Value::String(text) = value {
                    let key = key.to_ascii_lowercase();
                    if key.contains("color") || key == "fill" || key == "stroke" {
                        couleurs.insert(text.clone());
                    }
                    if key.contains("font") {
                        polices.insert(text.clone());
                    }
                    if key == "tagname" || key == "role" || key == "component" {
                        composants.insert(text.clone());
                    }
                }
                collect(value, couleurs, polices, composants);
            }
        }
        Value::Array(values) => values
            .iter()
            .for_each(|v| collect(v, couleurs, polices, composants)),
        _ => {}
    }
}
