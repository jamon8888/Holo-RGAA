mod proposition;

pub use proposition::{
    appliquer, dossier_propositions, identifiant, preparer, Contenu, Operation, Proposition, Refus,
    MAX_PROPOSITION_BYTES,
};

use chrono::{NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Taille maximale d'un registre de leviers.
pub const MAX_REGISTRE_BYTES: usize = 1024 * 1024;

/// Registre versionné livré avec le moteur (les leviers restent à revoir par
/// une personne avant toute utilisation, conformément à R13).
pub const REGISTRE_TOML: &str = include_str!("../leviers.toml");

/// Charge le registre versionné livré dans le dépôt.
pub fn registre_du_depot() -> Result<Registre, ErreurChargement> {
    charger(REGISTRE_TOML)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registre {
    pub schema_version: u32,
    pub leviers: Vec<Levier>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Levier {
    pub id: String,
    pub texte: String,
    pub etat: String,
    pub date: String,
    pub source: String,
    pub date_revue_humaine: Option<String>,
}

#[derive(Debug, Error)]
pub enum ErreurChargement {
    #[error("le registre dépasse la taille maximale de {MAX_REGISTRE_BYTES} octets")]
    TropVolumineux,
    #[error("version de schéma non prise en charge: {0}")]
    VersionInconnue(u32),
    #[error("TOML invalide: {0}")]
    Toml(#[from] toml::de::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub levier_id: Option<String>,
    pub message: &'static str,
}

/// Charge un registre TOML, après avoir borné sa taille et vérifié sa version.
#[must_use = "le registre chargé doit être traité"]
pub fn charger(toml_source: &str) -> Result<Registre, ErreurChargement> {
    if toml_source.len() > MAX_REGISTRE_BYTES {
        return Err(ErreurChargement::TropVolumineux);
    }
    let registre: Registre = toml::from_str(toml_source)?;
    if registre.schema_version != 1 {
        return Err(ErreurChargement::VersionInconnue(registre.schema_version));
    }
    Ok(registre)
}

/// Vérifie les invariants de publication du registre.
#[must_use = "les violations doivent être corrigées avant publication"]
pub fn validate(registre: &Registre) -> Result<(), Vec<Violation>> {
    let mut violations = Vec::new();
    let mut ids = std::collections::HashSet::with_capacity(registre.leviers.len());
    let aujourd_hui = Utc::now().date_naive();

    for levier in &registre.leviers {
        let id = (!levier.id.is_empty()).then(|| levier.id.clone());
        if !ids.insert(&levier.id) {
            violations.push(Violation {
                levier_id: id.clone(),
                message: "identifiant dupliqué",
            });
        }
        if levier.source.trim().is_empty() {
            violations.push(Violation {
                levier_id: id.clone(),
                message: "source absente",
            });
        }
        if levier.texte.trim().is_empty() || levier.etat.trim().is_empty() {
            violations.push(Violation {
                levier_id: id.clone(),
                message: "texte ou état absent",
            });
        }
        let date = parse_date(&levier.date);
        if date.is_none() {
            violations.push(Violation {
                levier_id: id.clone(),
                message: "date invalide",
            });
        }
        if let Some(date_revue) = levier.date_revue_humaine.as_deref() {
            match parse_date(date_revue) {
                None => violations.push(Violation {
                    levier_id: id.clone(),
                    message: "date de revue invalide",
                }),
                Some(revue) => {
                    if date.is_some_and(|date| revue < date) {
                        violations.push(Violation {
                            levier_id: id.clone(),
                            message: "la revue précède la date du levier",
                        });
                    }
                    if revue > aujourd_hui {
                        violations.push(Violation {
                            levier_id: id.clone(),
                            message: "date de revue dans le futur",
                        });
                    }
                }
            }
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// Retourne les leviers relus par un humain à la date demandée.
pub fn usable_levers(registre: &Registre, now: NaiveDate) -> impl Iterator<Item = &Levier> {
    registre.leviers.iter().filter(move |levier| {
        levier
            .date_revue_humaine
            .as_deref()
            .and_then(parse_date)
            .is_some_and(|date| date <= now)
    })
}

fn parse_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn levier(id: &str) -> Levier {
        Levier {
            id: id.into(),
            texte: "Levier-test fictif".into(),
            etat: "levier-test".into(),
            date: "2026-01-01".into(),
            source: "https://example.invalid/levier-test".into(),
            date_revue_humaine: Some("2026-01-02".into()),
        }
    }

    fn registre(leviers: Vec<Levier>) -> Registre {
        Registre {
            schema_version: 1,
            leviers,
        }
    }

    #[test]
    fn invariants_table_driven() {
        let duplicate = levier("levier-test-duplicate");
        let valid = registre(vec![levier("levier-test-ok")]);
        let duplicate_reg = registre(vec![duplicate.clone(), duplicate.clone()]);
        let mut missing_source = levier("levier-test-source");
        missing_source.source.clear();
        let mut missing_date = levier("levier-test-date");
        missing_date.date.clear();
        let mut review_before = levier("levier-test-review-before");
        review_before.date_revue_humaine = Some("2025-12-31".into());
        let mut review_future = levier("levier-test-review-future");
        review_future.date_revue_humaine =
            Some((Utc::now().date_naive() + chrono::Days::new(1)).to_string());
        let cases = [
            ("valid", valid, false),
            ("duplicate id", duplicate_reg, true),
            ("missing source", registre(vec![missing_source]), true),
            ("missing date", registre(vec![missing_date]), true),
            ("review before date", registre(vec![review_before]), true),
            ("review in future", registre(vec![review_future]), true),
        ];
        for (name, registre, invalid) in cases {
            assert_eq!(validate(&registre).is_err(), invalid, "{name}");
        }
    }

    #[test]
    fn charge_toml_et_refuse_les_champs_inconnus() {
        let source = r#"schema_version = 1
[[leviers]]
id = "levier-test-charge"
texte = "Levier-test fictif"
etat = "levier-test"
date = "2026-01-01"
source = "https://example.invalid/levier-test"
date_revue_humaine = "2026-01-02"
"#;
        assert_eq!(
            charger(source).expect("fixture TOML valide").leviers.len(),
            1
        );
        assert!(charger(&format!("{source}inconnu = true\n")).is_err());
    }

    #[test]
    fn non_revu_et_revue_future_ne_sont_pas_utilisables() {
        let mut non_revu = levier("levier-test-non-revu");
        non_revu.date_revue_humaine = None;
        let mut revue_future = levier("levier-test-revue-future");
        revue_future.date_revue_humaine = Some("2027-01-01".into());
        let registre = registre(vec![non_revu, revue_future, levier("levier-test-revu")]);
        let utilisables: Vec<_> = usable_levers(
            &registre,
            NaiveDate::from_ymd_opt(2026, 12, 31).expect("date fixture valide"),
        )
        .collect();
        assert_eq!(
            utilisables
                .iter()
                .map(|levier| levier.id.as_str())
                .collect::<Vec<_>>(),
            ["levier-test-revu"]
        );
    }

    #[test]
    fn registre_du_depot_contient_les_leviers_prd_sans_revue_humaine() {
        let registre = registre_du_depot().expect("registre livré valide");
        assert_eq!(registre.leviers.len(), 5);
        assert!(registre
            .leviers
            .iter()
            .all(|levier| levier.date_revue_humaine.is_none()));
        assert!(validate(&registre).is_ok());
    }
}
