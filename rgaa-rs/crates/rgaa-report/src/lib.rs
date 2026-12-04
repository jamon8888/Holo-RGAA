//! Single source of truth for accessibility compliance computation.
//!
//! Every caller (orchestrator, CLI, TUI) must go through this crate so one
//! audit always yields the same figures. Computation is parameterized by
//! [`Referentiel`]: one constant per national framework, no duplication.

use std::collections::HashMap;

use rgaa_core::catalog::Automatable;
use rgaa_core::{
    ConformityStatus, CriterionResult, CriterionStatus, PageResult, RgaaCatalog, RgaaCriteria,
};

pub mod brand;
pub mod declaration;
pub mod depot;
pub mod format;
pub mod gouvernance;
pub mod grille;
pub mod guard;
pub mod non_conformity;
pub mod packs;
pub mod pdf;
#[cfg(feature = "pdf-native")]
pub mod pdf_native;
pub mod reouverture;
pub mod report;
pub mod sources;
pub mod ue;

pub use brand::{BrandLogo, CabinetBrand};
pub use declaration::{
    environnements_depuis_preuves, environnements_en_texte, environnements_utilises,
    environnements_utilises_avec_preuves, refuse_partial_declaration, render_declaration_fr,
    render_declaration_fr_with_brand, DeclarationFrInput, NcEntry, TestEnvironment,
};
pub use depot::url_canonique;
pub use format::ReportFormat;
pub use gouvernance::{autoriser_generation, OverrideGouvernance, PackVersion, PEREMPTION_JOURS};
pub use grille::render_grille_csv;
pub use guard::{
    schema_export_pack, validate_export, Conservation, Contact, ContenuNonSoumis, Derogation,
    ExportPack, PageEchantillon, PresomptionConformite, ECHANTILLON_MIN,
};
pub use packs::{mention_fr, pack, PackPays, Pays};
pub use report::{render, render_with_brand};
pub use sources::{format_citation, sourced_criteria, sources_line};
pub use ue::{render_declaration_ue, DeclarationUeInput};

/// Errors from report generation.
#[derive(Debug, thiserror::Error)]
pub enum ReportError {
    /// Invalid payload or guardrail refusal.
    #[error("{0}")]
    InvalidInput(String),
    /// Rendering failed (serialization, IO shape).
    #[error("{0}")]
    Execution(String),
    /// Logo filesystem error, with the original IO error preserved.
    #[error("lecture du logo {path:?} : {source}")]
    LogoIo {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl ReportError {
    /// Creates an invalid input error.
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::InvalidInput(message.into())
    }

    /// Creates an execution error.
    pub fn execution(message: impl Into<String>) -> Self {
        Self::Execution(message.into())
    }
}

/// A national reference framework: thresholds and aggregation rules.
///
/// `retrograde_si_non_teste` encodes the French rule that any strictly
/// untested criterion (`NotTested`, not `NeedsReview`) drops a French audit
/// to non-compliant. No other framework funds that rule, so it stays off
/// everywhere else and untested criteria only raise [`SiteMetrics::audit_incomplet`].
#[derive(Debug, Clone, Copy)]
pub struct Referentiel {
    /// Stable id, e.g. `"rgaa-4.1.2"`.
    pub id: &'static str,
    /// Rate reaching full compliance.
    pub seuil_total: f64,
    /// Rate reaching partial compliance.
    pub seuil_partiel: f64,
    /// French-only downgrade on untested criteria.
    pub retrograde_si_non_teste: bool,
    /// False outside France: the rate stays informative and the legal
    /// status is set by the reviewer, never computed.
    pub taux_juridique: bool,
}

/// RGAA 4.1.2: official rate `C / (C + NC)`, thresholds 100 / 50.
pub const RGAA_41: Referentiel = Referentiel {
    id: "rgaa-4.1.2",
    seuil_total: 100.0,
    seuil_partiel: 50.0,
    retrograde_si_non_teste: true,
    taux_juridique: true,
};

/// UE 2018/1523 qualitative model: no computed status, reviewer sets it.
pub const UE_QUALITATIF: Referentiel = Referentiel {
    id: "ue-2018-1523",
    seuil_total: 100.0,
    seuil_partiel: 50.0,
    retrograde_si_non_teste: false,
    taux_juridique: false,
};

/// Site-wide metrics for one [`Referentiel`].
#[derive(Debug, Clone, PartialEq)]
pub struct SiteMetrics {
    /// Official global rate `C / (C + NC)`, NA/NT excluded.
    pub taux_global: f64,
    /// Deprecated compatibility measure: share of automatable criteria
    /// validated under the historical rule. It is not one of the three new metrics.
    pub coverage_percent: f64,
    /// Page-criterion slots containing an automatic verdict / expected slots.
    pub automatic_verdict_coverage_percent: f64,
    /// Test slots backed by non-model evidence / expected test slots.
    pub test_evidence_coverage_percent: f64,
    /// Verified Pass / (verified Pass + verified Fail).
    pub verified_compliance_percent: f64,
    /// Legal status words of the framework (`"totale"`, `"partielle"`, `"non conforme"`).
    pub etat_conformite: String,
    /// Applicable criteria fully passing on every page.
    pub conformes: usize,
    /// Applicable criteria failing on at least one page.
    pub non_conformes: usize,
    /// Criteria not applicable everywhere.
    pub non_applicables: usize,
    /// Criteria untested or still awaiting review.
    pub non_testes: usize,
    /// True when at least one criterion was never tested.
    pub audit_incomplet: bool,
}

/// Counts and percentages that keep predictions, test evidence, and verified
/// compliance separate. Percentages are calculated only after integer counts
/// have been aggregated across every page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AuditMetrics {
    pub expected_criterion_pages: usize,
    pub automatic_verdicts: usize,
    pub automatic_verdict_coverage_percent: f64,
    pub expected_tests: usize,
    pub tests_with_non_model_evidence: usize,
    pub test_evidence_coverage_percent: f64,
    pub verified_compliance_percent: f64,
}

