//! Métriques et rapport de comparaison pour le benchmark multi-sites.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

/// Métriques de benchmark disponibles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MetriqueBenchmark {
    /// Structure HTML, balisage, sémantique.
    Structure,
    /// Core Web Vitals, temps de chargement, ressources.
    Performance,
    /// En-têtes sécurité, TLS, CSP, HSTS.
    Securite,
    /// SEO technique: titles, headings, meta, robots.txt.
    Seo,
    /// RGAA / accessibilité (critères automatiques).
    Accessibilite,
}

/// Métriques agrégées pour un site.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct SiteMetrics {
    // Structure
    pub pages_total: usize,
    pub pages_avec_title: usize,
    pub taille_moyenne_octets: usize,

    // Performance
    pub temps_chargement_median_ms: u64,
    pub temps_chargement_p95: u64,

    // Sécurité
    pub tls_valide: bool,
    pub spf_present: bool,
    pub dmarc_present: bool,
    pub mx_present: bool,
    pub hsts_present: bool,
    pub csp_present: bool,

    // SEO
    pub pages_indexables: usize,
    pub robots_txt_present: bool,

    // Accessibilité (échantillon)
    pub violations_a11y_total: usize,
    pub violations_a11y_par_severite: BTreeMap<String, usize>,
}

impl SiteMetrics {
    /// Score global pondéré (0-100).
    pub fn score_global(&self) -> u8 {
        let mut score = 0u16;
        let mut poids = 0u16;

        // Structure (20%)
        if self.pages_total > 0 {
            let pct_title = self.pages_avec_title as f64 / self.pages_total as f64;
            score += (pct_title * 20.0) as u16;
        }
        poids += 20;

        // Performance (25%)
        if self.temps_chargement_median_ms > 0 && self.temps_chargement_median_ms < 2500 {
            score += 25;
        } else if self.temps_chargement_median_ms < 4000 {
            score += 15;
        }
        poids += 25;

        // Sécurité (25%)
        let mut sec_score = 0;
        if self.tls_valide {
            sec_score += 5;
        }
        if self.spf_present {
            sec_score += 5;
        }
        if self.dmarc_present {
            sec_score += 5;
        }
        if self.mx_present {
            sec_score += 5;
        }
        if self.hsts_present {
            sec_score += 5;
        }
        if self.csp_present {
            sec_score += 5;
        }
        score += sec_score;
        poids += 25;

        // SEO (15%)
        let mut seo_score = 0;
        if self.robots_txt_present {
            seo_score += 8;
        }
        if self.pages_indexables > 0 {
            seo_score += 7;
        }
        score += seo_score;
        poids += 15;

        // Accessibilité (15%)
        let a11y_score = if self.violations_a11y_total == 0 {
            15
        } else if self.violations_a11y_total < 5 {
            10
        } else {
            5
        };
        score += a11y_score;
        poids += 15;

        ((score as f64 / poids as f64) * 100.0).round() as u8
    }
}

