use chrono::{Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::{ErreurCollecte, Inventaire};

const DONNEES: &str = include_str!("../data/fins-de-vie.toml");

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinsDeVie {
    pub schema_version: u32,
    pub releve_le: String,
    pub fins: Vec<FinDeVie>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinDeVie {
    /// `<écosystème>:<nom>`, par exemple `pip:django`.
    pub produit: String,
    /// Préfixe de version par segments : `4.2` couvre `4.2.11`, pas `4.20`.
    pub version: String,
    /// `AAAA-MM-JJ`, ou `AAAA-MM` quand la source ne donne pas de jour.
    pub fin: String,
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EtatFin {
    Depassee,
    Maintenue,
    ARevoir,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConstatFin {
    pub produit: String,
    pub version: Option<String>,
    pub manifeste: String,
    pub etat: EtatFin,
    pub fin: Option<String>,
    pub source: Option<String>,
}

/// Premier et dernier jour couverts par une date publiée.
fn bornes(fin: &str) -> Option<(NaiveDate, NaiveDate)> {
    if let Ok(jour) = NaiveDate::parse_from_str(fin, "%Y-%m-%d") {
        return Some((jour, jour));
    }
    let premier = NaiveDate::parse_from_str(&format!("{fin}-01"), "%Y-%m-%d").ok()?;
    let dernier = premier.checked_add_months(Months::new(1))?.pred_opt()?;
    Some((premier, dernier))
}

impl FinDeVie {
    /// Situation à `date` d'une version couverte par cette ligne ; `ARevoir` si la date de
    /// fin n'a pas de jour et que `date` tombe dans le mois.
    #[must_use]
    pub fn etat(&self, date: NaiveDate) -> EtatFin {
        match bornes(&self.fin) {
            Some((_, dernier)) if date > dernier => EtatFin::Depassee,
            Some((premier, _)) if date < premier => EtatFin::Maintenue,
            Some((premier, dernier)) if premier == dernier => EtatFin::Maintenue,
            _ => EtatFin::ARevoir,
        }
    }
}

impl FinsDeVie {
    /// Le produit figure-t-il dans la table, quelle que soit la version ?
    #[must_use]
    pub fn connait(&self, produit: &str) -> bool {
        self.fins.iter().any(|f| f.produit == produit)
    }

    /// Ligne qui couvre `version` : la plus précise l'emporte, quel que soit l'ordre du fichier.
    #[must_use]
    pub fn ligne(&self, produit: &str, version: &str) -> Option<&FinDeVie> {
        self.fins
            .iter()
            .filter(|f| {
                f.produit == produit
                    && version
                        .strip_prefix(&f.version)
                        .is_some_and(|r| r.is_empty() || r.starts_with('.'))
            })
            .max_by_key(|f| f.version.len())
    }

    /// Charge une table et refuse toute ligne sans source ou sans date lisible.
    #[must_use = "la table chargée doit être traitée"]
    pub fn charger(source: &str) -> Result<Self, ErreurCollecte> {
        let table: Self =
            toml::from_str(source).map_err(|e| ErreurCollecte::Donnees(e.to_string()))?;
        if table.schema_version != 1 || bornes(&table.releve_le).is_none() {
            return Err(ErreurCollecte::Donnees(
                "version de schéma ou date de relevé invalide".into(),
            ));
        }
        if let Some(ligne) = table
            .fins
            .iter()
            .find(|f| !f.source.starts_with("https://") || bornes(&f.fin).is_none())
        {
            return Err(ErreurCollecte::Donnees(format!(
                "{} {} : source ou date absente",
                ligne.produit, ligne.version
            )));
        }
        Ok(table)
    }

    #[must_use = "la table embarquée doit être traitée"]
    pub fn embarquee() -> Result<Self, ErreurCollecte> {
        Self::charger(DONNEES)
    }

    /// Un constat par dépendance dont le produit figure dans la table.
    #[must_use]
    pub fn evaluer(&self, inventaire: &Inventaire, date: NaiveDate) -> Vec<ConstatFin> {
        inventaire
            .dependances
            .iter()
            .filter_map(|d| {
                let produit = d.cle_produit();
                if !self.connait(&produit) {
                    return None;
                }
                let ligne = d.version.as_deref().and_then(|v| self.ligne(&produit, v));
                let etat = ligne.map_or(EtatFin::ARevoir, |l| l.etat(date));
                Some(ConstatFin {
                    produit,
                    version: d.version.clone(),
                    manifeste: d.manifeste.clone(),
                    etat,
                    fin: ligne.map(|l| l.fin.clone()),
                    source: ligne.map(|l| l.source.clone()),
                })
            })
            .collect()
    }
}
