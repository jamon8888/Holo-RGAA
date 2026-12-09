//! Audit structurel des ressources observées par Obscura (F-AUD-8).
//! Les mesures ne sont pas des indicateurs de rendu : redirections et échecs réseau sont hors périmètre.

use rgaa_core::CriterionStatus;
use rgaa_obscura::NetworkCapture;
use serde::Serialize;
use std::collections::BTreeSet;

pub const CONTROLE_ID: &str = "perf.structure";
const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_REQUESTS: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RapportPerformance {
    pub controle: &'static str,
    pub statut: CriterionStatus,
    pub poids_decompresse: u64,
    pub nombre_requetes: usize,
    pub formats_images: Vec<String>,
    pub libelle: String,
}

pub struct AuditeurPerformance;

impl AuditeurPerformance {
    #[must_use]
    pub fn auditer(capture: &NetworkCapture) -> RapportPerformance {
        // Les redirections et les échecs ne font pas partie de la mesure structurelle.
        let requetes_reussies = capture
            .requests
            .iter()
            .filter(|r| r.status.is_some_and(|status| (200..300).contains(&status)));
        let poids_decompresse = requetes_reussies
            .clone()
            .filter_map(|r| r.decoded_bytes)
            .sum();
        let nombre_requetes = requetes_reussies.clone().count();
        let formats_images: Vec<String> = capture
            .requests
            .iter()
            .filter_map(|r| {
                let image = r.resource_type.as_deref() == Some("Image")
                    && r.status.is_some_and(|status| (200..300).contains(&status));
                let content_type = r
                    .response_headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
                    .map(|(_, v)| v.split(';').next().unwrap_or(v).trim().to_owned());
                image.then_some(content_type).flatten()
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let statut = if poids_decompresse <= MAX_BYTES && nombre_requetes <= MAX_REQUESTS {
            CriterionStatus::Pass
        } else {
            CriterionStatus::Fail
        };
        let libelle = format!("Mesure structurelle : {poids_decompresse} octets décompressés, {nombre_requetes} requêtes, {} format(s) d'image. Redirections et échecs réseau hors périmètre.", formats_images.len());
        RapportPerformance {
            controle: CONTROLE_ID,
            statut,
            poids_decompresse,
            nombre_requetes,
            formats_images,
            libelle,
        }
    }
}