/// Rapport de comparaison multi-sites.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ComparisonReport {
    /// Identifiant unique du rapport (UUID v4).
    pub id: String,
    pub site_principal: SiteBenchmarkSummary,
    pub concurrents: Vec<SiteBenchmarkSummary>,
    pub comparaison: ComparaisonDetaillee,
    /// Timestamp RFC3339.
    pub timestamp: String,
    pub config: serde_json::Value, // BenchmarkConfig serialisé
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SiteBenchmarkSummary {
    pub url: String,
    pub est_principal: bool,
    pub score_global: u8,
    pub metriques: SiteMetrics,
    pub crawl_stats: CrawlStatsSummary,
    pub domaine_stats: Option<DomaineStatsSummary>,
    pub gsc_stats: Option<GscStatsSummary>,
    pub erreurs: Vec<String>,
    /// Timestamp RFC3339.
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CrawlStatsSummary {
    pub urls_crawlées: usize,
    pub pages_valides: usize,
    pub pages_erreur: usize,
    pub temps_total_ms: u64,
    pub taille_totale_octets: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DomaineStatsSummary {
    pub dns_spf: bool,
    pub dns_dmarc: bool,
    pub dns_mx: bool,
    pub tls_valide: bool,
    pub http_status: u16,
    pub nb_redirections: usize,
    pub hsts: bool,
    pub csp: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GscStatsSummary {
    pub requetes_total: u64,
    pub impressions_total: u64,
    pub clics_total: u64,
    pub position_moyenne: f64,
    pub pages_indexees: usize,
}

/// Comparaison détaillée entre le principal et les concurrents.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ComparaisonDetaillee {
    /// Pour chaque métrique, la position du principal (1 = meilleur).
    pub positions: BTreeMap<String, usize>,
    /// Écart de score global avec chaque concurrent.
    pub ecarts_score: Vec<EcartScore>,
    /// Points forts du principal vs concurrents.
    pub points_forts: Vec<String>,
    /// Points faibles du principal vs concurrents.
    pub points_faibles: Vec<String>,
    /// Recommandations prioritaires.
    pub recommandations: Vec<RecommandationBenchmark>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EcartScore {
    pub concurrent_url: String,
    pub score_principal: u8,
    pub score_concurrent: u8,
    pub ecart: i8, // positif = principal meilleur
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RecommandationBenchmark {
    pub priorite: u8, // 1 = haute, 2 = moyenne, 3 = basse
    pub categorie: String,
    pub description: String,
    pub impact_estime: String,
}

impl ComparisonReport {
    /// Génère le rapport à partir des résultats bruts.
    pub fn from_results(
        results: &[crate::SiteBenchmarkResult],
        config: &crate::BenchmarkConfig,
    ) -> Self {
        let mut summaries = Vec::new();
        for r in results {
            let summary = SiteBenchmarkSummary {
                url: r.url.clone(),
                est_principal: r.est_principal,
                score_global: r.metriques.score_global(),
                metriques: r.metriques.clone(),
                crawl_stats: CrawlStatsSummary {
                    urls_crawlées: r.crawl_stats.urls_crawlées,
                    pages_valides: r.crawl_stats.pages_valides,
                    pages_erreur: r.crawl_stats.pages_erreur,
                    temps_total_ms: r.crawl_stats.temps_total_ms,
                    taille_totale_octets: r.crawl_stats.taille_totale_octets,
                },
                domaine_stats: r.domaine_stats.as_ref().map(|d| DomaineStatsSummary {
                    dns_spf: d.dns_spf,
                    dns_dmarc: d.dns_dmarc,
                    dns_mx: d.dns_mx,
                    tls_valide: d.tls_valide,
                    http_status: d.http_status,
                    nb_redirections: d.redirections.len(),
                    hsts: d
                        .en_tetes_securite
                        .get("strict-transport-security")
                        .is_some(),
                    csp: d.en_tetes_securite.get("content-security-policy").is_some(),
                }),
                gsc_stats: r.gsc_stats.as_ref().map(|g| GscStatsSummary {
                    requetes_total: g.requetes_total,
                    impressions_total: g.impressions_total,
                    clics_total: g.clics_total,
                    position_moyenne: g.position_moyenne,
                    pages_indexees: g.pages_indexees,
                }),
                erreurs: r.erreurs.clone(),
                timestamp: r.timestamp.clone(),
            };
            summaries.push(summary);
        }

        let principal = summaries
            .iter()
            .find(|s| s.est_principal)
            .cloned()
            .expect("site principal");
        let concurrents: Vec<_> = summaries.into_iter().filter(|s| !s.est_principal).collect();

        let comparaison = Self::comparer(&principal, &concurrents);

        Self {
            id: Uuid::new_v4().to_string(),
            site_principal: principal,
            concurrents,
            comparaison,
            timestamp: chrono::Utc::now().to_rfc3339(),
            config: serde_json::to_value(config).unwrap_or_default(),
        }
    }

    fn comparer(
        principal: &SiteBenchmarkSummary,
        concurrents: &[SiteBenchmarkSummary],
    ) -> ComparaisonDetaillee {
        let mut positions = BTreeMap::new();
        let mut ecarts_score = Vec::new();
        let mut points_forts = Vec::new();
        let mut points_faibles = Vec::new();
        let mut recommandations = Vec::new();

        for concurrent in concurrents {
            // Score global
            let ecart = principal.score_global as i16 - concurrent.score_global as i16;
            ecarts_score.push(EcartScore {
                concurrent_url: concurrent.url.clone(),
                score_principal: principal.score_global,
                score_concurrent: concurrent.score_global,
                ecart: ecart as i8,
            });

            if ecart > 0 {
                points_forts.push(format!(
                    "Score global supérieur à {} ({} vs {})",
                    concurrent.url, principal.score_global, concurrent.score_global
                ));
            } else if ecart < 0 {
                points_faibles.push(format!(
                    "Score global inférieur à {} ({} vs {})",
                    concurrent.url, principal.score_global, concurrent.score_global
                ));
            }

            // Métriques détaillées
            Self::comparer_metriques(
                &principal.metriques,
                &concurrent.metriques,
                &concurrent.url,
                &mut points_forts,
                &mut points_faibles,
            );
        }

        // Recommandations basées sur les points faibles
        if principal.metriques.temps_chargement_median_ms > 2500 {
            recommandations.push(RecommandationBenchmark {
                priorite: 1,
                categorie: "Performance".into(),
                description: "Temps de chargement médian > 2.5s".into(),
                impact_estime: "Amélioration Core Web Vitals, taux de conversion".into(),
            });
        }
        if !principal.metriques.tls_valide {
            recommandations.push(RecommandationBenchmark {
                priorite: 1,
                categorie: "Sécurité".into(),
                description: "TLS invalide ou expiré".into(),
                impact_estime: "Confiance utilisateur, SEO".into(),
            });
        }
        if !principal.metriques.hsts_present {
            recommandations.push(RecommandationBenchmark {
                priorite: 2,
                categorie: "Sécurité".into(),
                description: "HSTS absent".into(),
                impact_estime: "Protection MITM, conformité".into(),
            });
        }
        if !principal.metriques.csp_present {
            recommandations.push(RecommandationBenchmark {
                priorite: 2,
                categorie: "Sécurité".into(),
                description: "CSP absente".into(),
                impact_estime: "Protection XSS".into(),
            });
        }
        if principal.metriques.violations_a11y_total > 0 {
            recommandations.push(RecommandationBenchmark {
                priorite: 1,
                categorie: "Accessibilité".into(),
                description: format!(
                    "{} violations d'accessibilité détectées",
                    principal.metriques.violations_a11y_total
                ),
                impact_estime: "Conformité RGAA, inclusion".into(),
            });
        }

        ComparaisonDetaillee {
            positions,
            ecarts_score,
            points_forts,
            points_faibles,
            recommandations,
        }
    }

    fn comparer_metriques(
        p: &SiteMetrics,
        c: &SiteMetrics,
        concurrent_url: &str,
        forts: &mut Vec<String>,
        faibles: &mut Vec<String>,
    ) {
        // Performance
        if p.temps_chargement_median_ms > 0 && c.temps_chargement_median_ms > 0 {
            if p.temps_chargement_median_ms < c.temps_chargement_median_ms {
                forts.push(format!(
                    "Chargement plus rapide que {} ({}ms vs {}ms)",
                    concurrent_url, p.temps_chargement_median_ms, c.temps_chargement_median_ms
                ));
            } else if p.temps_chargement_median_ms > c.temps_chargement_median_ms {
                faibles.push(format!(
                    "Chargement plus lent que {} ({}ms vs {}ms)",
                    concurrent_url, p.temps_chargement_median_ms, c.temps_chargement_median_ms
                ));
            }
        }

        // Sécurité
        if p.tls_valide && !c.tls_valide {
            forts.push(format!("TLS valide vs {}", concurrent_url));
        }
        if !p.tls_valide && c.tls_valide {
            faibles.push(format!("TLS invalide vs {}", concurrent_url));
        }
        if p.hsts_present && !c.hsts_present {
            forts.push(format!("HSTS présent vs {}", concurrent_url));
        }
        if !p.hsts_present && c.hsts_present {
            faibles.push(format!("HSTS absent vs {}", concurrent_url));
        }
        if p.csp_present && !c.csp_present {
            forts.push(format!("CSP présente vs {}", concurrent_url));
        }
        if !p.csp_present && c.csp_present {
            faibles.push(format!("CSP absente vs {}", concurrent_url));
        }

        // Structure
        if p.pages_avec_title == p.pages_total && c.pages_avec_title < c.pages_total {
            forts.push(format!(
                "Toutes les pages ont un title vs {}",
                concurrent_url
            ));
        }
        if p.pages_avec_title < p.pages_total && c.pages_avec_title == c.pages_total {
            faibles.push(format!("Pages sans title vs {}", concurrent_url));
        }
    }
}

/// Configuration par défaut pour le benchmark.
impl Default for crate::BenchmarkConfig {
    fn default() -> Self {
        Self {
            site_principal: String::new(),
            concurrents: Vec::new(),
            metriques: vec![
                MetriqueBenchmark::Structure,
                MetriqueBenchmark::Performance,
                MetriqueBenchmark::Securite,
                MetriqueBenchmark::Seo,
                MetriqueBenchmark::Accessibilite,
            ],
            plafond_urls_par_site: 100,
            inclure_gsc: false,
            periode_gsc: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn score_global_calcul_correct() {
        let mut m = SiteMetrics::default();
        m.pages_total = 10;
        m.pages_avec_title = 10;
        m.temps_chargement_median_ms = 1500;
        m.tls_valide = true;
        m.spf_present = true;
        m.dmarc_present = true;
        m.mx_present = true;
        m.hsts_present = true;
        m.csp_present = true;
        m.robots_txt_present = true;
        m.pages_indexables = 8;
        assert!(m.score_global() > 80);
    }

    #[test]
    fn score_global_penalise_erreurs() {
        let mut m = SiteMetrics::default();
        m.pages_total = 10;
        m.pages_avec_title = 5;
        m.temps_chargement_median_ms = 5000;
        m.tls_valide = false;
        assert!(m.score_global() < 50);
    }
}
