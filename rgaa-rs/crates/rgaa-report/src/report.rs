use std::fmt::Write;

use rgaa_core::{AuditBundle, CriterionStatus, Finding};

pub mod html;

use crate::format::ReportFormat;
use crate::CabinetBrand;
use crate::ReportError;

pub fn render(bundle: &AuditBundle, format: ReportFormat) -> Result<String, ReportError> {
    render_with_brand(bundle, format, None)
}

/// Renders a report, applying cabinet branding to HTML (including Chromium PDF input).
///
/// # Errors
///
/// Returns [`ReportError::Execution`] if JSON serialization fails.
#[must_use = "traiter les erreurs de rendu"]
pub fn render_with_brand(
    bundle: &AuditBundle,
    format: ReportFormat,
    brand: Option<&CabinetBrand>,
) -> Result<String, ReportError> {
    let navigateur = bundle
        .navigateur_audit
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("navigateur non enregistré");
    match format {
        ReportFormat::Json => {
            let mut json = serde_json::to_value(bundle)
                .map_err(|error| ReportError::execution(error.to_string()))?;
            if let Some(object) = json.as_object_mut() {
                object.insert(
                    "report_properties".into(),
                    serde_json::json!({ "navigateur_audit": navigateur }),
                );
            }
            serde_json::to_string_pretty(&json)
                .map_err(|error| ReportError::execution(error.to_string()))
        }
        ReportFormat::Markdown => Ok(render_markdown(bundle)),
        ReportFormat::Sarif => Ok(render_sarif(bundle, navigateur)),
        ReportFormat::Junit => Ok(render_junit(bundle, navigateur)),
        ReportFormat::Html => Ok(html::generate_html_report_with_brand(bundle, brand)),
    }
}

fn render_markdown(bundle: &AuditBundle) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# RGAA Audit Report: {}", bundle.audit_id);
    let _ = writeln!(out);
    let _ = writeln!(out, "- URL: {}", bundle.url);
    let _ = writeln!(
        out,
        "- Navigateur : {navigateur}",
        navigateur = navigateur_audit(bundle)
    );
    let _ = writeln!(
        out,
        "- Audit type: {} ({} criteria)",
        bundle.config.audit_type.label(),
        bundle.config.audit_type.count()
    );
    if let Some(notice) = bundle.config.audit_type.partial_notice() {
        let _ = writeln!(out, "- Mention : {notice}");
    }
    let _ = writeln!(out, "- Schema: {}", bundle.schema_version);
    let _ = writeln!(
        out,
        "- Pages: {} (completed: {})",
        bundle.summary.total_pages, bundle.summary.completed_pages
    );
    let _ = writeln!(out, "- Findings: {}", bundle.summary.total_findings);
    let _ = writeln!(out);
    let _ = writeln!(out, "## Summary");
    let _ = writeln!(out);
    let _ = writeln!(out, "| Status | Count |");
    let _ = writeln!(out, "| --- | --- |");
    let _ = writeln!(out, "| Pass | {} |", bundle.summary.passed);
    let _ = writeln!(out, "| Fail | {} |", bundle.summary.failed);
    let _ = writeln!(out, "| Needs review | {} |", bundle.summary.needs_review);
    let _ = writeln!(out, "| Errors | {} |", bundle.summary.errors);
    let _ = writeln!(out);

    write_markdown_sources(&mut out, bundle);
    crate::non_conformity::write_markdown_non_conformities(&mut out, bundle);

    let findings = all_findings(bundle);
    if findings.is_empty() {
        let _ = writeln!(out, "No findings.");
        return out;
    }
    let _ = writeln!(out, "## Findings");
    let _ = writeln!(out);
    for finding in findings {
        let severity = finding.severity.as_deref().unwrap_or("unknown");
        let status = status_str(&finding.status);
        let _ = writeln!(
            out,
            "- **{}** `{}` — {} ({}, {})",
            finding.id, finding.rule, finding.target, severity, status
        );
        if let Some(description) = &finding.description {
            // La preuve d'une sonde cite le balisage du site audité : échappé, il ne
            // s'exécute pas (ni image distante chargée) dans un lecteur Markdown.
            let _ = writeln!(out, "  - {}", escape_xml(description));
        }
        if let Some(remediation) = &finding.remediation {
            let _ = writeln!(out, "  - Remediation: {}", remediation);
        }
    }
    out
}

