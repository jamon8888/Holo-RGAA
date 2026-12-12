//! Lecture en lecture seule de `/llms.txt`, avec une borne sur le corps décodé.

use chrono::{DateTime, Utc};
use reqwest::header::LOCATION;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use crate::{http, CollecteError};

pub const LIMITE_OCTETS_DECODED: usize = 256 * 1024;
const MAX_REDIRECTIONS: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EtatLlmsTxt {
    Lu,
    Incomplet,
    Echec,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreuveLlmsTxt {
    pub url_demandee: String,
    pub url_finale: Option<String>,
    pub statut_http: Option<u16>,
    pub content_length: Option<u64>,
    pub taille_decodee_octets: Option<u64>,
    pub taille_decodee_minimale_octets: Option<u64>,
    pub octets_conserves: usize,
    pub sha256: Option<String>,
    pub complete: bool,
    pub etat: EtatLlmsTxt,
    pub raison: Option<String>,
    pub lue_le: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollecteLlmsTxt {
    pub preuve: PreuveLlmsTxt,
}

/// Lit l'URL racine `/llms.txt`, sans suivre les URL contenues dans le fichier.
///
/// Le flux est lu après décompression HTTP jusqu'à 262 145 octets au maximum.
/// Un dépassement conserve et hache uniquement le préfixe de 262 144 octets.
pub async fn collecter_llms_txt(origine: &str) -> Result<CollecteLlmsTxt, CollecteError> {
    let base = Url::parse(origine).map_err(|_| CollecteError::UrlRefusee)?;
    if !rgaa_spider::public_http_url(base.as_str()) {
        return Err(CollecteError::UrlRefusee);
    }
    let mut url = base
        .join("/llms.txt")
        .map_err(|_| CollecteError::UrlRefusee)?;
    let url_demandee = url.to_string();
    let client = http::client_public_decoded()?;
    let mut redirections = 0;
    let mut reponse = None;
    let mut raison = None;

    loop {
        if !rgaa_spider::public_http_url(url.as_str()) {
            raison = Some("redirection vers une URL refusée".to_string());
            break;
        }
        match client.get(url.clone()).send().await {
            Err(error) => {
                raison = Some(http::raison(&error));
                break;
            }
            Ok(response) if response.status().is_redirection() => {
                let next = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| url.join(value).ok());
                match next {
                    Some(next)
                        if redirections < MAX_REDIRECTIONS
                            && rgaa_spider::public_http_url(next.as_str()) =>
                    {
                        url = next;
                        redirections += 1;
                    }
                    _ => {
                        raison = Some("redirection refusée ou limite atteinte".to_string());
                        reponse = Some(response);
                        break;
                    }
                }
            }
            Ok(response) => {
                reponse = Some(response);
                break;
            }
        }
    }

    let lue_le = Utc::now();
    let Some(response) = reponse else {
        return Ok(CollecteLlmsTxt {
            preuve: PreuveLlmsTxt {
                url_demandee,
                url_finale: None,
                statut_http: None,
                content_length: None,
                taille_decodee_octets: None,
                taille_decodee_minimale_octets: None,
                octets_conserves: 0,
                sha256: None,
                complete: false,
                etat: EtatLlmsTxt::Echec,
                raison,
                lue_le,
            },
        });
    };

    let statut_http = response.status().as_u16();
    let content_length = response.content_length();
    let url_finale = url.to_string();
    if !response.status().is_success() {
        return Ok(CollecteLlmsTxt {
            preuve: PreuveLlmsTxt {
                url_demandee,
                url_finale: Some(url_finale),
                statut_http: Some(statut_http),
                content_length,
                taille_decodee_octets: None,
                taille_decodee_minimale_octets: None,
                octets_conserves: 0,
                sha256: None,
                complete: false,
                etat: EtatLlmsTxt::Echec,
                raison: Some(format!("réponse HTTP non réussie ({statut_http})")),
                lue_le,
            },
        });
    }

    let mut stream = response;
    let mut bytes = Vec::with_capacity(LIMITE_OCTETS_DECODED + 1);
    while bytes.len() <= LIMITE_OCTETS_DECODED {
        match stream.chunk().await {
            Ok(Some(chunk)) => {
                let remaining = LIMITE_OCTETS_DECODED + 1 - bytes.len();
                bytes.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
                if bytes.len() > LIMITE_OCTETS_DECODED {
                    break;
                }
            }
            Ok(None) => break,
            Err(error) => {
                raison = Some(http::raison(&error));
                break;
            }
        }
    }

    let too_large = bytes.len() > LIMITE_OCTETS_DECODED;
    bytes.truncate(LIMITE_OCTETS_DECODED);
    let complete = raison.is_none() && !too_large;
    let sha256 = format!("{:x}", Sha256::digest(&bytes));
    Ok(CollecteLlmsTxt {
        preuve: PreuveLlmsTxt {
            url_demandee,
            url_finale: Some(url_finale),
            statut_http: Some(statut_http),
            content_length,
            taille_decodee_octets: complete.then_some(bytes.len() as u64),
            taille_decodee_minimale_octets: too_large.then_some((LIMITE_OCTETS_DECODED + 1) as u64),
            octets_conserves: bytes.len(),
            sha256: Some(sha256),
            complete,
            etat: if complete {
                EtatLlmsTxt::Lu
            } else {
                EtatLlmsTxt::Incomplet
            },
            raison: raison
                .or_else(|| too_large.then(|| "corps supérieur à 256 KiB décodés".into())),
            lue_le,
        },
    })
}
