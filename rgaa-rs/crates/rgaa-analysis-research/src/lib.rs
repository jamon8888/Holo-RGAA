//! Auto Research analysis plugin (F-AR) — clusters GSC queries, detects SEO opportunities,
//! integrates content audit obsolescence/doublons, and produces opportunities for rgaa_opportunites.

use rgaa_analysis::{models, types::Portee, PageCapture, PluginOptions, Preuve, Result};
use rgaa_audit_contenu::{ContenuAuditor, Page};
use rgaa_audit_lisibilite_ia::{LisibiliteIaAuditor, Verdict};
use rgaa_collecteur_domaine::CollecteRobots;
use rgaa_core::types::CriterionStatus;
use rgaa_leviers::Registre;
use rgaa_opportunites::{evaluate, Constat, OrigineConstat};
use rgaa_research::{clusteriser, detecter, regles_par_defaut, LigneGsc, ReglesClustering, Seuils};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ResearchError {
    #[error("GSC data parsing error: {0}")]
    GscParse(String),
    #[error("Clustering failed: {0}")]
    Clustering(String),
    #[error("Content audit error: {0}")]
    ContentAudit(#[from] rgaa_audit_contenu::AuditError),
    #[error("Opportunities evaluation error: {0}")]
    Opportunities(String),
    #[error("Lisibilite IA error: {0}")]
    Lisibilite(#[from] rgaa_audit_lisibilite_ia::AuditError),
}

const RESEARCH_VERSION: &str = "0.1.0";

/// Tests RGAA covered by the research plugin.
/// These correspond to SEO criteria that the research plugin can evaluate.
const RESEARCH_TESTS: &[&str] = &[
    "1.1",   // Images alternatives
    "1.2",   // Contenu non textuel
    "2.1",   // Alternative synchronisée
    "2.2",   // Sous-titres
    "13.1",  // Titre de page
    "13.2",  // Liens explicites
    "13.12", // Plan de site
    "13.13", // Navigation cohérente
];

/// Research analysis plugin implementing the AnalysisPlugin trait.
pub struct ResearchPlugin;

impl rgaa_analysis::AnalysisPlugin for ResearchPlugin {
    fn id(&self) -> &'static str {
        "research"
    }

    fn version(&self) -> &'static str {
        "0.1.0"
    }

    fn tests(&self) -> &'static [&'static str] {
        RESEARCH_TESTS
    }

    fn models(&self) -> &'static [rgaa_analysis::types::ModelSpec] {
        // No local models for the research plugin - it operates on GSC data and rules
        &[]
    }

    fn models_optional(&self) -> bool {
        true // Research can run without local models
    }

    fn kind(&self) -> rgaa_analysis::types::PluginKind {
        rgaa_analysis::types::PluginKind::Natif
    }

    fn commande(&self) -> Option<String> {
        Some("rgaa-mcp".to_owned())
    }

    async fn analyze(
        &self,
        page: &rgaa_analysis::PageCapture<'_>,
        options: &rgaa_analysis::PluginOptions,
    ) -> rgaa_analysis::Result<Vec<rgaa_analysis::Preuve>> {
        // Parse options for research configuration
        let gsc_data = options
            .extra
            .get("gsc_data")
            .and_then(|v| serde_json::from_value::<Vec<LigneGsc>>(v.clone()).ok());
        let recherche_config = options
            .extra
            .get("recherche_config")
            .and_then(|v| serde_json::from_value::<ResearchConfig>(v.clone()).ok());

        let mut toutes_preuves = Vec::new();

        // 1. Process GSC data if provided
        if let Some(gsc_lines) = gsc_data {
            let seuils = recherche_config
                .as_ref()
                .map(|c| c.seuils.clone())
                .unwrap_or_default();
            let regles_clustering = recherche_config
                .as_ref()
                .map(|c| c.regles_clustering.clone())
                .unwrap_or_default();

            // Detect SEO opportunities (striking distance, cannibalisation, gap)
            let constats_seo = detecter(&gsc_lines, &seuils);
            for constat in constats_seo {
                toutes_preuves.push(convert_constat_to_preuve(constat, page.url)?);
            }

            // Cluster queries
            let clusters = clusteriser(
                &gsc_lines
                    .iter()
                    .map(|l| rgaa_research::Observation {
                        requete: l.requete.clone(),
                        pages: l
                            .page
                            .as_ref()
                            .map(|p| std::iter::once(p.clone()).collect())
                            .unwrap_or_default(),
                        impressions: l.impressions,
                    })
                    .collect::<Vec<_>>(),
                &regles_clustering,
            );

            for cluster in clusters {
                let preuve = cluster_to_preuve(&cluster, page.url)?;
                toutes_preuves.push(preuve);
            }
        }

        // 2. Content audit (obsolescence, doublons) if page content available
        if let Some(html_content) = &page.html {
            let page_obj = Page {
                url: page.url.clone(),
                texte: html_content.clone(),
            };
            let annee_reference = 2026; // Could be configurable
            let constats_contenu = rgaa_research::constats_contenu(&[page_obj], annee_reference)?;
            for constat in constats_contenu {
                toutes_preuves.push(convert_constat_to_preuve(constat, page.url)?);
            }
        }

        // 3. Lisibilité IA (robots.txt for AI bots) if URL provided
        if let Some(robots_data) = options
            .extra
            .get("robots_data")
            .and_then(|v| serde_json::from_value::<CollecteRobots>(v.clone()).ok())
        {
            let rapport_lisibilite =
                rgaa_audit_lisibilite_ia::LisibiliteIaAuditor::auditer_robots(&robots_data)?;
            for verdict in rapport_lisibilite.verdicts.values() {
                let preuve = verdict_to_preuve(verdict, page.url)?;
                toutes_preuves.push(preuve);
            }
        }

        Ok(toutes_preuves)
    }
}