/// Per-criterion RAG evidence.
///
/// Emitted only for criteria that actually carry citations. A
/// deterministic pass, a manual review and a "not tested" legitimately have
/// none, so listing all 106 here would bury the sourced handful in 100 rows
/// of "—" and make the absence of evidence look like a rendering gap rather
/// than a property of the verdict.
fn write_markdown_sources(out: &mut String, bundle: &AuditBundle) {
    let sourced = crate::sources::sourced_criteria(bundle);
    if sourced.is_empty() {
        return;
    }
    let _ = writeln!(out, "## Sources");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Criteria whose verdict relied on retrieved documents, and what was retrieved."
    );
    let _ = writeln!(out);
    let mut current_page: Option<&str> = None;
    for (page_url, criterion) in sourced {
        if current_page != Some(page_url) {
            let _ = writeln!(out, "### {page_url}");
            let _ = writeln!(out);
            current_page = Some(page_url);
        }
        let title = if criterion.title.is_empty() {
            "—"
        } else {
            criterion.title.as_str()
        };
        let _ = writeln!(
            out,
            "- **{}** {} — {}",
            criterion.criterion_id,
            title,
            status_str(&criterion.status)
        );
        if let Some(line) = crate::sources::sources_line(criterion) {
            let _ = writeln!(out, "  - Sources: {line}");
        }
    }
    let _ = writeln!(out);
}

fn render_sarif(bundle: &AuditBundle, navigateur: &str) -> String {
    let findings = all_findings(bundle);
    let mut rules = Vec::new();
    let mut results = Vec::new();
    let mut seen_rules = std::collections::HashSet::new();

    for finding in findings {
        if seen_rules.insert(finding.rule.clone()) {
            rules.push(serde_json::json!({
                "id": finding.rule,
                "name": finding.rule,
                "shortDescription": { "text": finding.description.clone().unwrap_or_default() },
            }));
        }
        let level = match &finding.status {
            CriterionStatus::Fail => "error",
            CriterionStatus::NeedsReview => "warning",
            CriterionStatus::Error => "error",
            _ => "note",
        };
        results.push(serde_json::json!({
            "ruleId": finding.rule,
            "level": level,
            "message": { "text": finding.description.clone().unwrap_or_else(|| finding.id.clone()) },
            "locations": [{
                "physicalLocation": {
                    "artifactLocation": { "uri": finding.target },
                }
            }],
        }));
    }

    let sarif = serde_json::json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": { "name": "rgaa", "informationUri": "https://rgaa.test", "rules": rules } },
            "results": results,
            "properties": { "navigateur_audit": navigateur },
        }],
    });
    serde_json::to_string_pretty(&sarif).unwrap_or_else(|_| "{}".into())
}

fn render_junit(bundle: &AuditBundle, navigateur: &str) -> String {
    let findings = all_findings(bundle);
    let mut failures = 0usize;
    let mut errors = 0usize;
    let mut cases = String::new();

    for finding in &findings {
        match &finding.status {
            CriterionStatus::Fail | CriterionStatus::NeedsReview => {
                failures += 1;
                let message = finding.description.clone().unwrap_or_default();
                let _ = writeln!(
                    cases,
                    "    <testcase name=\"{}\" classname=\"{}\"><failure message=\"{}\"/></testcase>",
                    escape_xml(&finding.id),
                    escape_xml(&finding.rule),
                    escape_xml(&message),
                );
            }
            CriterionStatus::Error => {
                errors += 1;
                let message = finding.description.clone().unwrap_or_default();
                let _ = writeln!(
                    cases,
                    "    <testcase name=\"{}\" classname=\"{}\"><error message=\"{}\"/></testcase>",
                    escape_xml(&finding.id),
                    escape_xml(&finding.rule),
                    escape_xml(&message),
                );
            }
            _ => {
                let _ = writeln!(
                    cases,
                    "    <testcase name=\"{}\" classname=\"{}\"/>",
                    escape_xml(&finding.id),
                    escape_xml(&finding.rule),
                );
            }
        }
    }

    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites>\n  <testsuite name=\"rgaa\" tests=\"{}\" failures=\"{}\" errors=\"{}\">\n    <properties><property name=\"navigateur_audit\" value=\"{}\"/></properties>\n{}</testsuite>\n</testsuites>\n",
        findings.len(),
        failures,
        errors,
        escape_xml(navigateur),
        cases,
    )
}