/// Compute site metrics from page-level results.
///
/// Automatic coverage uses 106 slots per page; evidence coverage uses the
/// catalog's 258 test slots per page. Duplicate or unknown criterion/test keys
/// cannot inflate either numerator.
#[must_use]
pub fn compute_audit_metrics(pages: &[PageResult]) -> AuditMetrics {
    use std::collections::HashSet;

    let criteria_per_page = RgaaCriteria::count();
    let tests_per_page = RgaaCatalog::all_test_keys().len();
    let transverse_page = pages
        .iter()
        .find(|page| page.url == rgaa_core::TRANSVERSE_PAGE_URL);
    let real_pages: Vec<_> = pages
        .iter()
        .filter(|page| page.url != rgaa_core::TRANSVERSE_PAGE_URL)
        .collect();
    let expected_criterion_pages = real_pages.len() * criteria_per_page;
    let expected_tests = real_pages.len() * tests_per_page;
    let known_tests: HashSet<(String, String)> = RgaaCatalog::all_test_keys().into_iter().collect();
    let transverse_criteria: HashMap<_, _> = transverse_page.map_or_else(HashMap::new, |page| {
        page.criteria
            .iter()
            .map(|criterion| (criterion.criterion_id.as_str(), criterion))
            .collect()
    });
    let mut automatic_slots = HashSet::new();
    let mut evidence_slots = HashSet::new();
    let mut site_statuses: HashMap<&str, Vec<Option<CriterionStatus>>> = HashMap::new();
    for criterion in RgaaCriteria::all() {
        site_statuses.insert(criterion.id, Vec::with_capacity(real_pages.len()));
    }

    for (page_index, page) in real_pages.iter().enumerate() {
        let mut seen_criteria = HashSet::new();
        let mut first_by_id = HashMap::new();
        let transverse_references: HashSet<_> = page
            .criteria
            .iter()
            .filter(|criterion| criterion.source == rgaa_core::TRANSVERSE_REFERENCE_SOURCE)
            .map(|criterion| criterion.criterion_id.as_str())
            .collect();
        for criterion in &page.criteria {
            let Some(criterion) = (if criterion.source == rgaa_core::TRANSVERSE_REFERENCE_SOURCE {
                transverse_criteria
                    .get(criterion.criterion_id.as_str())
                    .copied()
            } else {
                Some(criterion)
            }) else {
                continue;
            };
            let known_criterion = RgaaCatalog::by_id(&criterion.criterion_id).is_some();
            if known_criterion && seen_criteria.insert(criterion.criterion_id.as_str()) {
                first_by_id.insert(criterion.criterion_id.as_str(), criterion);
                if criterion.automated_verdict.is_some() {
                    automatic_slots.insert((page_index, criterion.criterion_id.as_str()));
                }
            }

            for outcome in &criterion.tests {
                let key = (criterion.criterion_id.clone(), outcome.test_key.clone());
                if known_tests.contains(&key)
                    && !is_model_source(&outcome.source)
                    && outcome
                        .evidence
                        .as_deref()
                        .is_some_and(|e| !e.trim().is_empty())
                {
                    evidence_slots.insert((page_index, key.0, key.1));
                }
            }
        }
        for (criterion_id, statuses) in &mut site_statuses {
            let page_status = first_by_id
                .get(criterion_id)
                .copied()
                .and_then(verified_status_for);
            let transverse_status = transverse_criteria
                .get(*criterion_id)
                .copied()
                .and_then(verified_status_for);
            statuses.push(if transverse_references.contains(criterion_id) {
                transverse_status
            } else if transverse_criteria.contains_key(criterion_id) {
                combine_transverse_status(page_status, transverse_status)
            } else {
                page_status
            });
        }
    }

    let automatic_verdicts = automatic_slots.len().min(expected_criterion_pages);
    let tests_with_non_model_evidence = evidence_slots.len().min(expected_tests);
    let verified = site_verified_counts(&site_statuses, real_pages.len());
    AuditMetrics {
        expected_criterion_pages,
        automatic_verdicts,
        automatic_verdict_coverage_percent: percentage(
            automatic_verdicts,
            expected_criterion_pages,
        ),
        expected_tests,
        tests_with_non_model_evidence,
        test_evidence_coverage_percent: percentage(tests_with_non_model_evidence, expected_tests),
        verified_compliance_percent: percentage(verified.0, verified.0 + verified.1),
    }
}

fn combine_transverse_status(
    page: Option<CriterionStatus>,
    transverse: Option<CriterionStatus>,
) -> Option<CriterionStatus> {
    if page == Some(CriterionStatus::Fail) || transverse == Some(CriterionStatus::Fail) {
        return Some(CriterionStatus::Fail);
    }
    match (page, transverse) {
        (
            Some(CriterionStatus::Pass),
            Some(CriterionStatus::Pass | CriterionStatus::NotApplicable),
        )
        | (Some(CriterionStatus::NotApplicable), Some(CriterionStatus::Pass)) => {
            Some(CriterionStatus::Pass)
        }
        (Some(CriterionStatus::NotApplicable), Some(CriterionStatus::NotApplicable)) => {
            Some(CriterionStatus::NotApplicable)
        }
        _ => None,
    }
}

