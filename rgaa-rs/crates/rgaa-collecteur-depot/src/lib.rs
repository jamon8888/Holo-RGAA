//! Collecteur Dépôt (F-MES-5) et inventaire ESN (F-AUD-13).
//!
//! Lit un dépôt local, produit un inventaire déterministe et haché, signale les fins de vie
//! d'un fichier daté et sourcé, et n'interroge OSV que si le mandat l'autorise.

mod controles;
mod fin_de_vie;
mod inventaire;
mod manifestes;
mod osv;

use std::path::Path;

use chrono::NaiveDate;
use rgaa_core::EvidenceRef;
use serde::Serialize;
use thiserror::Error;

pub use controles::{controles, Automatisation, Controle, ResultatControle};
pub use fin_de_vie::{ConstatFin, EtatFin, FinDeVie, FinsDeVie};
pub use inventaire::{
    CollecteurDepot, Dependance, Ecosysteme, Fichier, Inventaire, Lacune, Origine, SourceVersion,
};
pub use osv::{ClientHttp, ClientReqwest, RequeteVulnerabilites, Vulnerabilite, URL_OSV};

/// Ce que le compte client autorise au-delà de la lecture du dépôt.
#[derive(Debug, Clone, Copy, Default)]
pub struct Mandat {
    /// La liste des dépendances peut partir vers une base de vulnérabilités tierce.
    pub vulnerabilites_tierces: bool,
}

/// Rappel porté par chaque rapport : le levier CRA relève d'un jugement (hc-04).
pub const NOTE_CRA: &str = "Levier CRA non produit par ce collecteur : assisté, il ne vaut que \
    pour un produit installé ou distribué dont le compte client est fabricant (hc-04).";

#[derive(Debug, Error)]
pub enum ErreurCollecte {
    #[error("dépôt illisible: {0}")]
    Racine(#[from] std::io::Error),
    #[error("données invalides: {0}")]
    Donnees(String),
    #[error("sérialisation impossible: {0}")]
    Serialisation(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Serialize)]
pub struct Rapport {
    pub inventaire: Inventaire,
    /// Preuves hachées (F-MES-3) : l'inventaire, puis la réponse OSV quand elle existe.
    pub preuves: Vec<EvidenceRef>,
    pub date_reference: NaiveDate,
    pub fins_de_vie_relevees_le: String,
    pub fins_de_vie: Vec<ConstatFin>,
    pub vulnerabilites: RequeteVulnerabilites,
    pub controles: Vec<ResultatControle>,
    pub notes: Vec<String>,
}

/// Collecte le dépôt `racine` et conclut les contrôles à la date `date_reference`.
///
/// `client` n'est appelé que si `mandat.vulnerabilites_tierces` vaut `true`.
#[must_use = "le rapport doit être traité"]
pub async fn auditer<C: ClientHttp>(
    racine: &Path,
    mandat: Mandat,
    client: &C,
    date_reference: NaiveDate,
) -> Result<Rapport, ErreurCollecte> {
    let inventaire = CollecteurDepot::inventorier(racine)?;
    let table = FinsDeVie::embarquee()?;
    let fins_de_vie = table.evaluer(&inventaire, date_reference);
    let vulnerabilites = osv::interroger(&inventaire, mandat, client).await;

    let mut preuves = vec![inventaire.preuve()?];
    if let RequeteVulnerabilites::Faite { .. } = vulnerabilites {
        preuves.push(EvidenceRef::new(
            "vulnerabilites_osv",
            inventaire::empreinte(&serde_json::to_vec(&vulnerabilites)?),
        ));
    }
    let controles = controles::conclure(&inventaire, &fins_de_vie, &vulnerabilites)?;

    Ok(Rapport {
        inventaire,
        preuves,
        date_reference,
        fins_de_vie_relevees_le: table.releve_le,
        fins_de_vie,
        vulnerabilites,
        controles,
        notes: vec![NOTE_CRA.to_string()],
    })
}
