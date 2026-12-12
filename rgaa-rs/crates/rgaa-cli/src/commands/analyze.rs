use std::fmt::Write;

use rgaa_core::{AuditDomain, AuditType, CrawlConfig};
use rgaa_orchestrator::Orchestrator;

use crate::commands::{write_output, CommonArgs};
use crate::config::Config;
use crate::CliError;

/// Exit code for an audit that ran but did not satisfy the completion gate.
/// A caller (CI, orchestrator) must be able to tell a partial audit from a
/// successful one by status alone, without parsing the report.
pub const INCOMPLETE_AUDIT_EXIT_CODE: i32 = 1;

#[derive(Debug, clap::Args)]
pub struct AnalyzeArgs {
    #[clap(flatten)]
    pub common: CommonArgs,
    #[clap(long, conflicts_with = "profile", help = "URL to audit")]
    pub url: Option<String>,
    #[clap(
        long,
        help = "Audit exactly the URLs in this file (one HTTP(S) URL per line)"
    )]
    pub urls_file: Option<std::path::PathBuf>,
    #[clap(
        long,
        conflicts_with = "url",
        help = "Name of a configured URL profile"
    )]
    pub profile: Option<String>,
    #[clap(long, help = "Enable verbose output with detailed progress")]
    pub verbose: bool,
    #[clap(
        long,
        value_enum,
        default_value = "complet",
        help = "Audit scope: rapide (25 criteria), complementaire (50), complet (106); partial scopes always exit 1"
    )]
    pub audit_type: AuditTypeArg,
    #[clap(
        long,
        value_delimiter = ',',
        default_value = "a11y",
        help = "Domains to evaluate: a11y,seo"
    )]
    pub domains: Vec<AuditDomainArg>,
}

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum AuditDomainArg {
    A11y,
    Seo,
}

impl From<AuditDomainArg> for AuditDomain {
    fn from(value: AuditDomainArg) -> Self {
        match value {
            AuditDomainArg::A11y => Self::A11y,
            AuditDomainArg::Seo => Self::Seo,
        }
    }
}

/// CLI spelling of the three audit scopes. Kept separate from the domain enum
/// so `rgaa-core` does not have to depend on clap.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum AuditTypeArg {
    Rapide,
    Complementaire,
    Complet,
}

impl From<AuditTypeArg> for AuditType {
    fn from(value: AuditTypeArg) -> Self {
        match value {
            AuditTypeArg::Rapide => Self::Rapide,
            AuditTypeArg::Complementaire => Self::Complementaire,
            AuditTypeArg::Complet => Self::Complet,
        }
    }
}

pub async fn run(args: AnalyzeArgs) -> Result<i32, CliError> {
    let config = Config::load(args.common.config.as_deref())
        .map_err(|error| CliError::invalid_input(error.to_string()))?;
    let url = resolve_url(&config, args.url, args.profile)?;

    if args.verbose {
        eprintln!("Starting audit for: {}", url);
    }

    let crawl_config = crawl_config(
        &config,
        args.audit_type.into(),
        args.domains.into_iter().map(Into::into).collect(),
    )?;
    let orchestrator = Orchestrator::new();

    if args.verbose {
        eprintln!("Running accessibility audit...");
    }

    let result = if let Some(path) = args.urls_file {
        let content = tokio::fs::read_to_string(&path)
            .await
            .map_err(|error| CliError::invalid_input(format!("cannot read {}: {error}", path.display())))?;
        let pages = parse_page_urls(&content)?;
        if pages.len() > crawl_config.max_pages {
            return Err(CliError::invalid_input(format!(
                "URL list has {} pages but RGAA_MAX_PAGES is {}; increase the limit to audit the entire list",
                pages.len(), crawl_config.max_pages
            )));
        }
        if args.verbose {
            eprintln!("Auditing {} explicit page(s): {}", pages.len(), pages.join(", "));
        }
        orchestrator.run_explicit_audit(&url, pages, &crawl_config).await
    } else {
        match std::env::var("RGAA_SITEMAP_URL")
        .ok()
        .filter(|s| !s.is_empty())
    {
        Some(sitemap_url) => {
            if args.verbose {
                eprintln!("Discovering pillar pages from sitemap: {sitemap_url}");
            }
            let pages =
                crate::sitemap::discover_pillar_pages(&sitemap_url, &url, crawl_config.max_pages)
                    .await?;
            if pages.is_empty() {
                return Err(CliError::execution(format!(
                    "sitemap {sitemap_url} yielded no top-level pages to audit"
                )));
            }
            if args.verbose {
                eprintln!("Auditing {} page(s): {}", pages.len(), pages.join(", "));
            }
            orchestrator
                .run_explicit_audit(&url, pages, &crawl_config)
                .await
        }
        None => orchestrator.run_crawl_and_audit(&url, &crawl_config).await,
        }
    }
    .map_err(|error| CliError::execution(error.to_string()))?;

    let format = args.common.format.as_deref().unwrap_or("json");

    if args.verbose {
        eprintln!("Audit finished. Generating {format} report...");
    }

    let rendered = render_output(&result, format)?;
    write_output(&args.common.output, &rendered)?;
    Ok(audit_exit_code(&result))
}

