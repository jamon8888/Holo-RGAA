//! Runner de benchmark passif multi-sites (#737).
//!
//! Orchestre le crawl (rgaa-spider), la collecte domaine (rgaa-collecteur-domaine)
//! et optionnellement GSC pour générer un rapport comparatif.

use crate::metrics::ComparisonReport as MetricsComparisonReport;
use crate::{BenchmarkConfig, BenchmarkError, SiteBenchmarkResult};
use rgaa_collecteur_domaine::CollecteurDomaine;
use rgaa_spider::SpiderTool;
use rig_core::tool::portable::PortableTool;
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::Semaphore;
use tracing::{info, warn};

/// Runner principal qui orchestre le benchmark multi-sites.
pub struct BenchmarkRunner {
    config: BenchmarkConfig,
    spider: Arc<rgaa_spider::SpiderTool>,
    semaphore: Arc<Semaphore>, // Limite la concurrence des crawls
}

impl BenchmarkRunner {
    /// Crée un nouveau runner avec configuration.
    pub fn new(config: BenchmarkConfig) -> Result<Self, BenchmarkError> {
        if config.concurrents.len() > 3 {
            return Err(BenchmarkError::TropDeConcurrents(config.concurrents.len()));
        }
        if config.site_principal.trim().is_empty() {
            return Err(BenchmarkError::PasDeSitePrincipal);
        }

        let spider = Arc::new(rgaa_spider::SpiderTool::new());

        // Limiter à 2 crawls simultanés pour ne pas surcharger
        let semaphore = Arc::new(Semaphore::new(2));

        Ok(Self {
            config,
            spider,
            semaphore,
        })
    }

    /// Lance le benchmark complet (principal + concurrents).
    pub async fn run(&self) -> Result<MetricsComparisonReport, BenchmarkError> {
        info!("Démarrage benchmark pour {}", self.config.site_principal);

        let mut all_sites = vec![self.config.site_principal.clone()];
        all_sites.extend(self.config.concurrents.clone());

        let mut results = Vec::with_capacity(all_sites.len());

        // Crawl séquentiel pour respecter les limites de taux
        for (idx, site_url) in all_sites.into_iter().enumerate() {
            let est_principal = idx == 0;
            let _permit = self.semaphore.acquire().await.unwrap();

            info!(
                "Benchmark site {}/{}: {}",
                idx + 1,
                self.config.concurrents.len() + 1,
                site_url
            );

            match self.benchmark_site(&site_url, est_principal).await {
                Ok(result) => results.push(result),
                Err(e) => {
                    warn!("Échec benchmark pour {}: {}", site_url, e);
                    results.push(SiteBenchmarkResult {
                        url: site_url,
                        est_principal,
                        metriques: Default::default(),
                        crawl_stats: Default::default(),
                        domaine_stats: None,
                        gsc_stats: None,
                        erreurs: vec![e.to_string()],
                        timestamp: chrono::Utc::now().to_rfc3339(),
                    });
                }
            }
        }

        let report = MetricsComparisonReport::from_results(&results, &self.config);
        info!(
            "Benchmark terminé pour {} (score principal: {})",
            self.config.site_principal, report.site_principal.score_global
        );
        Ok(report)
    }

    /// Lance le benchmark pour un site unique.
    async fn benchmark_site(
        &self,
        url: &str,
        est_principal: bool,
    ) -> Result<SiteBenchmarkResult, BenchmarkError> {
        let mut erreurs = Vec::new();

        // 1. Crawl public
        let (crawl_stats, pages_data) = match self.crawl_site(url).await {
            Ok(r) => r,
            Err(e) => {
                erreurs.push(format!("crawl: {}", e));
                (Default::default(), Vec::new())
            }
        };

        // 2. Collecte domaine (DNS, TLS, HTTP, headers)
        let domaine_stats = if self.config.metriques.iter().any(|m| {
            matches!(
                m,
                crate::MetriqueBenchmark::Securite | crate::MetriqueBenchmark::Seo
            )
        }) {
            match self.collecte_domaine(url).await {
                Ok(d) => Some(d),
                Err(e) => {
                    erreurs.push(format!("domaine: {}", e));
                    None
                }
            }
        } else {
            None
        };

        // 3. GSC si demandé (principal seulement)
        let gsc_stats = if est_principal && self.config.inclure_gsc {
            self.collecte_gsc(url).await.ok()
        } else {
            None
        };

        // 4. Calculer métriques
        let metriques = self.calculer_metriques(&pages_data, &domaine_stats);

        Ok(SiteBenchmarkResult {
            url: url.to_string(),
            est_principal,
            metriques,
            crawl_stats,
            domaine_stats,
            gsc_stats,
            erreurs,
            timestamp: chrono::Utc::now().to_rfc3339(),
        })
    }

    async fn crawl_site(
        &self,
        url: &str,
    ) -> Result<(crate::CrawlStats, Vec<PageData>), BenchmarkError> {
        let start = std::time::Instant::now();
        let mut pages_data = Vec::new();
        let mut urls_crawlées = 0;
        let mut pages_valides = 0;
        let mut pages_erreur = 0;
        let mut taille_totale = 0u64;

        let args = rgaa_spider::types::CrawlSiteArgs {
            url: url.to_string(),
            max_pages: Some(self.config.plafond_urls_par_site as u32),
            max_depth: Some(3),
            respect_robots_txt: Some(true),
            concurrency_limit: Some(2),
            request_delay_ms: Some(100),
            request_timeout_ms: Some(30000),
            crawl_timeout_ms: Some(60000),
            retry_budget: Some(2),
            url_blacklist: None,
        };

        let result: rgaa_spider::types::CrawlSiteOutput = PortableTool::call(&*self.spider, args)
            .await
            .map_err(|e| BenchmarkError::Spider(e.to_string()))?;

        for page in result.pages {
            urls_crawlées += 1;
            if page.status_code == 200 {
                pages_valides += 1;
                taille_totale += page.html.len() as u64;
                pages_data.push(PageData {
                    url: page.url,
                    status: page.status_code,
                    title: extract_title(&page.html),
                    html_size: page.html.len(),
                    load_time_ms: None,
                    headers: Default::default(),
                });
            } else {
                pages_erreur += 1;
            }
        }

        let stats = crate::CrawlStats {
            urls_crawlées,
            pages_valides,
            pages_erreur,
            temps_total_ms: start.elapsed().as_millis() as u64,
            taille_totale_octets: taille_totale,
        };

        Ok((stats, pages_data))
    }