/// Configuration for research plugin options
#[derive(Debug, Clone, serde::Deserialize)]
pub struct ResearchConfig {
    pub seuils: Seuils,
    pub regles_clustering: ReglesClustering,
    pub seuils_lisibilite: Option<SeuilsLisibilite>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct SeuilsLisibilite {
    pub flesch_min: Option<f64>,
    pub mots_min: Option<usize>,
}

/// Convert a SEO constat to Preuve
fn convert_constat_to_preuve(
    constat: Constat,
    page_url: String,
) -> rgaa_analysis::Result<rgaa_analysis::Preuve> {
    let empreinte = format!(
        "sha256:{}",
        constat
            .empreinte_preuve
            .strip_prefix("sha256:")
            .unwrap_or(&constat.empreinte_preuve)
    );

    let (portee, mesures) = match constat.mecanisme.as_deref() {
        Some("seo:striking-distance") => (
            Portee::Mesuree,
            json!({
                "mecanisme": "seo:striking-distance",
                "actif": constat.actif,
                "page_url": page_url,
            }),
        ),
        Some("seo:cannibalisation") => (
            Portee::Mesuree,
            json!({
                "mecanisme": "seo:cannibalisation",
                "actif": constat.actif,
                "page_url": page_url,
            }),
        ),
        Some("seo:gap-couverture") => (
            Portee::Mesuree,
            json!({
                "mecanisme": "seo:gap-couverture",
                "actif": constat.actif,
                "requete": constat.actif,
            }),
        ),
        Some(m) if m.starts_with("contenu:") => (
            Portee::Mesuree,
            json!({
                "mecanisme": m,
                "actif": constat.actif,
                "page_url": page_url,
            }),
        ),
        _ => (
            Portee::Mesuree,
            json!({
                "mecanisme": constat.mecanisme,
                "actif": constat.actif,
            }),
        ),
    };

    Ok(rgaa_analysis::Preuve {
        plugin: "research".to_owned(),
        version_plugin: "0.1.0".to_owned(),
        version_modele: None,
        tests: constat.controle_rgaa.unwrap_or_default(),
        sujet: rgaa_analysis::types::Subject::Page,
        portee,
        mesures,
        indice: None,
        artefacts: vec![],
        empreinte_entree: empreinte,
    })
}

/// Convert a cluster to Preuve
fn cluster_to_preuve(
    cluster: &rgaa_research::Cluster,
    page_url: String,
) -> rgaa_analysis::Result<rgaa_analysis::Preuve> {
    let empreinte = format!("sha256:cluster_{}", cluster.requete_principale);

    let cible_str = match cluster.cible {
        rgaa_research::Cible::MajPage => "maj_page",
        rgaa_research::Cible::NouvellePage => "nouvelle_page",
        rgaa_research::Cible::Consolidation => "consolidation",
    };

    Ok(rgaa_analysis::Preuve {
        plugin: "research".to_owned(),
        version_plugin: "0.1.0".to_owned(),
        version_modele: None,
        tests: vec!["13.12".to_owned(), "13.13".to_owned()], // Plan de site, Navigation
        sujet: rgaa_analysis::types::Subject::Page,
        portee: Portee::Mesuree,
        mesures: json!({
            "type": "cluster",
            "requete_principale": cluster.requete_principale,
            "requetes": cluster.requetes,
            "pages_communes": cluster.pages_communes,
            "impressions": cluster.impressions,
            "cible": cible_str,
        }),
        indice: None,
        artefacts: vec![],
        empreinte_entree: format!("sha256:{}", empreinte),
    })
}

/// Convert lisibilite verdict to Preuve
fn verdict_to_preuve(
    verdict: &Verdict,
    page_url: String,
) -> rgaa_analysis::Result<rgaa_analysis::Preuve> {
    let (acces, motif) = match verdict.acces {
        rgaa_audit_lisibilite_ia::Acces::Autorise => ("autorise", "autorisé par robots.txt"),
        rgaa_audit_lisibilite_ia::Acces::Bloque => ("bloque", "bloqué par robots.txt"),
        rgaa_audit_lisibilite_ia::Acces::Inconnu => ("inconnu", "accès non déterminé"),
    };

    Ok(rgaa_analysis::Preuve {
        plugin: "research".to_owned(),
        version_plugin: "0.1.0".to_owned(),
        version_modele: None,
        tests: vec!["13.1".to_owned(), "13.12".to_owned()], // Titre de page, Plan de site
        sujet: rgaa_analysis::types::Subject::Page,
        portee: Portee::Mesuree,
        mesures: json!({
            "type": "robots_ia",
            "robot": verdict.robot,
            "editeur": verdict.editeur,
            "usage": format!("{:?}", verdict.usage),
            "acces": acces,
            "motif": motif,
            "page_url": page_url,
        }),
        indice: None,
        artefacts: vec![],
        empreinte_entree: format!("sha256:robots_{}", verdict.robot),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn research_plugin_id_and_version() {
        let plugin = ResearchPlugin;
        assert_eq!(plugin.id(), "research");
        assert_eq!(plugin.version(), "0.1.0");
    }

    #[test]
    fn research_tests_served() {
        let plugin = ResearchPlugin;
        assert!(plugin.tests().contains(&"13.1"));
        assert!(plugin.tests().contains(&"13.12"));
    }

    #[test]
    fn models_optional() {
        let plugin = ResearchPlugin;
        assert!(plugin.models_optional());
        assert!(plugin.models().is_empty());
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    use rgaa_analysis::{PageCapture, PluginOptions};
    use std::collections::HashMap;

    #[tokio::test]
    async fn research_plugin_analyzes_empty_page() {
        let plugin = ResearchPlugin;
        let page = PageCapture {
            url: "https://example.test".to_owned(),
            html: None,
            title: None,
            status: 200,
        };
        let options = PluginOptions {
            extra: HashMap::new(),
            ..Default::default()
        };

        let result = plugin.analyze(&page, &options).await;
        assert!(result.is_ok());
        let preuves = result.unwrap();
        assert!(preuves.is_empty());
    }
}
