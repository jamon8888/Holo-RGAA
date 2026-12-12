//! Le trait connecteur et les connecteurs livrés. Un connecteur ne voit jamais
//! de jeton : il dit quoi appeler et quoi lire dans la réponse.

use crate::Erreur;
use chrono::{Duration, NaiveDate};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

/// Bornes de l'API Search Analytics (sources primaires Google, 2026-12-08).
pub const LIGNES_PAR_PAGE_MAX: u32 = 25_000;
pub const LIGNES_PAR_JOUR_MAX: u32 = 50_000;
/// Les données finalisées ne sont disponibles qu'après 2-3 jours (D14).
pub const DECALAGE_FRAICHEUR_JOURS: i64 = 3;
pub const JOURS_BASELINE: i64 = 90;
pub const JOURS_COURANT: i64 = 28;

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

    /// Période courante de [`JOURS_COURANT`] jours, terminée à `aujourdhui - 3`
    /// pour ne jamais consommer de données « fresh » instables (décision D14).
    #[must_use]
    pub fn courante(aujourdhui: NaiveDate) -> Self {
        let fin = aujourdhui - Duration::days(DECALAGE_FRAICHEUR_JOURS);
        Self {
            debut: fin - Duration::days(JOURS_COURANT - 1),
            fin,
        }
    }

    /// Baseline de [`JOURS_BASELINE`] jours, avec la même borne de fraîcheur.
    #[must_use]
    pub fn baseline(aujourdhui: NaiveDate) -> Self {
        let fin = aujourdhui - Duration::days(DECALAGE_FRAICHEUR_JOURS);
        Self {
            debut: fin - Duration::days(JOURS_BASELINE - 1),
            fin,
        }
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

/// Type d'appareil pour la dimension `device` de l'API Search Console.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Device {
    Desktop,
    Mobile,
    Tablet,
}

impl Device {
    /// Retourne la valeur attendue par l'API GSC.
    #[must_use]
    pub fn as_gsc_value(self) -> &'static str {
        match self {
            Self::Desktop => "DESKTOP",
            Self::Mobile => "MOBILE",
            Self::Tablet => "TABLET",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DemandeRecherche {
    /// `https://www.example.com/` ou `sc-domain:example.com`.
    pub propriete: String,
    pub periode: Periode,
    /// Par exemple `query`, `page`, `country`, `device`.
    pub dimensions: Vec<String>,
    /// Lignes par page, 1 à [`LIGNES_PAR_PAGE_MAX`] (25 000).
    pub row_limit: u32,
    /// Décalage initial, en lignes (0 par défaut).
    pub start_row: u32,
    /// Borne de sécurité : nombre maximal de lignes récupérées (50 000 par
    /// jour et par type de recherche côté Google).
    pub max_lignes: u32,
    /// Filtre optionnel par type d'appareil (desktop/mobile/tablet).
    /// Si absent, aucune dimension `device` n'est envoyée à l'API.
    pub device: Option<Device>,
}

impl DemandeRecherche {
    /// Construit une demande avec les réglages par défaut de l'API.
    #[must_use]
    pub fn new(propriete: impl Into<String>, periode: Periode, dimensions: Vec<String>) -> Self {
        Self {
            propriete: propriete.into(),
            periode,
            dimensions,
            row_limit: LIGNES_PAR_PAGE_MAX,
            start_row: 0,
            max_lignes: LIGNES_PAR_JOUR_MAX,
            device: None,
        }
    }

    /// Même demande, décalée de `start_row` lignes.
    #[must_use]
    pub fn page(&self, start_row: u32) -> Self {
        Self {
            start_row,
            device: self.device,
            ..self.clone()
        }
    }

    /// Définit le filtre par type d'appareil.
    #[must_use]
    pub fn with_device(mut self, device: Device) -> Self {
        self.device = Some(device);
        self
    }

    fn verifier(&self) -> Result<(), Erreur> {
        self.periode.verifier()?;
        if self.row_limit == 0 || self.row_limit > LIGNES_PAR_PAGE_MAX {
            return Err(Erreur::Demande("rowLimit hors de 1..=25000"));
        }
        if self.max_lignes == 0 || self.max_lignes > LIGNES_PAR_JOUR_MAX {
            return Err(Erreur::Demande("limite de lignes hors de 1..=50000"));
        }
        Ok(())
    }
}

/// Une page de réponse de l'API, au plus [`LIGNES_PAR_PAGE_MAX`] lignes.
#[derive(Debug, Serialize, Deserialize)]
pub struct RapportRecherche {
    /// Vide quand la propriété n'a pas de donnée sur la période.
    #[serde(default, alias = "rows")]
    pub lignes: Vec<LigneRecherche>,
}

/// Export complet, assemblé page par page et porteur de sa propre preuve.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RapportRechercheComplet {
    #[serde(default, alias = "rows")]
    pub lignes: Vec<LigneRecherche>,
    /// SHA-256 hexadécimal de la concaténation des lignes renvoyées par l'API.
    pub preuve_sha256: String,
    pub nombre_lignes: usize,
    pub nombre_appels: usize,
    /// Vrai si la borne de sécurité ou le plafond API a été atteint.
    pub tronque: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LigneRecherche {
    #[serde(default, alias = "keys")]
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
        demande.verifier()?;
        let propriete = demande.propriete.as_str();
        if !["https://", "http://", "sc-domain:"]
            .iter()
            .any(|prefixe| propriete.starts_with(prefixe))
        {
            return Err(Erreur::Demande("propriété Search Console non reconnue"));
        }

        let mut dimensions = demande.dimensions.clone();
        let has_device = demande.device.is_some();
        if has_device {
            dimensions.push("device".to_string());
        }

        let mut body = json!({
            "startDate": demande.periode.debut,
            "endDate": demande.periode.fin,
            "dimensions": dimensions,
            "rowLimit": demande.row_limit,
            "startRow": demande.start_row,
        });

        if let Some(device) = demande.device {
            body["dimensionFilterGroups"] = json!([{
                "filters": [{
                    "dimension": "device",
                    "operator": "EQUALS",
                    "expression": device.as_gsc_value()
                }]
            }]);
        }

        Ok((
            sous(api, &["sites", propriete, "searchAnalytics", "query"])?,
            body,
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
    #[serde(default, alias = "rows")]
    pub lignes: Vec<LigneGa4>,
    #[serde(default, alias = "rowCount")]
    pub total: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LigneGa4 {
    #[serde(default, alias = "dimensionValues")]
    pub dimensions: Vec<ValeurGa4>,
    #[serde(default, alias = "metricValues")]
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