/// A result that did not pass the completion gate is still rendered (the
/// report explains what is missing), but the process must not claim success.
fn audit_exit_code(result: &rgaa_core::AuditResult) -> i32 {
    if result.audit_complete {
        0
    } else {
        eprintln!(
            "warning: audit is incomplete ({} of {} criteria decided); \
             not claiming a complete RGAA audit",
            result.passed + result.failed + result.na,
            result.total_criteria
        );
        INCOMPLETE_AUDIT_EXIT_CODE
    }
}

/// Validate and deduplicate an explicit page list, preserving input order.
fn parse_page_urls(content: &str) -> Result<Vec<String>, CliError> {
    let mut pages = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (index, line) in content.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parsed = reqwest::Url::parse(line).map_err(|error| {
            CliError::invalid_input(format!("invalid URL on line {}: {error}", index + 1))
        })?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err(CliError::invalid_input(format!(
                "line {} must contain an HTTP(S) URL with a host",
                index + 1
            )));
        }
        let normalized = parsed.to_string();
        if seen.insert(normalized.clone()) {
            pages.push(normalized);
        }
    }
    if pages.is_empty() {
        return Err(CliError::invalid_input("URL list contains no pages"));
    }
    Ok(pages)
}

fn render_output(result: &rgaa_core::AuditResult, format: &str) -> Result<String, CliError> {
    match format.to_lowercase().as_str() {
        "json" => serde_json::to_string_pretty(result)
            .map_err(|error| CliError::execution(error.to_string())),
        "table" => Ok(render_table(result)),
        "html" => render_html(result),
        other => Err(CliError::invalid_input(format!(
            "unsupported format '{other}'"
        ))),
    }
}

fn render_table(result: &rgaa_core::AuditResult) -> String {
    let mut out = String::new();
    let _ = writeln!(&mut out, "=== RGAA Audit Results ===");
    let _ = writeln!(&mut out);
    let _ = writeln!(&mut out, "Audit ID: {}", result.audit_id);
    let _ = writeln!(&mut out, "URL: {}", result.url);
    let _ = writeln!(
        &mut out,
        "Audit Type: {} ({} criteria)",
        result.audit_type.label(),
        result.audit_type.count()
    );
    let _ = writeln!(&mut out, "Conformity: {}", result.etat_conformite);
    if let Some(notice) = result.audit_type.partial_notice() {
        let _ = writeln!(&mut out, "Notice: {notice}");
    }
    let _ = writeln!(&mut out, "Global Rate: {:.1}%", result.taux_global);
    let _ = writeln!(&mut out, "Coverage: {:.1}%", result.coverage_percent);
    let _ = writeln!(&mut out);
    let _ = writeln!(&mut out, "--- Results ---");
    let _ = writeln!(&mut out, "Passed:   {}", result.passed);
    let _ = writeln!(&mut out, "Failed:   {}", result.failed);
    let _ = writeln!(&mut out, "N/A:      {}", result.na);
    let _ = writeln!(&mut out, "Total:    {}", result.total_criteria);
    let _ = writeln!(&mut out);
    let _ = writeln!(&mut out, "--- Pages ---");
    for page in &result.pages {
        let _ = writeln!(&mut out, "{}", page.url);
        for criterion in &page.criteria {
            let status_symbol = match criterion.status {
                rgaa_core::CriterionStatus::Pass => "[PASS]",
                rgaa_core::CriterionStatus::Fail => "[FAIL]",
                rgaa_core::CriterionStatus::NotApplicable => "[N/A]",
                rgaa_core::CriterionStatus::NeedsReview => "[REVIEW]",
                _ => "[??]",
            };
            let _ = writeln!(
                &mut out,
                "  {} {} - {}",
                status_symbol, criterion.criterion_id, criterion.title
            );
        }
    }
    out
}

fn render_html(result: &rgaa_core::AuditResult) -> Result<String, CliError> {
    let bundle = rgaa_core::AuditBundle::try_from(result.clone())
        .map_err(|error| CliError::execution(error.to_string()))?;
    Ok(rgaa_report::report::html::generate_html_report(&bundle))
}

fn resolve_url(
    config: &Config,
    url: Option<String>,
    profile: Option<String>,
) -> Result<String, CliError> {
    let resolved = match (url, profile) {
        (Some(url), None) => Ok(url),
        (None, Some(profile)) => config
            .url_profiles
            .get(&profile)
            .map(|entry| entry.url.clone())
            .ok_or_else(|| CliError::invalid_input(format!("unknown url profile '{profile}'"))),
        (None, None) => config
            .url_profiles
            .get("default")
            .map(|entry| entry.url.clone())
            .ok_or_else(|| CliError::invalid_input("provide --url or a configured url profile")),
        (Some(_), Some(_)) => unreachable!("clap enforces url/profile exclusivity"),
    }?;
    Ok(with_scheme(resolved))
}