fn percentage(numerator: usize, denominator: usize) -> f64 {
    if denominator == 0 {
        0.0
    } else {
        100.0 * numerator as f64 / denominator as f64
    }
}

fn is_model_source(source: &str) -> bool {
    let source = source.to_ascii_lowercase();
    source == "agent"
        || source.starts_with("agent-")
        || source == "holo"
        || source == "holo3"
        || source == "myia"
        || source.contains("model")
        || source.contains("estimate")
}

/// Resolve an explicit verified status, the latest human review, or a
/// conclusive legacy non-model status. Model-derived legacy Pass/Fail values
/// are never treated as verified.
#[must_use]
pub fn verified_status_for(criterion: &CriterionResult) -> Option<CriterionStatus> {
    // Older audits carry the decision only in the review history: the last
    // human decision is the verified state, while `automated_verdict` stays
    // untouched on the criterion.
    if let Some(event) = criterion.review_events.last() {
        return (matches!(
            event.status,
            CriterionStatus::Pass | CriterionStatus::Fail | CriterionStatus::NotApplicable
        ) && !event.author.trim().is_empty()
            && !event.reviewed_at.trim().is_empty()
            && !event.reason.trim().is_empty()
            && event
                .evidence
                .iter()
                .chain(&criterion.evidence)
                .any(|evidence| {
                    !evidence.kind.trim().is_empty() && !evidence.hash.trim().is_empty()
                }))
        .then(|| event.status.clone());
    }
    if criterion.classification == rgaa_core::Classification::Manuel || criterion.review_required {
        return None;
    }
    let has_proof = criterion
        .evidence
        .iter()
        .any(|evidence| !evidence.kind.trim().is_empty() && !evidence.hash.trim().is_empty())
        || !criterion.violations.is_empty()
        || criterion.tests.iter().any(|test| {
            !is_model_source(&test.source)
                && test
                    .evidence
                    .as_deref()
                    .is_some_and(|value| !value.trim().is_empty())
        });
    if !has_proof {
        return None;
    }
    if is_model_source(&criterion.source) {
        return None;
    }
    if let Some(status) = &criterion.verified_status {
        return matches!(
            status,
            CriterionStatus::Pass | CriterionStatus::Fail | CriterionStatus::NotApplicable
        )
        .then(|| status.clone());
    }
    matches!(
        criterion.status,
        CriterionStatus::Pass | CriterionStatus::Fail | CriterionStatus::NotApplicable
    )
    .then(|| criterion.status.clone())
}

fn site_verified_counts(
    statuses: &HashMap<&str, Vec<Option<CriterionStatus>>>,
    page_count: usize,
) -> (usize, usize) {
    let mut pass = 0;
    let mut fail = 0;
    for page_statuses in statuses.values() {
        let has_fail = page_statuses
            .iter()
            .flatten()
            .any(|s| *s == CriterionStatus::Fail);
        if has_fail {
            fail += 1;
        } else if page_statuses.len() == page_count
            && page_statuses.iter().all(|status| {
                matches!(
                    status,
                    Some(CriterionStatus::Pass | CriterionStatus::NotApplicable)
                )
            })
            && page_statuses.contains(&Some(CriterionStatus::Pass))
        {
            pass += 1;
        }
    }
    (pass, fail)
}

impl SiteMetrics {
    /// The conformance rate and the coverage it rests on, as one inseparable statement.
    ///
    /// #203 recommendation 4. The two numbers count different things — `taux_global`
    /// counts criteria, because that is the unit RGAA conformance and the *Déclaration
    /// d'accessibilité* are defined in; `coverage_percent` counts validated tests, per
    /// #190's settled denominator — and neither is derivable from the other.
    ///
    /// Publishing the rate alone is what produced the `taux_global: 81.08` claim over a
    /// run where two thirds of the passes could not fail, at a coverage figure of 100 %
    /// that counted 48 criteria nothing could contradict. So a rate with no coverage
    /// beside it is treated here as a defect rather than a formatting choice: any surface
    /// that shows the rate calls this, and gets both or neither.
    #[must_use]
    pub fn conformance_statement(&self) -> String {
        format!(
            "{:.2} % conforme, établi sur {:.2} % de la surface testable",
            self.taux_global, self.coverage_percent
        )
    }

    /// Whether the rate may be presented as a conformance claim at all.
    ///
    /// False when the audit is incomplete: under RGAA 4.1 an incomplete audit is
    /// retrograded regardless of the rate, so the number is a measurement, not a claim.
    ///
    /// `audit_incomplet` alone is not enough, as Sourcery pointed out on #209:
    /// `compute_metrics` raises it for a `NotTested` criterion but not for one awaiting
    /// review, so an audit whose criteria all reduced to `NeedsReview` would have read as
    /// a claim. `non_testes` counts both, which is the honest gate — a criterion nobody
    /// has closed is a criterion nobody has closed, whichever word it carries.
    #[must_use]
    pub fn rate_is_a_conformance_claim(&self) -> bool {
        !self.audit_incomplet && self.non_testes == 0
    }
}