fn all_findings(bundle: &AuditBundle) -> Vec<&Finding> {
    bundle
        .findings
        .iter()
        .chain(bundle.pages.iter().flat_map(|page| page.findings.iter()))
        .collect()
}

fn navigateur_audit(bundle: &AuditBundle) -> &str {
    bundle
        .navigateur_audit
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("navigateur non enregistré")
}

fn status_str(status: &CriterionStatus) -> &'static str {
    match status {
        CriterionStatus::Pass => "pass",
        CriterionStatus::Fail => "fail",
        CriterionStatus::NotApplicable => "not_applicable",
        CriterionStatus::Error => "error",
        CriterionStatus::NeedsReview => "needs_review",
        CriterionStatus::NotTested => "not_tested",
    }
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgaa_core::{
        AuditConfig, NonConformity, UserImpact, TRANSVERSE_PAGE_URL, TRANSVERSE_REFERENCE_SOURCE,
    };

    /// The rendered report, not just the helper, presents reviewed impact and
    /// quick win in priority order (ticket #431).
    #[test]
    fn rendered_markdown_contains_prioritized_non_conformities() {
        let mut bundle =
            AuditBundle::new("audit-1", "https://example.test", AuditConfig::default());
        let mut mineur = NonConformity::new("nc-minor", "1.1", "https://example.test", "Mineur");
        mineur
            .record_review(
                UserImpact::Mineur,
                false,
                "auditrice",
                "2026-11-21T10:00:00Z",
            )
            .expect("valid review");
        let mut bloquant =
            NonConformity::new("nc-blocking", "12.9", "https://example.test", "Bloquant");
        bloquant
            .record_review(
                UserImpact::Bloquant,
                true,
                "auditrice",
                "2026-11-21T10:00:00Z",
            )
            .expect("valid review");
        bundle.non_conformities = vec![mineur, bloquant];

        let markdown = render_markdown(&bundle);
        let blocking = markdown.find("nc-blocking").expect("blocking listed");
        let minor = markdown.find("nc-minor").expect("minor listed");
        assert!(blocking < minor);
        assert!(markdown.contains("impact utilisateur : bloquant, quick win : oui"));
    }

    /// A probe's proof quotes the audited site's markup; the Markdown report must not
    /// let a viewer render it (a remote `<img src>` would ping the site on display).
    #[test]
    fn markdown_escapes_markup_in_finding_descriptions() {
        let mut bundle = sample_bundle();
        bundle.findings[0].description =
            Some(r#"preuves : 1.1.1 img <img src="https://evil.test/p.png">"#.into());
        let markdown = render_markdown(&bundle);
        assert!(markdown.contains("&lt;img src=&quot;https://evil.test/p.png&quot;&gt;"));
        assert!(!markdown.contains("<img src="));
    }

    fn sample_bundle() -> AuditBundle {
        let mut bundle =
            AuditBundle::new("audit-1", "https://example.test", AuditConfig::default());
        bundle.summary.total_pages = 1;
        bundle.summary.completed_pages = 1;
        bundle.summary.total_findings = 1;
        bundle.summary.failed = 1;
        let mut finding = rgaa_core::Finding::new("finding-1");
        finding.rule = "rgaa-1.1".into();
        finding.url = "https://example.test".into();
        finding.target = "#main".into();
        finding.status = CriterionStatus::Fail;
        finding.severity = Some("critical".into());
        finding.description = Some("missing alternative text".into());
        bundle.findings.push(finding);
        bundle
    }

    /// A bundle with one page carrying a sourced criterion (RAG verdict)
    /// and an unsourced one (deterministic verdict).
    fn bundle_with_citations() -> AuditBundle {
        use rgaa_core::{Citation, Classification, PageAudit};

        let sourced = rgaa_core::CriterionResult {
            criterion_id: "1.1".into(),
            title: "Image porteuse d'information".into(),
            classification: Classification::IaAssiste,
            status: CriterionStatus::Fail,
            violations: Vec::new(),
            confidence: None,
            raw_confidence: Some(0.87),
            justification: Some("alternative absente".into()),
            source: "agent".into(),
            citations: vec![
                Citation::referentiel("1.1.1", "2024.1"),
                Citation::crawl(
                    "https://example.test/accueil",
                    "2025-01-01T00:00:00Z",
                    "sha256:abc",
                ),
            ],
            considered_sources: Vec::new(),
            tests: Vec::new(),
            automated_verdict: None,
            verdict_basis: Vec::new(),
            evidence: Vec::new(),
            confidence_calibration_version: None,
            review_required: false,
            review_reason: None,
            verified_status: None,
            review_events: Vec::new(),
        };
        let unsourced = rgaa_core::CriterionResult {
            criterion_id: "8.1".into(),
            title: "Document valide".into(),
            classification: Classification::Deterministe,
            status: CriterionStatus::Pass,
            violations: Vec::new(),
            confidence: None,
            raw_confidence: None,
            justification: None,
            source: "axe-core".into(),
            citations: Vec::new(),
            considered_sources: Vec::new(),
            tests: Vec::new(),
            automated_verdict: None,
            verdict_basis: Vec::new(),
            evidence: Vec::new(),
            confidence_calibration_version: None,
            review_required: false,
            review_reason: None,
            verified_status: None,
            review_events: Vec::new(),
        };

        let mut bundle =
            AuditBundle::new("audit-cit", "https://example.test", AuditConfig::default());
        bundle.pages.push(PageAudit {
            page_id: "page-1".into(),
            url: "https://example.test/accueil".into(),
            title: Some("Accueil".into()),
            criteria: vec![sourced, unsourced],
            findings: Vec::new(),
            errors: Vec::new(),
            completed: true,
            duration_ms: 10,
        });
        bundle
    }

    /// The citations field has existed since the dual-router work and the
    /// evaluator populates it, but no renderer read it — a sourced verdict
    /// reached the reader looking exactly like an unsourced one.
    #[test]
    fn markdown_renders_the_sources_behind_a_rag_verdict() {
        let output = render(&bundle_with_citations(), ReportFormat::Markdown).expect("markdown");
        assert!(output.contains("## Sources"), "{output}");
        assert!(
            output.contains("1.1.1"),
            "référentiel test id missing: {output}"
        );
        assert!(
            output.contains("2024.1"),
            "référentiel version missing — a verdict is only valid against the version it was checked against: {output}"
        );
        assert!(
            output.contains("sha256:abc"),
            "evidence hash missing — the crawl index is purged, the hash is what survives: {output}"
        );
    }

    /// An unsourced verdict must not be padded with a fabricated source.
    #[test]
    fn markdown_sources_section_omits_unsourced_criteria() {
        let output = render(&bundle_with_citations(), ReportFormat::Markdown).expect("markdown");
        let sources = output
            .split("## Sources")
            .nth(1)
            .expect("sources section")
            .split("## Findings")
            .next()
            .unwrap_or("");
        assert!(sources.contains("1.1"), "{sources}");
        assert!(
            !sources.contains("Document valide"),
            "deterministic pass leaked into Sources: {sources}"
        );
    }

    /// No citations anywhere means no section at all, rather than an empty
    /// heading that reads as missing evidence.
    #[test]
    fn markdown_omits_the_sources_section_when_nothing_is_sourced() {
        let output = render(&sample_bundle(), ReportFormat::Markdown).expect("markdown");
        assert!(!output.contains("## Sources"), "{output}");
    }

    #[test]
    fn html_criteria_table_carries_an_assessment_column() {
        let output = render(&bundle_with_citations(), ReportFormat::Html).expect("html");
        assert!(
            output.contains("<th scope=\"col\">Évaluation et preuves</th>"),
            "{output}"
        );
        assert!(output.contains("2024.1"), "{output}");
        assert!(output.contains("sha256:abc"), "{output}");
    }

    #[test]
    fn branding_is_escaped_and_default_html_route_is_unchanged() {
        let bundle = bundle_with_citations();
        let expected = html::generate_html_report(&bundle);
        assert_eq!(render(&bundle, ReportFormat::Html).expect("html"), expected);
        let brand = CabinetBrand::new("<script>alert(1)</script>", None, "#123456", "#234567")
            .expect("marque valide");
        let output =
            render_with_brand(&bundle, ReportFormat::Html, Some(&brand)).expect("html marqué");
        assert!(output.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!output.contains("<script>alert(1)</script>"));
        assert!(output.contains("linear-gradient(135deg, #123456, #234567)"));
    }

    /// F-VEI-3 / NF-7: every text colour of the template meets RGAA 3.2.
    #[test]
    fn le_gabarit_html_respecte_les_contrastes_rgaa() {
        let mut bundle = bundle_with_citations();
        bundle.findings.push(rgaa_core::Finding::new("f-1"));
        let brand = CabinetBrand::new("Agence", None, "#123456", "#234567").expect("marque valide");
        let output =
            render_with_brand(&bundle, ReportFormat::Html, Some(&brand)).expect("html marqué");
        let hex = |value: &str| match value.trim() {
            "white" => "#FFFFFF".to_string(),
            v if v.len() == 4 => v[1..].chars().fold("#".into(), |s, c| format!("{s}{c}{c}")),
            v => v.to_string(),
        };
        let mut checked = 0;
        let styles = output.split("<style>").skip(1);
        for rule in styles.flat_map(|s| s.split("</style>").next().unwrap_or("").split('}')) {
            let Some((selector, declarations)) = rule.split_once('{') else {
                continue;
            };
            let property = |name: &str| {
                declarations
                    .split(';')
                    .filter_map(|d| d.split_once(':'))
                    .find(|(key, _)| key.trim() == name)
                    .map(|(_, value)| value.trim())
            };
            let Some(color) = property("color").map(hex) else {
                continue;
            };
            let backgrounds: Vec<String> = match property("background") {
                Some(value) => value
                    .split([' ', ',', '(', ')'])
                    .filter(|part| part.starts_with('#') || *part == "white")
                    .map(hex)
                    .collect(),
                None => vec!["#FFFFFF".into(), "#f5f5f5".into()],
            };
            for background in backgrounds {
                let ratio = crate::brand::contrast_ratio(&color, &background);
                assert!(
                    ratio >= 4.5,
                    "{} : {color} sur {background} = {ratio:.2}",
                    selector.trim()
                );
                checked += 1;
            }
        }
        assert!(checked > 20, "règles CSS non lues : {checked}");
        assert!(!output.contains("Holo-RGAA"), "marque blanche");
        assert!(output.contains("print-color-adjust: exact"));
        assert!(output.contains("<main>") && output.contains("</main>"));
        assert!(
            !output.contains("<h3"),
            "saut de niveau de titre (RGAA 9.1)"
        );
        assert!(!output.contains("<th>"), "en-tête sans portée (RGAA 5.7)");
    }

    /// F-CTL-1: the brand adds identity and colours, never a claim.
    #[test]
    fn la_marque_n_ajoute_aucune_affirmation_au_rapport() {
        let bundle = bundle_with_citations();
        let brand = CabinetBrand::new("Agence", None, "#123456", "#234567").expect("marque valide");
        let body = |html: String| html.split("<footer>").next().unwrap_or("").to_string();
        let branded = body(
            render_with_brand(&bundle, ReportFormat::Html, Some(&brand)).expect("html marqué"),
        )
        .replace(&format!("\n{}", brand.style_html()), "")
        .replace(&format!("\n<p>{}</p>", brand.identity_html()), "");
        assert_eq!(
            branded,
            body(render(&bundle, ReportFormat::Html).expect("html"))
        );
    }

    /// Needs a Chromium: `RGAA_CHROMIUM=<bin> cargo nextest run -p rgaa-report
    /// --run-ignored ignored-only` (run by CI).
    #[test]
    #[ignore = "needs RGAA_CHROMIUM"]
    fn pdf_marque_blanche_est_accessible_et_refuse_une_palette_sous_contraste() {
        let chromium = std::env::var("RGAA_CHROMIUM").expect("RGAA_CHROMIUM");
        let dir = std::env::temp_dir().join(format!("pdf-marque-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dossier");
        image::DynamicImage::new_rgb8(64, 64)
            .save(dir.join("logo.png"))
            .expect("PNG");
        let brand = CabinetBrand::new(
            "Agence Exemple",
            Some((
                crate::BrandLogo::Path(dir.join("logo.png")),
                "Logo Agence Exemple".into(),
            )),
            "#123456",
            "#234567",
        )
        .expect("marque valide");
        let (html, pdf) = (dir.join("rapport.html"), dir.join("rapport.pdf"));
        std::fs::write(
            &html,
            render_with_brand(&bundle_with_citations(), ReportFormat::Html, Some(&brand))
                .expect("html marqué"),
        )
        .expect("html écrit");
        crate::pdf::print_to_pdf_chromium(&chromium, &html, &pdf).expect("PDF");
        let bytes = std::fs::read(&pdf).expect("PDF écrit");
        let text = String::from_utf8_lossy(&bytes);
        for marker in [
            "/StructTreeRoot",
            "/Lang (fr)",
            "/Title",
            "/Alt (Logo Agence Exemple)",
        ] {
            assert!(text.contains(marker), "{marker} absent du PDF");
        }

        // Chromium's tagged-PDF structure is the actual deliverable contract:
        // the semantic tree must precede the page content and expose the logo
        // alternative, rather than merely containing four HTML markers.
        assert!(
            CabinetBrand::new("Agence", None, "#FFFFFF", "#234567").is_err(),
            "une couleur de marque sous 4,5:1 doit être refusée"
        );

        // The extracted text is the reader order users of assistive technology
        // receive from this PDF. Keep the high-level report sequence stable.
        let extracted = std::process::Command::new("pdftotext")
            .arg(&pdf)
            .arg("-")
            .output()
            .expect("pdftotext requis pour vérifier l'ordre de lecture du PDF");
        assert!(extracted.status.success(), "pdftotext a échoué");
        let extracted = String::from_utf8_lossy(&extracted.stdout);
        // `.card h2` is `text-transform: uppercase`, so Chrome prints the
        // summary heading as « CONFORMITÉ VÉRIFIÉE »: compare without case.
        let extracted = extracted
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let report = extracted.find("rgaa audit report").expect("titre extrait");
        let summary = extracted
            .find("conformité vérifiée")
            .expect("résumé extrait");
        assert!(report < summary, "le titre doit précéder le résumé");
        std::fs::remove_dir_all(dir).ok();
    }

    /// Ticket #429: the criteria table has an explicit transverse column,
    /// like Ara's CSV grid. The transverses page owns the finding; a page of
    /// the sample only points at it instead of repeating a decision.
    #[test]
    fn html_criteria_table_exposes_the_transverse_column() {
        let mut bundle = bundle_with_citations();
        let output = render(&bundle, ReportFormat::Html).expect("html");
        assert!(
            output.contains("<th scope=\"col\">Éléments transverses</th>"),
            "{output}"
        );
        assert!(
            output.contains("—"),
            "a normal page has no transverse finding"
        );

        bundle.pages[0].url = TRANSVERSE_PAGE_URL.into();
        let output = render(&bundle, ReportFormat::Html).expect("html");
        assert!(output.contains("Page transverses"), "{output}");

        bundle.pages[0].url = "https://example.test/accueil".into();
        bundle.pages[0].criteria[0].source = TRANSVERSE_REFERENCE_SOURCE.into();
        let output = render(&bundle, ReportFormat::Html).expect("html");
        assert!(output.contains("Voir page transverses"), "{output}");
    }

    /// Every criteria row must have as many cells as that table's header has
    /// columns. Adding a column to the header and not the rows (or the
    /// reverse) shifts every value one cell left and is invisible in a diff:
    /// the table still renders, it just attributes each criterion's detail
    /// to the wrong column.
    #[test]
    fn html_criteria_rows_match_the_header_width() {
        let output = render(&bundle_with_citations(), ReportFormat::Html).expect("html");

        // Anchor on the criteria table specifically — the report also
        // renders a findings table with a different width.
        let table = output
            .split("Détail complet des critères")
            .nth(1)
            .expect("criteria table");
        let header = table.split("<tbody>").next().expect("criteria thead");
        let columns = header.matches("<th scope=\"col\">").count();
        assert_eq!(columns, 9, "criteria header is {columns} columns wide");

        let body = table
            .split("<tbody>")
            .nth(1)
            .expect("criteria tbody")
            .split("</tbody>")
            .next()
            .expect("tbody close");
        let rows = body.matches("<tr>").count();
        let cells = body.matches("<td>").count();
        assert_eq!(rows, 106, "the table promises all 106 criteria, got {rows}");
        assert_eq!(
            cells,
            rows * columns,
            "{cells} cells across {rows} rows is not {columns} per row"
        );
    }

    #[test]
    fn json_round_trips_the_bundle() {
        let bundle = sample_bundle();
        let output = render(&bundle, ReportFormat::Json).expect("json");
        let decoded: AuditBundle = serde_json::from_str(&output).expect("valid bundle");
        assert_eq!(decoded.audit_id, "audit-1");
    }

    /// #428: a partial audit's report states its scope instead of implying a
    /// full 106-criterion conformance claim.
    #[test]
    fn reports_name_the_audit_type() {
        use rgaa_core::AuditType;

        for (scope, label, count) in [
            (AuditType::Rapide, "Audit rapide", 25),
            (AuditType::Complementaire, "Audit complémentaire", 50),
        ] {
            let mut bundle = sample_bundle();
            bundle.config.audit_type = scope;
            let markdown = render_markdown(&bundle);
            assert!(
                markdown.contains(&format!("- Audit type: {label} ({count} criteria)")),
                "{markdown}"
            );
            assert!(
                markdown
                    .contains("- Mention : audit partiel, ne vaut pas déclaration de conformité"),
                "{markdown}"
            );

            let html = html::generate_html_report(&bundle);
            assert!(
                html.contains(&format!("{label} ({count} critères)")),
                "{html}"
            );
            assert!(
                html.contains("audit partiel, ne vaut pas déclaration de conformité"),
                "{html}"
            );
        }
    }

    #[test]
    fn markdown_groups_and_lists_findings() {
        let output = render(&sample_bundle(), ReportFormat::Markdown).expect("markdown");
        assert!(output.contains("# RGAA Audit Report: audit-1"));
        assert!(output.contains("finding-1"));
        assert!(output.contains("critical"));
    }

    #[test]
    fn sarif_has_rules_and_results() {
        let output = render(&sample_bundle(), ReportFormat::Sarif).expect("sarif");
        let value: serde_json::Value = serde_json::from_str(&output).expect("valid sarif json");
        assert_eq!(value["version"], "2.1.0");
        assert_eq!(value["runs"][0]["results"][0]["level"], "error");
    }

    #[test]
    fn junit_is_valid_xml_shape() {
        let output = render(&sample_bundle(), ReportFormat::Junit).expect("junit");
        assert!(output.contains("<testsuite name=\"rgaa\""));
        assert!(output.contains("<failure"));
        assert!(output.contains("tests=\"1\""));
    }

    #[test]
    fn every_report_names_the_verified_engine_or_marks_it_unregistered() {
        let formats = [
            ReportFormat::Json,
            ReportFormat::Markdown,
            ReportFormat::Sarif,
            ReportFormat::Junit,
            ReportFormat::Html,
        ];
        let mut bundle = sample_bundle();
        bundle.navigateur_audit = Some("obscura 0.2.4".into());
        for format in formats {
            let output = render(&bundle, format).expect("report");
            assert!(output.contains("obscura 0.2.4"), "{format:?}: {output}");
        }

        let mut legacy: serde_json::Value =
            serde_json::to_value(sample_bundle()).expect("bundle JSON");
        legacy
            .as_object_mut()
            .expect("bundle object")
            .remove("navigateur_audit");
        let legacy: AuditBundle = serde_json::from_value(legacy).expect("legacy bundle");
        for format in formats {
            let output = render(&legacy, format).expect("legacy report");
            assert!(
                output.contains("navigateur non enregistré"),
                "{format:?}: {output}"
            );
        }
    }
}
