//! Le trait connecteur et les connecteurs livrés. Un connecteur ne voit jamais
//! de jeton : il dit quoi appeler et quoi lire dans la réponse.

use crate::Erreur;
use chrono::NaiveDate;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

pub trait Connecteur {
    /// L'identifiant dans le catalogue.
    const ID: &'static str;
    type Demande;
    type Rapport: DeserializeOwned;

    /// L'adresse (sous `api`) et le corps JSON de la requête de lecture.
    ///
    /// # Errors
    /// Demande invalide ou connecteur désactivé.
    fn appel(api: &Url, demande: &Self::Demande) -> Result<(Url, Value), Erreur>;
}

/// Bornes incluses.
#[derive(Debug, Clone, Copy)]
pub struct Periode {
    pub debut: NaiveDate,
    pub fin: NaiveDate,
}

impl Periode {
    fn verifier(self) -> Result<(), Erreur> {
        if self.debut > self.fin {
            return Err(Erreur::Demande("la période commence après sa fin"));
        }
        Ok(())
    }
}

fn sous(api: &Url, segments: &[&str]) -> Result<Url, Erreur> {
    let mut url = api.clone();
    url.path_segments_mut()
        .map_err(|()| Erreur::Demande("adresse d'API inutilisable"))?
        .pop_if_empty()
        .extend(segments);
    Ok(url)
}

/// Performances de recherche d'une propriété Search Console.
pub struct SearchConsole;

pub struct DemandeRecherche {
    /// `https://www.example.com/` ou `sc-domain:example.com`.
    pub propriete: String,
    pub periode: Periode,
    /// Par exemple `query`, `page`, `country`.
    pub dimensions: Vec<String>,
}

/// Au plus 1 000 lignes (défaut de l'API), les plus cliquées d'abord.
// shortcut: pas de pagination (`startRow`), à ajouter si un rapport la demande.
#[derive(Debug, Serialize, Deserialize)]
pub struct RapportRecherche {
    /// Vide quand la propriété n'a pas de donnée sur la période.
    #[serde(default, rename(deserialize = "rows"))]
    pub lignes: Vec<LigneRecherche>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LigneRecherche {
    #[serde(default, rename(deserialize = "keys"))]
    pub cles: Vec<String>,
    pub clicks: f64,
    pub impressions: f64,
    pub ctr: f64,
    pub position: f64,
}

impl Connecteur for SearchConsole {
    const ID: &'static str = "search-console";
    type Demande = DemandeRecherche;
    type Rapport = RapportRecherche;

    fn appel(api: &Url, demande: &DemandeRecherche) -> Result<(Url, Value), Erreur> {
        demande.periode.verifier()?;
        let propriete = demande.propriete.as_str();
        if !["https://", "http://", "sc-domain:"]
            .iter()
            .any(|prefixe| propriete.starts_with(prefixe))
        {
            return Err(Erreur::Demande("propriété Search Console non reconnue"));
        }
        Ok((
            sous(api, &["sites", propriete, "searchAnalytics", "query"])?,
            json!({
                "startDate": demande.periode.debut,
                "endDate": demande.periode.fin,
                "dimensions": demande.dimensions,
            }),
        ))
    }
}

/// Rapport simple de la Data API GA4 (`runReport`).
pub struct Ga4;

pub struct DemandeGa4 {
    /// L'identifiant numérique de la propriété.
    pub propriete: String,
    pub periode: Periode,
    pub dimensions: Vec<String>,
    pub mesures: Vec<String>,
}

/// Au plus 10 000 lignes (défaut de l'API) ; `total` dit combien il y en a.
// shortcut: pas de pagination (`offset`), à ajouter si un rapport la demande.
#[derive(Debug, Serialize, Deserialize)]
pub struct RapportGa4 {
    #[serde(default, rename(deserialize = "rows"))]
    pub lignes: Vec<LigneGa4>,
    #[serde(default, rename(deserialize = "rowCount"))]
    pub total: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LigneGa4 {
    #[serde(default, rename(deserialize = "dimensionValues"))]
    pub dimensions: Vec<ValeurGa4>,
    #[serde(default, rename(deserialize = "metricValues"))]
    pub mesures: Vec<ValeurGa4>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ValeurGa4 {
    #[serde(default)]
    pub value: String,
}

impl Connecteur for Ga4 {
    const ID: &'static str = "ga4";
    type Demande = DemandeGa4;
    type Rapport = RapportGa4;

    fn appel(api: &Url, demande: &DemandeGa4) -> Result<(Url, Value), Erreur> {
        demande.periode.verifier()?;
        let propriete = demande.propriete.as_str();
        if propriete.is_empty() || !propriete.bytes().all(|c| c.is_ascii_digit()) {
            return Err(Erreur::Demande("propriété GA4 : identifiant numérique"));
        }
        let noms = |liste: &[String]| -> Vec<Value> {
            liste.iter().map(|nom| json!({ "name": nom })).collect()
        };
        Ok((
            sous(api, &["properties", &format!("{propriete}:runReport")])?,
            json!({
                "dateRanges": [{ "startDate": demande.periode.debut, "endDate": demande.periode.fin }],
                "dimensions": noms(&demande.dimensions),
                "metrics": noms(&demande.mesures),
            }),
        ))
    }
}

/// Place réservée : aucun CRM cible n'est désigné.
pub struct CrmGenerique;

impl Connecteur for CrmGenerique {
    const ID: &'static str = "crm-generique";
    type Demande = ();
    type Rapport = Value;

    fn appel(_: &Url, (): &()) -> Result<(Url, Value), Erreur> {
        Err(Erreur::Desactive)
    }
}