    async fn collecte_domaine(&self, url: &str) -> Result<crate::DomaineStats, BenchmarkError> {
        use rgaa_collecteur_domaine::{CollecteurDomaine, ResolveurPublic};
        let resolveur =
            ResolveurPublic::cloudflare().map_err(|e| BenchmarkError::Collecteur(e.to_string()))?;
        let collecte = CollecteurDomaine::collecter(url, &resolveur)
            .await
            .map_err(|e| BenchmarkError::Collecteur(e.to_string()))?;

        // Extract data from Lecture enum using pattern matching
        let (tls_valide, tls_expiration, http_status, redirections, en_tetes_securite) =
            match (&collecte.preuve.certificat, &collecte.preuve.http) {
                (
                    rgaa_collecteur_domaine::Lecture::Lue(cert),
                    rgaa_collecteur_domaine::Lecture::Lue(http_val),
                ) => {
                    let tls_valide = cert.pas_apres > chrono::Utc::now();
                    let tls_expiration = Some(cert.pas_apres.to_rfc3339());
                    let http_status = http_val.statut;
                    let redirections: Vec<String> = Vec::new();
                    let en_tetes_securite: BTreeMap<String, String> = http_val
                        .en_tetes
                        .iter()
                        .map(|(k, v)| (k.clone(), v.first().cloned().unwrap_or_default()))
                        .collect();
                    (
                        tls_valide,
                        tls_expiration,
                        http_status,
                        redirections,
                        en_tetes_securite,
                    )
                }
                _ => (false, None, 0, Vec::new(), BTreeMap::new()),
            };

        // Extract DNS info from Lecture enum
        let dns_spf = match &collecte.preuve.spf {
            rgaa_collecteur_domaine::Lecture::Lue(v) => !v.is_empty(),
            _ => false,
        };
        let dns_dmarc = match &collecte.preuve.dmarc {
            rgaa_collecteur_domaine::Lecture::Lue(v) => !v.is_empty(),
            _ => false,
        };
        let dns_mx = match &collecte.preuve.mx {
            rgaa_collecteur_domaine::Lecture::Lue(v) => !v.is_empty(),
            _ => false,
        };

        Ok(crate::DomaineStats {
            dns_spf,
            dns_dmarc,
            dns_mx,
            tls_valide,
            tls_expiration,
            http_status,
            redirections,
            en_tetes_securite,
        })
    }

    async fn collecte_gsc(&self, url: &str) -> Result<crate::GscStats, BenchmarkError> {
        // TODO: Intégrer rgaa-connecteurs quand disponible
        Err(BenchmarkError::ConfigInvalide(
            "GSC non encore implémenté".into(),
        ))
    }

    fn calculer_metriques(
        &self,
        pages: &[PageData],
        domaine: &Option<crate::DomaineStats>,
    ) -> crate::SiteMetrics {
        let mut metrics = crate::SiteMetrics::default();

        if pages.is_empty() {
            return metrics;
        }

        metrics.pages_total = pages.len();
        metrics.pages_avec_title = pages.iter().filter(|p| p.title.is_some()).count();
        metrics.taille_moyenne_octets = if !pages.is_empty() {
            pages.iter().map(|p| p.html_size).sum::<usize>() / pages.len()
        } else {
            0
        };

        if let Some(d) = domaine {
            metrics.tls_valide = d.tls_valide;
            metrics.spf_present = d.dns_spf;
            metrics.dmarc_present = d.dns_dmarc;
            metrics.mx_present = d.dns_mx;
            metrics.hsts_present = d
                .en_tetes_securite
                .get("strict-transport-security")
                .is_some();
            metrics.csp_present = d.en_tetes_securite.get("content-security-policy").is_some();
        }

        metrics
    }
}

/// Données d'une page crawlée.
struct PageData {
    url: String,
    status: u16,
    title: Option<String>,
    html_size: usize,
    load_time_ms: Option<u64>,
    headers: std::collections::BTreeMap<String, String>,
}

/// Extrait le title du HTML.
fn extract_title(html: &str) -> Option<String> {
    let start = html.find("<title>")?;
    let end = html[start..].find("</title>")?;
    let title = &html[start + 7..start + end];
    let title = title.trim();
    if title.is_empty() {
        None
    } else {
        Some(title.to_string())
    }
}

/// Calcul du percentile.
fn percentile(values: &[u64], p: u8) -> u64 {
    if values.is_empty() {
        return 0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    // Nearest-rank method: index = ceil(p/100 * n) - 1 (0-indexed), clamped to valid range
    let n = sorted.len() as f64;
    let idx = ((p as f64 / 100.0 * n).ceil() - 1.0).max(0.0) as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_calcul() {
        let values = vec![10, 20, 30, 40, 50];
        assert_eq!(percentile(&values, 50), 30);
        assert_eq!(percentile(&values, 95), 50);
    }
}
