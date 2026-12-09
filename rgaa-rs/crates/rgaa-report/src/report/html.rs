use std::collections::HashMap;
use std::fmt::Write;

use crate::CabinetBrand;
use rgaa_core::{
    AuditBundle, AuditSummary, AuditType, AutomatedVerdict, CriterionResult, CriterionStatus,
    Finding, PageResult, RgaaCriteria, VerdictBasis, TRANSVERSE_PAGE_URL,
    TRANSVERSE_REFERENCE_SOURCE,
};

pub fn generate_html_report(bundle: &AuditBundle) -> String {
    generate_html_report_with_brand(bundle, None)
}

/// Generates the HTML report with optional validated cabinet branding.
pub fn generate_html_report_with_brand(
    bundle: &AuditBundle,
    brand: Option<&CabinetBrand>,
) -> String {
    let mut html = String::new();
    write_html_header(
        &mut html,
        &bundle.audit_id,
        &bundle.url,
        bundle.config.audit_type,
        bundle
            .navigateur_audit
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("navigateur non enregistré"),
        brand,
    );
    write_html_summary(&mut html, bundle);
    write_html_stats(&mut html, &bundle.summary);
    write_html_findings(&mut html, bundle);
    crate::non_conformity::write_html_non_conformities(&mut html, bundle);
    write_html_all_criteria(&mut html, bundle);
    // White label: the vendor name only signs unbranded reports.
    write_html_footer(&mut html, brand.map_or(" par Holo-RGAA", |_| ""));
    html
}