/// Per-page rate: passing over passing plus failing, NA/NT excluded.
/// Entries reduce by `criterion_id` first (same site rule as
/// [`compute_metrics`]; identity on unique ids).
#[must_use]
pub fn compliance_rate(criteria: &[CriterionResult]) -> f64 {
    let mut par_critere: HashMap<&str, Vec<CriterionStatus>> = HashMap::new();
    for criterion in criteria {
        par_critere
            .entry(criterion.criterion_id.as_str())
            .or_default()
            .push(verified_status_for(criterion).unwrap_or(CriterionStatus::NeedsReview));
    }
    let mut pass = 0;
    let mut fail = 0;
    for statuts in par_critere.values() {
        match reduire_statuts(statuts) {
            ConformityStatus::Conforme => pass += 1,
            ConformityStatus::NonConforme => fail += 1,
            ConformityStatus::NonApplicable | ConformityStatus::NonTeste => {}
        }
    }
    if pass + fail > 0 {
        (pass as f64 / (pass + fail) as f64) * 100.0
    } else {
        0.0
    }
}

/// Worst status of one criterion across every page (site rule: a single
/// Fail or Error makes the whole site non-conforming on that criterion).
fn reduire_statuts(statuts: &[CriterionStatus]) -> ConformityStatus {
    if statuts.iter().any(|s| matches!(s, CriterionStatus::Fail)) {
        ConformityStatus::NonConforme
    } else if statuts.iter().all(|s| *s == CriterionStatus::NotApplicable) {
        ConformityStatus::NonApplicable
    } else if statuts.iter().any(|s| {
        matches!(
            s,
            CriterionStatus::NeedsReview | CriterionStatus::NotTested | CriterionStatus::Error
        )
    }) {
        ConformityStatus::NonTeste
    } else {
        ConformityStatus::Conforme
    }
}

/// Whether one criterion's per-page statuses amount to a verdict, which is what
/// `coverage_percent` counts as "executed".
///
/// A `Fail` on any page is a verdict: the criterion is non-conforming for the
/// site whatever the other pages say. Without one, the criterion is decided only
/// when every page is `Pass` or `NotApplicable`. `NeedsReview`, `NotTested` and
/// `Error` are not verdicts: counting them (as this used to for everything but
/// `NotTested`) credited the 45 partially-automatable criteria sent to review in
/// bulk, and criteria whose evaluation failed, as tested.
///
/// The single definition for both the per-page metrics and the site-wide
/// aggregation in the orchestrator, which had disagreed (`any` page tested versus
/// no page untested).
#[must_use]
pub fn is_validated(statuts: &[CriterionStatus]) -> bool {
    statuts.contains(&CriterionStatus::Fail)
        || statuts
            .iter()
            .all(|s| matches!(s, CriterionStatus::Pass | CriterionStatus::NotApplicable))
}

