//! Vulnérabilités connues via OSV (`POST /v1/querybatch`), uniquement sur mandat.

use std::{collections::BTreeMap, collections::BTreeSet, future::Future, time::Duration};

use serde::Serialize;
use serde_json::{json, Value};

use crate::{Ecosysteme, Inventaire, Mandat, Origine};

pub const URL_OSV: &str = "https://api.osv.dev/v1/querybatch";

const TAILLE_LOT: usize = 500;
const PAGES_MAX: usize = 20;

/// Seul point de sortie réseau du collecteur ; injecté pour être observable.
pub trait ClientHttp: Sync {
    fn poster(
        &self,
        url: &str,
        corps: &Value,
    ) -> impl Future<Output = Result<Value, String>> + Send;
}

pub struct ClientReqwest(reqwest::Client);

impl ClientReqwest {
    #[must_use = "le client doit être utilisé"]
    pub fn new() -> Result<Self, reqwest::Error> {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map(Self)
    }
}

impl ClientHttp for ClientReqwest {
    async fn poster(&self, url: &str, corps: &Value) -> Result<Value, String> {
        let reponse = self.0.post(url).json(corps).send().await;
        let reponse = reponse.map_err(|e| e.to_string())?;
        if !reponse.status().is_success() {
            return Err(format!("statut HTTP {}", reponse.status()));
        }
        reponse.json().await.map_err(|e| e.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Vulnerabilite {
    pub ecosysteme: Ecosysteme,
    pub nom: String,
    pub version: String,
    /// Identifiants OSV ; fiche sur `https://osv.dev/vulnerability/<id>`.
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "etat", rename_all = "snake_case")]
pub enum RequeteVulnerabilites {
    NonAutorisee,
    Echec {
        motif: String,
        /// Trouvées avant l'échec : elles restent valides.
        vulnerabilites: Vec<Vulnerabilite>,
    },
    Faite {
        interrogees: usize,
        /// Sans version connue ou hors registre public : rien n'a été envoyé pour elles.
        non_interrogees: usize,
        vulnerabilites: Vec<Vulnerabilite>,
    },
}

/// Noms d'écosystème du schéma OSV.
fn ecosysteme_osv(ecosysteme: Ecosysteme) -> &'static str {
    match ecosysteme {
        Ecosysteme::Cargo => "crates.io",
        Ecosysteme::Composer => "Packagist",
        Ecosysteme::Maven => "Maven",
        Ecosysteme::Npm => "npm",
        Ecosysteme::Pip => "PyPI",
    }
}

type Paquet = (Ecosysteme, String, String);

pub(crate) async fn interroger<C: ClientHttp>(
    inventaire: &Inventaire,
    mandat: Mandat,
    client: &C,
) -> RequeteVulnerabilites {
    if !mandat.vulnerabilites_tierces {
        return RequeteVulnerabilites::NonAutorisee;
    }
    let mut paquets = BTreeSet::new();
    let mut ecartes = BTreeSet::new();
    for d in &inventaire.dependances {
        match &d.version {
            Some(v) if d.origine == Origine::Registre => {
                paquets.insert((d.ecosysteme, d.nom.clone(), v.clone()));
            }
            _ => {
                ecartes.insert((d.ecosysteme, d.nom.clone(), d.version.clone()));
            }
        }
    }
    let mut trouvees = BTreeMap::new();
    let resultat = chercher(paquets.iter().cloned().collect(), client, &mut trouvees).await;
    let vulnerabilites = trouvees
        .into_iter()
        .map(|((ecosysteme, nom, version), ids)| Vulnerabilite {
            ecosysteme,
            nom,
            version,
            ids: ids.into_iter().collect(),
        })
        .collect();
    match resultat {
        Ok(()) => RequeteVulnerabilites::Faite {
            interrogees: paquets.len(),
            non_interrogees: ecartes.len(),
            vulnerabilites,
        },
        Err(motif) => RequeteVulnerabilites::Echec {
            motif,
            vulnerabilites,
        },
    }
}

async fn chercher<C: ClientHttp>(
    paquets: Vec<Paquet>,
    client: &C,
    trouvees: &mut BTreeMap<Paquet, BTreeSet<String>>,
) -> Result<(), String> {
    let mut attente: Vec<(Paquet, Option<String>)> =
        paquets.into_iter().map(|p| (p, None)).collect();

    for _ in 0..PAGES_MAX {
        let mut suite = Vec::new();
        for lot in attente.chunks(TAILLE_LOT) {
            let requetes: Vec<Value> = lot
                .iter()
                .map(|((ecosysteme, nom, version), jeton)| {
                    let mut requete = json!({
                        "package": { "ecosystem": ecosysteme_osv(*ecosysteme), "name": nom },
                        "version": version,
                    });
                    if let Some(jeton) = jeton {
                        requete["page_token"] = json!(jeton);
                    }
                    requete
                })
                .collect();
            let reponse = client
                .poster(URL_OSV, &json!({ "queries": requetes }))
                .await?;
            let resultats = reponse["results"]
                .as_array()
                .filter(|r| r.len() == lot.len())
                .ok_or("réponse OSV inattendue")?;
            for ((paquet, _), resultat) in lot.iter().zip(resultats) {
                for id in resultat["vulns"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v["id"].as_str())
                {
                    trouvees
                        .entry(paquet.clone())
                        .or_default()
                        .insert(id.to_string());
                }
                if let Some(jeton) = resultat["next_page_token"].as_str() {
                    suite.push((paquet.clone(), Some(jeton.to_string())));
                }
            }
        }
        if suite.is_empty() {
            return Ok(());
        }
        attente = suite;
    }
    Err("pagination OSV interrompue : résultats incomplets".into())
}