fn write_html_header(
    html: &mut String,
    audit_id: &str,
    url: &str,
    audit_type: AuditType,
    navigateur: &str,
    brand: Option<&CabinetBrand>,
) {
    let _ = writeln!(
        html,
        r#"<!DOCTYPE html>
<html lang="fr">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>RGAA Audit Report - {}</title>
    <style>
        * {{ margin: 0; padding: 0; box-sizing: border-box; }}
        * {{ -webkit-print-color-adjust: exact; print-color-adjust: exact; }}
        body {{ font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; line-height: 1.6; color: #333; background: #f5f5f5; }}
        .container {{ max-width: 1200px; margin: 0 auto; padding: 2rem; }}
        header {{ background: linear-gradient(135deg, #1a5276, #21618c); color: white; padding: 2rem; border-radius: 8px; margin-bottom: 2rem; }}
        h1 {{ font-size: 1.8rem; margin-bottom: 0.5rem; }}
        .meta {{ font-size: 0.95rem; }}
        .summary {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 1rem; margin-bottom: 2rem; }}
        .card {{ background: white; padding: 1.5rem; border-radius: 8px; box-shadow: 0 2px 4px rgba(0,0,0,0.1); }}
        .card h2 {{ font-size: 0.85rem; text-transform: uppercase; color: #666; margin-bottom: 0.5rem; }}
        .card .value {{ font-size: 2rem; font-weight: bold; }}
        .card .value.pass {{ color: #1e7e34; }}
        .card .value.fail {{ color: #b02a1f; }}
        .card .value.review {{ color: #8a5a00; }}
        .card .value.neutral {{ color: #1f5f8b; }}
        .status-badge {{ display: inline-block; padding: 0.25rem 0.75rem; border-radius: 20px; font-size: 0.85rem; font-weight: 500; }}
        .status-badge.pass {{ background: #d4edda; color: #155724; }}
        .status-badge.fail {{ background: #f8d7da; color: #721c24; }}
        .status-badge.review {{ background: #fff3cd; color: #856404; }}
        .status-badge.na {{ background: #e2e3e5; color: #383d41; }}
        .status-badge.neutral {{ background: #e2e3e5; color: #383d41; }}
        table {{ width: 100%; border-collapse: collapse; background: white; border-radius: 8px; overflow: hidden; box-shadow: 0 2px 4px rgba(0,0,0,0.1); margin-bottom: 2rem; }}
        th {{ background: #34495e; color: white; padding: 1rem; text-align: left; font-weight: 500; }}
        td {{ padding: 1rem; border-bottom: 1px solid #eee; }}
        tr:last-child td {{ border-bottom: none; }}
        tr:hover {{ background: #f8f9fa; }}
        .finding-id {{ font-family: monospace; background: #ecf0f1; padding: 0.2rem 0.5rem; border-radius: 4px; font-size: 0.9rem; }}
        .severity {{ padding: 0.2rem 0.5rem; border-radius: 4px; font-size: 0.8rem; text-transform: uppercase; }}
        .severity.critical {{ background: #b02a1f; color: white; }}
        .severity.serious {{ background: #8a5a00; color: white; }}
        .severity.moderate {{ background: #1f5f8b; color: white; }}
        .severity.minor {{ background: #5f6b6d; color: white; }}
        .no-findings {{ text-align: center; padding: 3rem; color: #1e7e34; font-size: 1.2rem; }}
        .no-findings::before {{ content: "✓ "; font-size: 1.5rem; }}
        footer {{ text-align: center; color: #666; font-size: 0.85rem; margin-top: 2rem; padding-top: 1rem; border-top: 1px solid #ddd; }}
    </style>{}
</head>
<body>
    <div class="container">
        <header>
            <h1>RGAA Audit Report</h1>{}
            <p class="meta">ID: {} | URL: {}</p>
            <p class="meta">Type d'audit : {} ({} critères){}</p>
            <p class="meta">Navigateur : {}</p>
        </header>
        <main>"#,
        escape_html(audit_id),
        brand
            .map(|b| format!("\n{}", b.style_html()))
            .unwrap_or_default(),
        brand
            .map(|b| format!("\n<p>{}</p>", b.identity_html()))
            .unwrap_or_default(),
        escape_html(audit_id),
        escape_html(url),
        audit_type.label(),
        audit_type.count(),
        audit_type
            .partial_notice()
            .map_or_else(String::new, |notice| format!(" — {notice}")),
        escape_html(navigateur)
    );
}

fn write_html_summary(html: &mut String, bundle: &AuditBundle) {
    // An audit with technical errors, or a page that never got to every
    // catalog criterion (padded to NotTested by complete_criteria below),
    // is incomplete — neither should be able to show "Conforme" any more
    // than an outright failed criterion can.
    let catalog_size = RgaaCriteria::all().len();
    let metrics = bundle_metrics(bundle);
    let expected_ids: std::collections::HashSet<&str> = RgaaCriteria::all()
        .iter()
        .map(|criterion| criterion.id)
        .collect();
    let is_complete = !bundle.pages.is_empty()
        && expected_ids.len() == catalog_size
        && bundle.pages.iter().all(|page| {
            page.criteria
                .iter()
                .chain(&bundle.site_criteria)
                .map(|criterion| criterion.criterion_id.as_str())
                .collect::<std::collections::HashSet<_>>()
                .is_superset(&expected_ids)
        });
    let is_conforme = bundle.audit_complete == Some(true)
        && metrics.verified_compliance_percent >= 100.0
        && bundle.summary.errors == 0
        && is_complete;
    let conformity_badge_class = if is_conforme { "pass" } else { "fail" };
    let conformity_text = if is_conforme {
        "Conforme"
    } else {
        "Non Conforme"
    };
    let (audit_completion_class, audit_completion_text) = match bundle.audit_complete {
        Some(true) => ("pass", "Audit automatique complet"),
        Some(false) => ("fail", "Audit automatique incomplet"),
        None => ("neutral", "Complétude non renseignée"),
    };

    let _ = writeln!(
        html,
        r#"        <div class="summary">
            <div class="card">
                <h2>Conformité vérifiée</h2>
                <div class="value {}">{:.1}%</div>
            </div>
            <div class="card">
                <h2>État de Conformité</h2>
                <div class="value"><span class="status-badge {}">{}</span></div>
            </div>
            <div class="card">
                <h2>Couverture des verdicts automatiques</h2>
                <div class="value neutral">{:.1}%</div>
            </div>
            <div class="card">
                <h2>Couverture des tests avec preuve</h2>
                <div class="value neutral">{:.1}%</div>
            </div>
            <div class="card">
                <h2>Pages Auditées</h2>
                <div class="value neutral">{}/{}</div>
            </div>
            <div class="card">
                <h2>État de l’audit automatique</h2>
                <div class="value"><span class="status-badge {}">{}</span></div>
            </div>
        </div>"#,
        conformity_badge_class,
        metrics.verified_compliance_percent,
        conformity_badge_class,
        conformity_text,
        metrics.automatic_verdict_coverage_percent,
        metrics.test_evidence_coverage_percent,
        bundle.summary.completed_pages,
        bundle.summary.total_pages,
        audit_completion_class,
        audit_completion_text
    );
}

fn write_html_stats(html: &mut String, summary: &AuditSummary) {
    let _ = writeln!(
        html,
        r#"        <table>
            <thead>
                <tr>
                    <th scope="col">Statut brut</th>
                    <th scope="col">Nombre</th>
                </tr>
            </thead>
            <tbody>
                <tr>
                    <td><span class="status-badge pass">Pass</span></td>
                    <td><strong class="value pass">{}</strong></td>
                </tr>
                <tr>
                    <td><span class="status-badge fail">Fail</span></td>
                    <td><strong class="value fail">{}</strong></td>
                </tr>
                <tr>
                    <td><span class="status-badge review">Needs Review</span></td>
                    <td><strong class="value review">{}</strong></td>
                </tr>
                <tr>
                    <td><span class="status-badge na">Not Applicable</span></td>
                    <td><strong class="value neutral">{}</strong></td>
                </tr>
                <tr>
                    <td><span class="status-badge na">Errors</span></td>
                    <td><strong class="value fail">{}</strong></td>
                </tr>
            </tbody>
        </table>"#,
        summary.passed, summary.failed, summary.needs_review, summary.na, summary.errors
    );
}

fn write_html_findings(html: &mut String, bundle: &AuditBundle) {
    let findings = all_findings(bundle);

    if findings.is_empty() {
        let _ = writeln!(
            html,
            r#"        <div class="no-findings">Aucun problème détecté</div>"#
        );
        return;
    }

    let _ = writeln!(
        html,
        r#"        <h2 style="margin-bottom: 1rem; color: #2c3e50;">Problèmes Détectés ({})</h2>
        <table>
            <thead>
                <tr>
                    <th scope="col">Critère</th>
                    <th scope="col">Règle</th>
                    <th scope="col">Cible</th>
                    <th scope="col">Sévérité</th>
                    <th scope="col">Description</th>
                </tr>
            </thead>
            <tbody>"#,
        findings.len()
    );

    for finding in findings {
        let severity_class = match finding.severity.as_deref() {
            Some("critical") => "critical",
            Some("serious") => "serious",
            Some("moderate") => "moderate",
            _ => "minor",
        };
        let severity_text = finding.severity.as_deref().unwrap_or("unknown");
        let description = finding.description.as_deref().unwrap_or("N/A");
        let criterion_id = finding.criterion_id.as_ref().map(|id| id.finding_wire_id());

        let _ = writeln!(
            html,
            r#"                <tr>
                    <td><span class="finding-id">{}</span></td>
                    <td>{}</td>
                    <td>{}</td>
                    <td><span class="severity {}">{}</span></td>
                    <td>{}</td>
                </tr>"#,
            criterion_id.as_deref().unwrap_or("N/A"),
            finding.rule,
            escape_html(&finding.target),
            severity_class,
            severity_text,
            escape_html(description)
        );
    }

    let _ = writeln!(
        html,
        r#"            </tbody>
        </table>"#
    );
}

/// Contenu de la colonne « Éléments transverses » (ticket #429).
///
/// La page virtuelle porte l'unique finding ; les pages de l'échantillon
/// renvoient à cette page plutôt que de répéter la preuve et la décision.
fn transverse_cell(page: &rgaa_core::PageAudit, criterion: &CriterionResult) -> &'static str {
    if page.url == TRANSVERSE_PAGE_URL {
        "Page transverses"
    } else if criterion.source == TRANSVERSE_REFERENCE_SOURCE {
        "Voir page transverses"
    } else {
        "—"
    }
}

/// Lists every one of the 106 RGAA criteria for every audited page — pass,
/// fail, needs human review, not applicable, not tested, error — so the
/// report is a complete record, not just aggregate scores.
/// Site-level criteria table (#269): one row per criterion, whatever the page count.
fn write_html_site_criteria(html: &mut String, bundle: &AuditBundle) {
    if bundle.site_criteria.is_empty() {
        return;
    }
    let _ = writeln!(
        html,
        r#"        <h2 style="margin: 2rem 0 1rem; color: #2c3e50;">Critères de niveau site</h2>
        <table>
            <thead>
                <tr><th scope="col">Critère</th><th scope="col">Titre</th><th scope="col">Statut brut</th><th scope="col">Verdict automatique</th><th scope="col">Statut vérifié</th><th scope="col">Détail</th><th scope="col">Évaluation et preuves</th></tr>
            </thead>
            <tbody>"#
    );
    for criterion in &bundle.site_criteria {
        let (badge_class, status_label) = status_badge(&criterion.status);
        let _ = writeln!(
            html,
            r#"                <tr>
                    <td><span class="finding-id">{}</span></td>
                    <td>{}</td>
                    <td><span class="status-badge {}">{}</span></td>
                    <td>{}</td>
                    <td>{}</td>
                    <td>{}</td>
                    <td>{}</td>
                </tr>"#,
            escape_html(&criterion.criterion_id),
            escape_html(&criterion.title),
            badge_class,
            status_label,
            automated_verdict_cell(criterion),
            crate::verified_status_for(criterion)
                .as_ref()
                .map(status_text)
                .unwrap_or("Non vérifié"),
            escape_html(&criterion_detail(criterion)),
            assessment_cell(criterion)
        );
    }
    let _ = writeln!(html, "            </tbody>\n        </table>");
}

fn write_html_all_criteria(html: &mut String, bundle: &AuditBundle) {
    write_html_site_criteria(html, bundle);
    for page in &bundle.pages {
        let _ = writeln!(
            html,
            r#"        <h2 style="margin: 2rem 0 1rem; color: #2c3e50;">Détail complet des critères — {}</h2>
        <table>
            <thead>
                <tr>
                    <th scope="col">Critère</th>
                    <th scope="col">Titre</th>
                    <th scope="col">Classification</th>
                    <th scope="col">Statut brut</th>
                    <th scope="col">Verdict automatique</th>
                    <th scope="col">Statut vérifié</th>
                    <th scope="col">Détail</th>
                    <th scope="col">Évaluation et preuves</th>
                    <th scope="col">Éléments transverses</th>
                </tr>
            </thead>
            <tbody>"#,
            escape_html(&page.url)
        );

        let mut criteria = complete_criteria(&page.criteria, &bundle.site_criteria);
        criteria.sort_by(|a, b| {
            status_rank(&a.status)
                .cmp(&status_rank(&b.status))
                .then_with(|| a.criterion_id.cmp(&b.criterion_id))
        });

        for criterion in &criteria {
            let (badge_class, status_label) = status_badge(&criterion.status);
            let title = if criterion.title.is_empty() {
                "—"
            } else {
                criterion.title.as_str()
            };

            let _ = writeln!(
                html,
                r#"                <tr>
                    <td><span class="finding-id">{}</span></td>
                    <td>{}</td>
                    <td>{}</td>
                    <td><span class="status-badge {}">{}</span></td>
                    <td>{}</td>
                    <td>{}</td>
                    <td>{}</td>
                    <td>{}</td>
                    <td>{}</td>
                </tr>"#,
                escape_html(&criterion.criterion_id),
                escape_html(title),
                classification_label(criterion),
                badge_class,
                status_label,
                automated_verdict_cell(criterion),
                crate::verified_status_for(criterion)
                    .as_ref()
                    .map(status_text)
                    .unwrap_or("Non vérifié"),
                escape_html(&criterion_detail(criterion)),
                assessment_cell(criterion),
                transverse_cell(page, criterion)
            );
        }

        let _ = writeln!(html, "            </tbody>\n        </table>");
    }
}

fn bundle_metrics(bundle: &AuditBundle) -> crate::AuditMetrics {
    let pages: Vec<PageResult> = bundle
        .pages
        .iter()
        .map(|page| PageResult {
            url: page.url.clone(),
            title: page.title.clone(),
            criteria: page.criteria.clone(),
            compliance_rate: 0.0,
            crawl_depth: 0,
        })
        .collect();
    // Site-level criteria (#269) are expected on every page by the metrics.
    crate::compute_audit_metrics(&rgaa_core::pages_with_site_criteria(
        &pages,
        &bundle.site_criteria,
    ))
}

fn automated_verdict_cell(criterion: &CriterionResult) -> String {
    let Some(verdict) = criterion.automated_verdict else {
        return "—".into();
    };
    let label = match verdict {
        AutomatedVerdict::Pass => "Conforme",
        AutomatedVerdict::Fail => "Non conforme",
        AutomatedVerdict::NotApplicable => "Non applicable",
    };
    let is_estimate = criterion
        .verdict_basis
        .contains(&VerdictBasis::ModelEstimate)
        || crate::is_model_source(&criterion.source);
    if is_estimate {
        format!("{} <small>(estimation)</small>", label)
    } else {
        label.into()
    }
}

fn status_text(status: &CriterionStatus) -> &'static str {
    match status {
        CriterionStatus::Pass => "Conforme",
        CriterionStatus::Fail => "Non conforme",
        CriterionStatus::NotApplicable => "Non applicable",
        CriterionStatus::Error => "Erreur",
        CriterionStatus::NeedsReview => "À vérifier",
        CriterionStatus::NotTested => "Non testé",
    }
}

fn assessment_cell(criterion: &CriterionResult) -> String {
    let mut parts = Vec::new();
    if let Some(sources) = crate::sources::sources_line(criterion) {
        parts.push(format!("Sources documentaires : {sources}"));
    }
    if !criterion.verdict_basis.is_empty() {
        let basis = criterion
            .verdict_basis
            .iter()
            .map(|basis| match basis {
                VerdictBasis::Axe => "axe",
                VerdictBasis::Deterministic => "déterministe",
                VerdictBasis::Browser => "navigateur",
                VerdictBasis::ModelEstimate => "estimation IA",
            })
            .collect::<Vec<_>>()
            .join(", ");
        parts.push(format!("Fondement : {basis}"));
    }
    if let Some(confidence) = criterion.raw_confidence {
        parts.push(format!("Confiance brute : {:.0}%", confidence * 100.0));
    }
    if let Some(confidence) = criterion.confidence {
        parts.push(format!("Confiance calibrée : {:.0}%", confidence * 100.0));
    }
    parts.push(format!(
        "Revue humaine requise : {}{}",
        if criterion.review_required {
            "oui"
        } else {
            "non"
        },
        criterion
            .review_reason
            .as_deref()
            .filter(|_| criterion.review_required)
            .map(|reason| format!(" — {reason}"))
            .unwrap_or_default()
    ));
    for evidence in &criterion.evidence {
        let location = evidence.location.as_deref().unwrap_or(&evidence.hash);
        parts.push(format!("Preuve {} : {location}", evidence.kind));
    }
    for outcome in &criterion.tests {
        if let Some(evidence) = outcome
            .evidence
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            parts.push(format!(
                "Test {} — {} : {evidence}",
                outcome.test_key, outcome.source
            ));
        }
    }
    for event in &criterion.review_events {
        parts.push(format!(
            "Revue {} par {} le {} : {} [{}]",
            status_text(&event.status),
            event.author,
            event.reviewed_at,
            event.reason,
            event
                .evidence
                .iter()
                .map(|e| format!("{}:{}", e.kind, e.hash))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if parts.is_empty() {
        parts.push("Aucune preuve ou métadonnée d’évaluation".into());
    }
    escape_html(&parts.join(" ; "))
}

/// Pads `results` against the full RGAA catalog so every one of the 106
/// criteria appears — a page whose audit only returned a subset (a partial
/// or failed run) would otherwise silently hide the criteria it never got
/// to, which is the opposite of what a "Détail complet" table promises.
fn complete_criteria(
    results: &[CriterionResult],
    site_criteria: &[CriterionResult],
) -> Vec<CriterionResult> {
    let mut by_id: HashMap<&str, &CriterionResult> = results
        .iter()
        .map(|c| (c.criterion_id.as_str(), c))
        .collect();

    // Site-level criteria (#269) are reported once in the site section, so a page
    // that no longer carries them must not list them as "missing".
    let site_ids: std::collections::HashSet<&str> = site_criteria
        .iter()
        .map(|criterion| criterion.criterion_id.as_str())
        .collect();
    let mut completed: Vec<CriterionResult> = RgaaCriteria::all()
        .iter()
        .filter(|catalog_entry| {
            !(site_ids.contains(catalog_entry.id)
                && rgaa_core::is_site_level_criterion(catalog_entry.id))
        })
        .map(|catalog_entry| match by_id.remove(catalog_entry.id) {
            Some(existing) => existing.clone(),
            None => CriterionResult {
                criterion_id: catalog_entry.id.to_string(),
                title: catalog_entry.title.clone(),
                classification: catalog_entry.classification,
                status: CriterionStatus::NotTested,
                violations: vec![],
                confidence: None,
                raw_confidence: None,
                justification: Some("Not tested — missing from audit result".into()),
                source: "missing".into(),
                citations: vec![],
                considered_sources: vec![],
                tests: vec![],
                automated_verdict: None,
                verdict_basis: Vec::new(),
                evidence: Vec::new(),
                confidence_calibration_version: None,
                review_required: false,
                review_reason: None,
                verified_status: None,
                review_events: Vec::new(),
            },
        })
        .collect();

    // Anything left in `by_id` has a criterion_id the catalog doesn't
    // recognize — append it rather than silently dropping it, so a stray or
    // legacy id (including one that failed) still shows up in the "Détail
    // complet" table instead of vanishing.
    completed.extend(by_id.into_values().cloned());
    completed
}

/// Sort order within a page's table: problems first, then what still needs a
/// human, then the rest — so a reviewer sees what needs attention first
/// without having to scroll past 100 passing rows.
fn status_rank(status: &CriterionStatus) -> u8 {
    match status {
        CriterionStatus::Fail => 0,
        CriterionStatus::Error => 1,
        CriterionStatus::NeedsReview => 2,
        CriterionStatus::NotTested => 3,
        CriterionStatus::Pass => 4,
        CriterionStatus::NotApplicable => 5,
    }
}

fn status_badge(status: &CriterionStatus) -> (&'static str, &'static str) {
    match status {
        CriterionStatus::Pass => ("pass", "Valide"),
        CriterionStatus::Fail => ("fail", "À corriger"),
        CriterionStatus::NeedsReview => ("review", "Intervention humaine requise"),
        CriterionStatus::NotApplicable => ("na", "Non applicable"),
        CriterionStatus::NotTested => ("na", "Non testé"),
        CriterionStatus::Error => ("fail", "Erreur"),
    }
}

fn classification_label(criterion: &CriterionResult) -> &'static str {
    match criterion.classification {
        rgaa_core::Classification::Deterministe => "Déterministe",
        rgaa_core::Classification::IaAssiste => "IA assistée",
        rgaa_core::Classification::Manuel => "Manuel",
    }
}

/// Best available explanation for a criterion's verdict: the evaluator's own
/// justification when present, else a summary of the violations that were
/// found, else a placeholder for criteria with neither (e.g. a clean pass).
fn criterion_detail(criterion: &CriterionResult) -> String {
    if let Some(justification) = criterion.justification.as_deref().filter(|j| !j.is_empty()) {
        return justification.to_string();
    }
    if !criterion.violations.is_empty() {
        return criterion
            .violations
            .iter()
            .map(|v| {
                format!(
                    "{} ({}, {} élément(s))",
                    v.description, v.impact, v.nodes_affected
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
    }
    "—".to_string()
}

fn write_html_footer(html: &mut String, par: &str) {
    let _ = writeln!(
        html,
        r#"        </main>
        <footer>
            <p>Généré{par} le {}</p>
        </footer>
    </div>
</body>
</html>"#,
        chrono::Utc::now().format("%Y-%m-%d %H:%M UTC")
    );
}

fn all_findings(bundle: &AuditBundle) -> Vec<&Finding> {
    bundle
        .findings
        .iter()
        .chain(bundle.pages.iter().flat_map(|page| page.findings.iter()))
        .filter(|f| f.status == CriterionStatus::Fail || f.status == CriterionStatus::NeedsReview)
        .collect()
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgaa_core::{
        AuditConfig, Classification, EvidenceRef, NonConformity, PageAudit, ReviewEvent,
        TestOutcome, UserImpact, VerdictBasis,
    };

    /// The HTML report exposes the reviewed impact and quick win (ticket #431).
    #[test]
    fn html_report_contains_non_conformity_impact_and_quick_win() {
        let mut bundle =
            AuditBundle::new("audit-1", "https://example.test", AuditConfig::default());
        let mut item = NonConformity::new("nc-1", "12.9", "https://example.test", "Piège clavier");
        item.record_review(
            UserImpact::Bloquant,
            true,
            "auditrice",
            "2026-11-21T10:00:00Z",
        )
        .expect("valid review");
        bundle.non_conformities = vec![item];

        let html = generate_html_report(&bundle);
        assert!(html.contains("<h2>Non-conformités</h2>"));
        assert!(html.contains("bloquant"));
        assert!(html.contains("Piège clavier"));
    }

    fn criterion(id: &str, status: CriterionStatus) -> CriterionResult {
        CriterionResult {
            criterion_id: id.to_string(),
            title: String::new(),
            classification: Classification::Deterministe,
            status,
            violations: vec![],
            confidence: None,
            raw_confidence: None,
            justification: None,
            source: "test".into(),
            citations: vec![],
            considered_sources: vec![],
            tests: vec![],
            automated_verdict: None,
            verdict_basis: Vec::new(),
            evidence: Vec::new(),
            confidence_calibration_version: None,
            review_required: false,
            review_reason: None,
            verified_status: None,
            review_events: Vec::new(),
        }
    }

    fn sample_bundle() -> AuditBundle {
        let mut bundle =
            AuditBundle::new("audit-1", "https://example.test", AuditConfig::default());
        bundle.summary.total_pages = 1;
        bundle.summary.completed_pages = 1;
        bundle.summary.total_findings = 2;
        bundle.summary.passed = 10;
        bundle.summary.failed = 2;
        bundle.summary.needs_review = 1;
        bundle.summary.errors = 0;

        let mut finding = Finding::new("finding-1");
        finding.rule = "image-alt".into();
        finding.criterion_id = Some("1.1".parse().unwrap());
        finding.url = "https://example.test".into();
        finding.target = "#main img".into();
        finding.status = CriterionStatus::Fail;
        finding.severity = Some("critical".into());
        finding.description = Some("Missing alt text".into());
        bundle.findings.push(finding);

        let mut finding2 = Finding::new("finding-2");
        finding2.rule = "color-contrast".into();
        finding2.criterion_id = Some("1.3".parse().unwrap());
        finding2.url = "https://example.test".into();
        finding2.target = "#content".into();
        finding2.status = CriterionStatus::NeedsReview;
        finding2.severity = Some("serious".into());
        finding2.description = Some("Low contrast detected".into());
        bundle.findings.push(finding2);

        bundle
    }

    /// A probe `review` carries its reason in `justification` (#262); the per-page
    /// criteria table must show it so the reader learns why the criterion is open.
    #[test]
    fn needs_review_reason_reaches_the_criteria_table() {
        let mut bundle =
            AuditBundle::new("audit-3", "https://example.test", AuditConfig::default());
        let mut review = criterion("12.9", CriterionStatus::NeedsReview);
        review.justification = Some("gap-fix review: moteur absent: 3 focusable".into());
        bundle.pages.push(PageAudit {
            page_id: "p1".into(),
            url: "https://example.test".into(),
            title: None,
            criteria: vec![review],
            findings: vec![],
            errors: vec![],
            completed: true,
            duration_ms: 0,
        });
        let html = generate_html_report(&bundle);
        assert!(html.contains("moteur absent"));
    }

    #[test]
    fn site_criteria_get_their_own_section_and_leave_the_page_table() {
        let mut bundle = sample_bundle();
        bundle.pages.push(PageAudit {
            page_id: "p1".into(),
            url: "https://example.test/page".into(),
            title: None,
            criteria: vec![],
            findings: vec![],
            errors: vec![],
            completed: false,
            duration_ms: 0,
        });
        let mut site = criterion("12.2", CriterionStatus::NeedsReview);
        site.justification = Some("non évalué au niveau site".into());
        bundle.site_criteria.push(site);
        let html = generate_html_report(&bundle);
        assert!(html.contains("Critères de niveau site"));
        assert!(html.contains("non évalué au niveau site"));
        // 12.2 appears once (site section), not again as "missing" in the page table.
        assert_eq!(html.matches(r#"finding-id">12.2<"#).count(), 1);
    }

    #[test]
    fn site_criteria_render_verified_status_and_evidence() {
        let mut bundle = sample_bundle();
        let mut site = criterion("12.2", CriterionStatus::Fail);
        site.verified_status = Some(CriterionStatus::Fail);
        site.evidence
            .push(rgaa_core::EvidenceRef::new("dom", "sha256:site"));
        bundle.site_criteria.push(site);

        let html = generate_html_report(&bundle);

        assert!(html.contains("Statut vérifié"));
        assert!(html.contains("Preuve dom"));
        assert!(html.contains("sha256:site"));
    }

    #[test]
    fn html_report_contains_audit_id() {
        let bundle = sample_bundle();
        let html = generate_html_report(&bundle);
        assert!(html.contains("audit-1"));
    }

    #[test]
    fn html_report_shows_known_unknown_automatic_completion_state() {
        let mut bundle = sample_bundle();

        bundle.audit_complete = Some(true);
        let complete = generate_html_report(&bundle);
        assert!(complete.contains("Audit automatique complet"));

        bundle.audit_complete = Some(false);
        let incomplete = generate_html_report(&bundle);
        assert!(incomplete.contains("Audit automatique incomplet"));

        bundle.audit_complete = None;
        let unknown = generate_html_report(&bundle);
        assert!(unknown.contains("Complétude non renseignée"));
        assert!(!unknown.contains("Audit automatique complet"));
    }

    #[test]
    fn html_report_contains_findings_count() {
        let bundle = sample_bundle();
        let html = generate_html_report(&bundle);
        assert!(html.contains("Problèmes Détectés (2)"));
    }

    #[test]
    fn html_report_escapes_html_in_description() {
        let mut bundle = sample_bundle();
        bundle.findings[0].description = Some("<script>alert('xss')</script>".into());
        let html = generate_html_report(&bundle);
        assert!(html.contains("&lt;script&gt;"));
        assert!(!html.contains("<script>"));
    }

    #[test]
    fn incomplete_page_is_not_conforme_even_without_failures() {
        let mut bundle =
            AuditBundle::new("audit-2", "https://example.test", AuditConfig::default());
        bundle.summary.failed = 0;
        bundle.summary.errors = 0;
        bundle.pages.push(PageAudit {
            page_id: "page-0".into(),
            url: "https://example.test".into(),
            title: None,
            // Only one of the 106 catalog criteria — an incomplete run.
            criteria: vec![criterion("1.1", CriterionStatus::Pass)],
            findings: vec![],
            errors: vec![],
            completed: true,
            duration_ms: 0,
        });

        let html = generate_html_report(&bundle);
        assert!(html.contains("Non Conforme"));
    }

    #[test]
    fn complete_criteria_preserves_results_outside_the_catalog() {
        let results = vec![criterion("not-a-real-id", CriterionStatus::Fail)];
        let site = vec![criterion("12.2", CriterionStatus::NeedsReview)];
        let completed = complete_criteria(&results, &site);

        // Only site criteria actually present in the site section are omitted from each page.
        assert_eq!(completed.len(), RgaaCriteria::all().len() - 1 + 1);
        assert!(completed
            .iter()
            .any(|c| c.criterion_id == "12.1" && c.status == CriterionStatus::NotTested));
        assert!(!completed.iter().any(|c| c.criterion_id == "12.2"));
        assert!(completed
            .iter()
            .any(|c| c.criterion_id == "not-a-real-id" && c.status == CriterionStatus::Fail));
    }

    #[test]
    fn report_separates_automatic_estimate_from_verified_review_and_shows_metrics() {
        let mut bundle = AuditBundle::new(
            "audit-assessment",
            "https://example.test",
            AuditConfig::default(),
        );
        let mut item = criterion("1.1", CriterionStatus::NeedsReview);
        item.automated_verdict = Some(AutomatedVerdict::Pass);
        item.verdict_basis = vec![VerdictBasis::ModelEstimate];
        item.raw_confidence = Some(0.82);
        item.confidence = Some(0.75);
        item.review_required = true;
        item.review_reason = Some("Vérifier l’équivalence".into());
        item.evidence.push(EvidenceRef::new("dom", "sha256:test"));
        item.verified_status = Some(CriterionStatus::Fail);
        item.review_events.push(ReviewEvent {
            status: CriterionStatus::Fail,
            author: "auditrice".into(),
            reviewed_at: "2026-10-07T12:00:00Z".into(),
            reason: "Alternative incomplète".into(),
            evidence: vec![EvidenceRef::new("dom", "sha256:test")],
        });
        bundle.pages.push(PageAudit {
            page_id: "p1".into(),
            url: "https://example.test".into(),
            title: None,
            criteria: vec![item],
            findings: vec![],
            errors: vec![],
            completed: true,
            duration_ms: 0,
        });

        let html = generate_html_report(&bundle);
        for label in [
            "Couverture des verdicts automatiques",
            "Couverture des tests avec preuve",
            "Conformité vérifiée",
            "Verdict automatique",
            "Statut vérifié",
            "Confiance brute",
            "Confiance calibrée",
            "Revue humaine requise",
            "estimation",
            "Alternative incomplète",
            "sha256:test",
            "auditrice",
        ] {
            assert!(html.contains(label), "missing {label}");
        }
        assert!(!html.contains("<h2>Couverture</h2>"));
    }

    #[test]
    fn automatic_model_estimate_remains_labeled_with_non_model_evidence() {
        let mut item = criterion("1.1", CriterionStatus::NeedsReview);
        item.automated_verdict = Some(AutomatedVerdict::Pass);
        item.verdict_basis = vec![VerdictBasis::ModelEstimate];
        item.tests.push(TestOutcome {
            test_key: "1".into(),
            status: CriterionStatus::Pass,
            source: "axe-core".into(),
            evidence: Some("img#logo has an accessible name".into()),
        });

        let rendered = automated_verdict_cell(&item);
        assert!(rendered.contains("Conforme"));
        assert!(rendered.contains("estimation"));
    }
}