/// Prepends `https://` when the URL has no scheme, so bare domains like
/// `example.com` work the same as they do when typed into a browser.
///
/// Checks for an actual leading scheme via `Url::parse` rather than a
/// substring search for `"://"` — the latter is fooled by a bare domain
/// whose query string happens to contain `"://"`, e.g.
/// `example.test/search?next=https://other.test/`, which `contains` sees as
/// "already has a scheme" and leaves the real host without one.
fn with_scheme(url: String) -> String {
    if reqwest::Url::parse(&url).is_ok() {
        url
    } else {
        format!("https://{url}")
    }
}

fn crawl_config(
    _config: &Config,
    audit_type: AuditType,
    domains: Vec<AuditDomain>,
) -> Result<CrawlConfig, CliError> {
    let mut crawl_config = CrawlConfig {
        audit_type,
        domains,
        ..CrawlConfig::default()
    };
    if let Some(max_pages) = std::env::var("RGAA_MAX_PAGES")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
    {
        if max_pages == 0 {
            return Err(CliError::invalid_input(
                "RGAA_MAX_PAGES must be greater than 0",
            ));
        }
        crawl_config.max_pages = max_pages;
    }
    if let Some(max_depth) = std::env::var("RGAA_MAX_DEPTH")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        crawl_config.max_depth = max_depth;
    }
    if let Some(sample_mode) = std::env::var("RGAA_SAMPLE_MODE")
        .ok()
        .and_then(|v| v.parse::<bool>().ok())
    {
        crawl_config.sample_mode = sample_mode;
    }
    Ok(crawl_config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_type_argument_reaches_the_orchestrator_config() {
        let config = Config::default();
        for (arg, expected) in [
            (AuditTypeArg::Rapide, AuditType::Rapide),
            (AuditTypeArg::Complementaire, AuditType::Complementaire),
            (AuditTypeArg::Complet, AuditType::Complet),
        ] {
            let crawl = crawl_config(&config, arg.into(), vec![AuditDomain::A11y]).unwrap();
            assert_eq!(crawl.audit_type, expected);
        }
    }

    #[test]
    fn an_incomplete_audit_exits_nonzero_even_though_it_is_rendered() {
        let mut result = rgaa_core::AuditResult {
            audit_id: "a".into(),
            navigateur_audit: None,
            url: "https://a.test".into(),
            pages: vec![],
            site_criteria: vec![],
            total_criteria: 106,
            passed: 10,
            failed: 0,
            na: 0,
            overall_compliance: 100.0,
            taux_global: 100.0,
            coverage_percent: 0.0,
            automatic_verdict_coverage_percent: 0.0,
            test_evidence_coverage_percent: 0.0,
            verified_compliance_percent: 0.0,
            etat_conformite: "partielle".into(),
            duration_ms: 0,
            audit_complete: false,
            audit_type: AuditType::Complet,
            domain_observations: vec![],
        };
        assert_eq!(audit_exit_code(&result), INCOMPLETE_AUDIT_EXIT_CODE);
        assert_ne!(audit_exit_code(&result), 0);
        result.audit_complete = true;
        assert_eq!(audit_exit_code(&result), 0);
    }

    #[test]
    fn explicit_page_list_preserves_order_and_deduplicates() {
        assert_eq!(
            parse_page_urls(
                "# requested pages\nhttps://a.test/b\n\nhttps://a.test/\nhttps://a.test/b\n"
            )
            .unwrap(),
            vec!["https://a.test/b", "https://a.test/"]
        );
    }

    #[test]
    fn explicit_page_list_rejects_empty_and_non_http_urls() {
        for content in ["# empty\n", "file:///tmp/page.html", "not a URL"] {
            assert!(parse_page_urls(content).is_err());
        }
    }

    #[test]
    fn resolves_explicit_url_over_profiles() {
        let config = Config::default();
        assert_eq!(
            resolve_url(&config, Some("https://a.test".into()), None).unwrap(),
            "https://a.test"
        );
    }

    #[test]
    fn unknown_profile_is_rejected() {
        let config = Config::default();
        assert!(resolve_url(&config, None, Some("missing".into())).is_err());
    }

    #[test]
    fn default_profile_is_used_when_no_arguments() {
        let mut config = Config::default();
        config.url_profiles.insert(
            "default".into(),
            crate::config::UrlProfile {
                url: "https://default.test".into(),
                viewport: None,
            },
        );
        assert_eq!(
            resolve_url(&config, None, None).unwrap(),
            "https://default.test"
        );
    }

    #[test]
    fn adds_https_scheme_to_bare_domain() {
        let config = Config::default();
        assert_eq!(
            resolve_url(&config, Some("danijelagracner.com".into()), None).unwrap(),
            "https://danijelagracner.com"
        );
    }

    #[test]
    fn preserves_explicit_http_scheme() {
        let config = Config::default();
        assert_eq!(
            resolve_url(&config, Some("http://a.test".into()), None).unwrap(),
            "http://a.test"
        );
    }

    #[test]
    fn adds_scheme_even_when_query_string_contains_a_scheme_like_substring() {
        let config = Config::default();
        assert_eq!(
            resolve_url(
                &config,
                Some("example.test/search?next=https://other.test/".into()),
                None
            )
            .unwrap(),
            "https://example.test/search?next=https://other.test/"
        );
    }
}