/// Site-wide metrics for `criteria` under `referentiel`.
///
/// Entries are reduced by `criterion_id` first, so concatenating several
/// pages yields the site rule instead of counting pages. A single page with
/// unique ids reduces to itself.
#[must_use]
pub fn compute_metrics(criteria: &[CriterionResult], referentiel: &Referentiel) -> SiteMetrics {
    let mut conformes = 0;
    let mut non_conformes = 0;
    let mut non_applicables = 0;
    let mut non_testes = 0;
    let mut validated_total = 0;
    let mut validated_executed = 0;
    let mut audit_incomplet = criteria.is_empty();
    let mut par_critere_raw: HashMap<&str, Vec<CriterionStatus>> = HashMap::new();
    let mut par_critere_verified: HashMap<&str, Vec<CriterionStatus>> = HashMap::new();

    for criterion in criteria {
        let verified = verified_status_for(criterion);
        if verified.is_none() {
            audit_incomplet = true;
        }
        par_critere_raw
            .entry(criterion.criterion_id.as_str())
            .or_default()
            .push(criterion.status.clone());
        par_critere_verified
            .entry(criterion.criterion_id.as_str())
            .or_default()
            .push(verified.unwrap_or(CriterionStatus::NeedsReview));
    }
    for (id, raw_statuses) in &par_critere_raw {
        let verified_statuses = par_critere_verified
            .get(id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if let Some((_theme, cat)) = RgaaCatalog::by_id(id) {
            if matches!(
                cat.automatable,
                Automatable::FullyAutomatable | Automatable::PartiallyAutomatable
            ) {
                validated_total += 1;
                if is_validated(raw_statuses) {
                    validated_executed += 1;
                }
            }
        }
        match reduire_statuts(verified_statuses) {
            ConformityStatus::Conforme => conformes += 1,
            ConformityStatus::NonConforme => non_conformes += 1,
            ConformityStatus::NonApplicable => non_applicables += 1,
            ConformityStatus::NonTeste => non_testes += 1,
        }
    }

    let taux_global = if conformes + non_conformes > 0 {
        (conformes as f64 / (conformes + non_conformes) as f64) * 100.0
    } else {
        0.0
    };
    let coverage_percent = if validated_total > 0 {
        (validated_executed as f64 / validated_total as f64) * 100.0
    } else {
        0.0
    };
    let one_page = [PageResult {
        url: String::new(),
        title: None,
        criteria: criteria.to_vec(),
        compliance_rate: 0.0,
        crawl_depth: 0,
    }];
    let new_metrics = compute_audit_metrics(&one_page);
    let etat_conformite = if !referentiel.taux_juridique {
        String::new()
    } else if audit_incomplet {
        "incomplet".to_string()
    } else if taux_global >= referentiel.seuil_total {
        "totale".to_string()
    } else if taux_global >= referentiel.seuil_partiel {
        "partielle".to_string()
    } else {
        "non conforme".to_string()
    };

    SiteMetrics {
        taux_global,
        coverage_percent,
        automatic_verdict_coverage_percent: new_metrics.automatic_verdict_coverage_percent,
        test_evidence_coverage_percent: new_metrics.test_evidence_coverage_percent,
        verified_compliance_percent: new_metrics.verified_compliance_percent,
        etat_conformite,
        conformes,
        non_conformes,
        non_applicables,
        non_testes,
        audit_incomplet,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgaa_core::{AutomatedVerdict, Classification, ReviewEvent, TestOutcome};

    fn result(id: &str, status: CriterionStatus) -> CriterionResult {
        CriterionResult {
            criterion_id: id.into(),
            title: "test".into(),
            classification: Classification::Deterministe,
            status: status.clone(),
            violations: Vec::new(),
            confidence: None,
            raw_confidence: None,
            justification: None,
            source: "test".into(),
            citations: Vec::new(),
            considered_sources: vec![],
            tests: vec![],
            automated_verdict: None,
            verdict_basis: Vec::new(),
            evidence: matches!(
                status,
                CriterionStatus::Pass | CriterionStatus::Fail | CriterionStatus::NotApplicable
            )
            .then(|| vec![rgaa_core::EvidenceRef::new("test", "sha256:fixture")])
            .unwrap_or_default(),
            confidence_calibration_version: None,
            review_required: false,
            review_reason: None,
            verified_status: None,
            review_events: Vec::new(),
        }
    }

    fn assessment_page(url: &str) -> PageResult {
        let criteria = RgaaCriteria::all()
            .iter()
            .map(|entry| {
                let mut criterion = result(entry.id, CriterionStatus::NeedsReview);
                criterion.title = entry.title.to_string();
                criterion.classification = entry.classification;
                criterion.source = "agent-estimate".into();
                criterion.automated_verdict = Some(AutomatedVerdict::Pass);
                criterion.review_required = true;
                criterion
            })
            .collect();
        PageResult {
            url: url.into(),
            title: None,
            criteria,
            compliance_rate: 0.0,
            crawl_depth: 0,
        }
    }

    const UE: Referentiel = Referentiel {
        id: "ue-test",
        seuil_total: 100.0,
        seuil_partiel: 50.0,
        retrograde_si_non_teste: false,
        taux_juridique: false,
    };

    #[test]
    fn seuils_fr_100_50() {
        let full = vec![result("1.1", CriterionStatus::Pass)];
        let m = compute_metrics(&full, &RGAA_41);
        assert_eq!(m.taux_global, 100.0);
        assert_eq!(m.etat_conformite, "totale");

        let half = vec![
            result("1.1", CriterionStatus::Pass),
            result("1.2", CriterionStatus::Fail),
        ];
        let m = compute_metrics(&half, &RGAA_41);
        assert_eq!(m.taux_global, 50.0);
        assert_eq!(m.etat_conformite, "partielle");

        let low = vec![result("1.1", CriterionStatus::Fail)];
        let m = compute_metrics(&low, &RGAA_41);
        assert_eq!(m.etat_conformite, "non conforme");
    }

    #[test]
    fn four_pages_count_424_automatic_slots_and_missing_one_prediction() {
        let mut pages = vec![
            assessment_page("https://example.test/1"),
            assessment_page("https://example.test/2"),
            assessment_page("https://example.test/3"),
            assessment_page("https://example.test/4"),
        ];
        pages[3].criteria[105].automated_verdict = None;

        let metrics = compute_audit_metrics(&pages);
        assert_eq!(metrics.expected_criterion_pages, 424);
        assert_eq!(metrics.automatic_verdicts, 423);
        assert_eq!(
            metrics.automatic_verdict_coverage_percent,
            100.0 * 423.0 / 424.0
        );
        assert_eq!(metrics.verified_compliance_percent, 0.0);
    }

    #[test]
    fn test_evidence_uses_page_test_slots_and_excludes_model_rows() {
        let mut first = assessment_page("https://example.test/1");
        let mut second = assessment_page("https://example.test/2");
        let first_criterion = first
            .criteria
            .iter_mut()
            .find(|c| c.criterion_id == "1.1")
            .unwrap();
        first_criterion.tests.push(TestOutcome {
            test_key: "1".into(),
            status: CriterionStatus::Pass,
            source: "axe-core".into(),
            evidence: Some("img#logo has accessible name".into()),
        });
        first_criterion.tests.push(TestOutcome {
            test_key: "1".into(),
            status: CriterionStatus::Pass,
            source: "axe-core".into(),
            evidence: Some("duplicate observation does not add a slot".into()),
        });
        let model_criterion = second
            .criteria
            .iter_mut()
            .find(|c| c.criterion_id == "1.1")
            .unwrap();
        model_criterion.tests.push(TestOutcome {
            test_key: "1".into(),
            status: CriterionStatus::Pass,
            source: "agent-estimate".into(),
            evidence: Some("model-supplied pointer".into()),
        });

        let metrics = compute_audit_metrics(&[first, second]);
        assert_eq!(metrics.expected_tests, 516);
        assert_eq!(metrics.tests_with_non_model_evidence, 1);
        assert_eq!(metrics.test_evidence_coverage_percent, 100.0 / 516.0);
    }

    #[test]
    fn transverse_decision_supplies_the_origin_reference_slots() {
        let mut first = assessment_page("https://example.test/1");
        let mut second = assessment_page("https://example.test/2");
        let mut transverse = assessment_page(rgaa_core::TRANSVERSE_PAGE_URL);
        for page in [&mut first, &mut second] {
            let reference = page
                .criteria
                .iter_mut()
                .find(|criterion| criterion.criterion_id == "1.1")
                .unwrap();
            reference.status = CriterionStatus::NeedsReview;
            reference.source = rgaa_core::TRANSVERSE_REFERENCE_SOURCE.into();
            reference.automated_verdict = None;
            reference.review_required = false;
        }
        let decision = transverse
            .criteria
            .iter_mut()
            .find(|criterion| criterion.criterion_id == "1.1")
            .unwrap();
        decision.status = CriterionStatus::Pass;
        decision.source = "axe-core".into();
        decision.review_required = false;
        decision.evidence = vec![rgaa_core::EvidenceRef::new("dom", "sha256:transverse")];

        let metrics = compute_audit_metrics(&[first, second, transverse]);
        assert_eq!(metrics.verified_compliance_percent, 100.0);
        assert_eq!(metrics.expected_criterion_pages, 212);
        assert_eq!(metrics.expected_tests, 516);
        assert_eq!(metrics.automatic_verdicts, 212);
    }

    #[test]
    fn sparse_transverse_page_does_not_add_missing_metric_slots() {
        let passing_page = |url: &str| PageResult {
            url: url.into(),
            title: None,
            criteria: RgaaCriteria::all()
                .iter()
                .map(|entry| {
                    let mut criterion = result(entry.id, CriterionStatus::Pass);
                    criterion.classification = entry.classification;
                    criterion.source = "axe-core".into();
                    criterion.automated_verdict = Some(AutomatedVerdict::Pass);
                    criterion.review_required = false;
                    criterion.evidence = vec![rgaa_core::EvidenceRef::new("dom", "sha256:pass")];
                    if criterion.classification == Classification::Manuel {
                        criterion.review_events.push(ReviewEvent {
                            status: CriterionStatus::Pass,
                            author: "auditor".into(),
                            reviewed_at: "2026-12-03T10:00:00Z".into(),
                            reason: "manual criterion reviewed".into(),
                            evidence: vec![rgaa_core::EvidenceRef::new("dom", "sha256:review")],
                        });
                    }
                    criterion
                })
                .collect(),
            compliance_rate: 100.0,
            crawl_depth: 0,
        };
        let mut first = passing_page("https://example.test/1");
        let mut second = passing_page("https://example.test/2");
        for page in [&mut first, &mut second].into_iter().skip(1) {
            let reference = page
                .criteria
                .iter_mut()
                .find(|criterion| criterion.criterion_id == "1.1")
                .unwrap();
            reference.status = CriterionStatus::NeedsReview;
            reference.source = rgaa_core::TRANSVERSE_REFERENCE_SOURCE.into();
            reference.automated_verdict = None;
            reference.review_required = false;
            reference.evidence.clear();
            reference.review_events.clear();
        }
        let mut decision = result("1.1", CriterionStatus::Fail);
        decision.source = "axe-core".into();
        decision.automated_verdict = Some(AutomatedVerdict::Fail);
        decision.review_events.push(ReviewEvent {
            status: CriterionStatus::Fail,
            author: "auditor".into(),
            reviewed_at: "2026-12-03T10:00:00Z".into(),
            reason: "shared header failure confirmed".into(),
            evidence: vec![rgaa_core::EvidenceRef::new("dom", "sha256:header")],
        });
        let transverse = PageResult {
            url: rgaa_core::TRANSVERSE_PAGE_URL.into(),
            title: None,
            criteria: vec![decision],
            compliance_rate: 0.0,
            crawl_depth: 0,
        };

        let metrics = compute_audit_metrics(&[first, second, transverse]);
        assert_eq!(metrics.expected_criterion_pages, 212);
        assert_eq!(metrics.expected_tests, 516);
        assert_eq!(metrics.automatic_verdicts, 212);
        assert!((metrics.verified_compliance_percent - (105.0 / 106.0 * 100.0)).abs() < 0.0001);
    }

    #[test]
    fn transverse_status_combines_with_local_status_using_ara_rules() {
        assert_eq!(
            combine_transverse_status(
                Some(CriterionStatus::Pass),
                Some(CriterionStatus::NotApplicable)
            ),
            Some(CriterionStatus::Pass)
        );
        assert_eq!(
            combine_transverse_status(
                Some(CriterionStatus::NotApplicable),
                Some(CriterionStatus::NotApplicable)
            ),
            Some(CriterionStatus::NotApplicable)
        );
        assert_eq!(
            combine_transverse_status(Some(CriterionStatus::Pass), Some(CriterionStatus::Fail)),
            Some(CriterionStatus::Fail)
        );
        assert_eq!(
            combine_transverse_status(Some(CriterionStatus::Pass), None),
            None
        );
    }

    #[test]
    fn verified_compliance_ignores_legacy_agent_pass_and_includes_human_review() {
        let mut legacy_model = result("1.1", CriterionStatus::Pass);
        legacy_model.source = "agent".into();
        let mut reviewed = result("1.2", CriterionStatus::NeedsReview);
        reviewed.source = "agent-estimate".into();
        reviewed.verified_status = Some(CriterionStatus::Pass);
        reviewed.review_events.push(ReviewEvent {
            status: CriterionStatus::Pass,
            author: "auditor".into(),
            reviewed_at: "2026-11-30T10:00:00Z".into(),
            reason: "checked by hand".into(),
            evidence: vec![rgaa_core::EvidenceRef::new("dom", "sha256:reviewed")],
        });
        let mut legacy_deterministic = result("1.3", CriterionStatus::Pass);
        legacy_deterministic.source = "axe-core".into();
        let mut legacy_failure = result("1.4", CriterionStatus::Fail);
        legacy_failure.source = "gap-fix".into();
        let page = PageResult {
            url: "https://example.test".into(),
            title: None,
            criteria: vec![legacy_model, reviewed, legacy_deterministic, legacy_failure],
            compliance_rate: 0.0,
            crawl_depth: 0,
        };

        let metrics = compute_audit_metrics(&[page]);
        assert!((metrics.verified_compliance_percent - (200.0 / 3.0)).abs() < 0.0001);
        let mut legacy_model = result("1.1", CriterionStatus::Pass);
        legacy_model.source = "agent".into();
        assert_eq!(verified_status_for(&legacy_model), None);
        legacy_model.source = "agent-error".into();
        assert_eq!(verified_status_for(&legacy_model), None);
    }

    /// Audits saved before `verified_status` existed still carry the human
    /// decision in `review_events`; the latest event is the verified state,
    /// and the original automatic verdict is never rewritten by the review.
    #[test]
    fn latest_human_review_is_the_verified_status_of_legacy_audits() {
        let mut criterion = result("1.1", CriterionStatus::NeedsReview);
        criterion.source = "agent-estimate".into();
        criterion.automated_verdict = Some(AutomatedVerdict::Fail);
        criterion.review_events.push(ReviewEvent {
            status: CriterionStatus::Pass,
            author: "auditor".into(),
            reviewed_at: "2026-11-30T09:00:00Z".into(),
            reason: "alternative checked by hand".into(),
            evidence: vec![rgaa_core::EvidenceRef::new("dom", "sha256:first")],
        });
        assert_eq!(verified_status_for(&criterion), Some(CriterionStatus::Pass));

        criterion.review_events.push(ReviewEvent {
            status: CriterionStatus::Fail,
            author: "auditor".into(),
            reviewed_at: "2026-11-30T10:00:00Z".into(),
            reason: "alternative is not relevant".into(),
            evidence: vec![rgaa_core::EvidenceRef::new("dom", "sha256:second")],
        });
        assert_eq!(verified_status_for(&criterion), Some(CriterionStatus::Fail));
        assert_eq!(criterion.automated_verdict, Some(AutomatedVerdict::Fail));
    }

    #[test]
    fn unproved_or_invalid_decisions_never_become_verified() {
        let mut criterion = result("1.1", CriterionStatus::Pass);
        criterion.evidence.clear();
        assert_eq!(verified_status_for(&criterion), None);

        criterion.evidence.push(rgaa_core::EvidenceRef::new("", ""));
        assert_eq!(verified_status_for(&criterion), None);

        criterion.evidence = vec![rgaa_core::EvidenceRef::new("dom", "sha256:proof")];
        criterion.source = "agent-estimate".into();
        criterion.verified_status = Some(CriterionStatus::Pass);
        assert_eq!(verified_status_for(&criterion), None);

        criterion.review_events.push(ReviewEvent {
            status: CriterionStatus::NeedsReview,
            author: "auditor".into(),
            reviewed_at: "2026-11-30T10:00:00Z".into(),
            reason: "pending".into(),
            evidence: criterion.evidence.clone(),
        });
        assert_eq!(verified_status_for(&criterion), None);
    }

    #[test]
    fn model_test_evidence_cannot_verify_a_non_model_criterion() {
        let mut criterion = result("1.1", CriterionStatus::Pass);
        criterion.evidence.clear();
        criterion.tests.push(TestOutcome {
            test_key: "1".into(),
            status: CriterionStatus::Pass,
            source: "agent-estimate".into(),
            evidence: Some("model-supplied pointer".into()),
        });
        assert_eq!(verified_status_for(&criterion), None);
    }

    #[test]
    fn na_nt_exclus_du_taux() {
        let criteria = vec![
            result("1.1", CriterionStatus::Pass),
            result("1.2", CriterionStatus::NotApplicable),
            result("1.4", CriterionStatus::Pass),
        ];
        let m = compute_metrics(&criteria, &UE);
        assert_eq!(m.taux_global, 100.0);
        assert_eq!(m.conformes, 2);
        assert_eq!(m.non_conformes, 0);
        assert!(!m.audit_incomplet);
    }

    #[test]
    fn nt_retrograde_fr_uniquement() {
        let criteria = vec![
            result("1.1", CriterionStatus::Pass),
            result("1.2", CriterionStatus::NotTested),
        ];
        let fr = compute_metrics(&criteria, &RGAA_41);
        assert_eq!(fr.taux_global, 100.0);
        assert!(fr.audit_incomplet);
        assert_eq!(fr.etat_conformite, "incomplet");

        let ue = compute_metrics(&criteria, &UE);
        assert!(ue.audit_incomplet);
        assert!(ue.etat_conformite.is_empty());
    }

    #[test]
    fn needs_review_ne_retrograde_pas() {
        let criteria = vec![
            result("1.1", CriterionStatus::Pass),
            result("1.2", CriterionStatus::NeedsReview),
        ];
        let m = compute_metrics(&criteria, &RGAA_41);
        assert!(m.audit_incomplet);
        assert_eq!(m.etat_conformite, "incomplet");
    }

    /// #435 : une page en `Error` réduit le critère en `NonTeste`, jamais en
    /// `NonConforme`. Le taux n'est dès lors pas opposable.
    #[test]
    fn erreur_reduit_en_non_teste_jamais_non_conforme() {
        use CriterionStatus::{Error, Fail, Pass};

        // Une erreur d'évaluation n'est pas une non-conformité.
        assert_eq!(reduire_statuts(&[Pass, Error]), ConformityStatus::NonTeste);
        assert_eq!(reduire_statuts(&[Error]), ConformityStatus::NonTeste);
        // Un Fail prouvé l'emporte toujours sur une erreur.
        assert_eq!(
            reduire_statuts(&[Pass, Fail, Error]),
            ConformityStatus::NonConforme
        );

        // Au niveau du rapport : Error + Pass => NonTeste, taux non opposable.
        let criteria = vec![
            result("1.1", CriterionStatus::Pass),
            result("1.2", CriterionStatus::Error),
        ];
        let m = compute_metrics(&criteria, &RGAA_41);
        assert_eq!(m.conformes, 1);
        assert_eq!(m.non_conformes, 0);
        assert_eq!(m.non_testes, 1);
        assert!(!m.rate_is_a_conformance_claim());
    }

    #[test]
    fn vide_vaut_zero_non_conforme() {
        let m = compute_metrics(&[], &RGAA_41);
        assert_eq!(m.taux_global, 0.0);
        assert_eq!(m.coverage_percent, 0.0);
        assert_eq!(m.etat_conformite, "incomplet");
    }

    #[test]
    fn couverture_comptee_sur_automatisables() {
        // 1.1 and 1.2 are partially automatable, 1.4 is not: 2 tracked, 1 run.
        let criteria = vec![
            result("1.1", CriterionStatus::Pass),
            result("1.2", CriterionStatus::NotTested),
            result("1.4", CriterionStatus::Pass),
        ];
        let m = compute_metrics(&criteria, &UE);
        assert!((m.coverage_percent - 50.0).abs() < 0.01);
    }

    /// A criterion that went to review, or whose evaluation errored, has no
    /// verdict, so it must not count as covered. 1.1 and 1.2 are tracked.
    #[test]
    fn review_and_error_are_not_counted_as_covered() {
        for open in [
            CriterionStatus::NeedsReview,
            CriterionStatus::Error,
            CriterionStatus::NotTested,
        ] {
            let criteria = vec![
                result("1.1", CriterionStatus::Pass),
                result("1.2", open.clone()),
            ];
            let m = compute_metrics(&criteria, &UE);
            assert!(
                (m.coverage_percent - 50.0).abs() < 0.01,
                "{open:?} must not be credited as tested, got {}",
                m.coverage_percent
            );
        }
    }

    #[test]
    fn a_verdict_is_a_fail_or_all_pages_pass_or_not_applicable() {
        use CriterionStatus::{Error, Fail, NeedsReview, NotApplicable, NotTested, Pass};
        assert!(is_validated(&[Pass, Pass]));
        assert!(is_validated(&[Pass, NotApplicable]));
        assert!(is_validated(&[NotApplicable]));
        // One failing page decides the criterion for the whole site.
        assert!(is_validated(&[Fail, NotTested]));
        assert!(is_validated(&[Fail, NeedsReview, Error]));
        // No verdict: something is still open on a page.
        assert!(!is_validated(&[Pass, NeedsReview]));
        assert!(!is_validated(&[Pass, NotTested]));
        assert!(!is_validated(&[Pass, Error]));
        assert!(!is_validated(&[NeedsReview]));
    }

    /// #203 recommendation 4: the rate never travels without the coverage it rests on.
    #[test]
    fn the_conformance_statement_carries_both_numbers() {
        let m = SiteMetrics {
            taux_global: 34.285_714_285_714_285,
            coverage_percent: 76.744_186_046_511_63,
            automatic_verdict_coverage_percent: 0.0,
            test_evidence_coverage_percent: 0.0,
            verified_compliance_percent: 0.0,
            etat_conformite: "non conforme".into(),
            conformes: 12,
            non_conformes: 23,
            non_applicables: 30,
            non_testes: 41,
            audit_incomplet: true,
        };

        let statement = m.conformance_statement();
        assert!(statement.contains("34.29"), "{statement}");
        assert!(statement.contains("76.74"), "{statement}");
        assert!(
            statement.contains("surface testable"),
            "the coverage must be named, not just printed: {statement}"
        );
    }

    /// The parisprivate baseline is the case this guards against: 81.08 % presented as a
    /// conformance claim over an audit that had never tested 48 criteria.
    #[test]
    fn an_incomplete_audit_rate_is_not_a_conformance_claim() {
        let mut m = SiteMetrics {
            taux_global: 81.08,
            coverage_percent: 100.0,
            automatic_verdict_coverage_percent: 0.0,
            test_evidence_coverage_percent: 0.0,
            verified_compliance_percent: 0.0,
            etat_conformite: "partielle".into(),
            conformes: 30,
            non_conformes: 7,
            non_applicables: 20,
            non_testes: 49,
            audit_incomplet: true,
        };
        assert!(!m.rate_is_a_conformance_claim());

        m.audit_incomplet = false;
        m.non_testes = 0;
        assert!(m.rate_is_a_conformance_claim());
    }

    /// Sourcery on #209: `compute_metrics` raises `audit_incomplet` for a `NotTested`
    /// criterion but not for one awaiting review, so gating on that field alone let an
    /// all-`NeedsReview` audit read as a conformance claim.
    #[test]
    fn criteria_awaiting_review_are_not_a_conformance_claim_either() {
        let m = SiteMetrics {
            taux_global: 100.0,
            coverage_percent: 100.0,
            automatic_verdict_coverage_percent: 0.0,
            test_evidence_coverage_percent: 0.0,
            verified_compliance_percent: 0.0,
            etat_conformite: "totale".into(),
            conformes: 20,
            non_conformes: 0,
            non_applicables: 10,
            non_testes: 7,
            audit_incomplet: false,
        };
        assert!(
            !m.rate_is_a_conformance_claim(),
            "7 criteria nobody closed is not a 100 % conformance claim"
        );
    }
}
