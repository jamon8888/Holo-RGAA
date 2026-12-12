use crate::{merge, site_comparison, sitemap_links, transverse};
use rgaa_agent::agent::RgaaAgent;
use rgaa_browser_tools::{BrowserSession, ToolContext};
use rgaa_core::catalog::Automatable;
use rgaa_core::na_detection;
use rgaa_core::test_plan::CoverageLevel;
use rgaa_core::types::{is_deterministic_source, TestOutcome, VerdictBasis};
use rgaa_core::{
    is_site_level_criterion, pages_with_site_criteria, AuditDomain, AuditResult, AuditType,
    Classification, CrawlConfig, Criterion, CriterionResult, CriterionStatus, DomainObservation,
    EnginePlan, LlmCoverage, PageResult, PlanEngine, RgaaCatalog, RgaaCriteria,
    SITE_LEVEL_NOT_EVALUATED,
};
use rgaa_holo::PageContext;
use rgaa_rules::{AxeMapper, GapFixRules};
use rgaa_spider::{CrawlSiteArgs, SpiderTool};
use rgaa_storage::Storage;
use rig_core::tool::PortableTool;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tokio::sync::Semaphore;
use tracing::info;

use rgaa_obscura::ObscuraBridge;

/// Notified once per URL as a batch progresses, with that URL and its
/// outcome. Shared across every in-flight audit task, hence `Arc`.
pub type BatchObserver = Arc<dyn Fn(&str, Result<&AuditResult, &str>) + Send + Sync>;

/// At most this many audits run concurrently in this process.
const MAX_CONCURRENT_AUDITS: usize = 8;
static AUDIT_SLOTS: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(MAX_CONCURRENT_AUDITS)));

/// Pipeline stage reported to progress callbacks, in execution order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditPhase {
    Axe,
    GapFix,
    PageContext,
    AgentIaAssiste,
    AgentPartial,
    Merging,
}

impl AuditPhase {
    fn index(self) -> usize {
        match self {
            AuditPhase::Axe => 0,
            AuditPhase::GapFix => 1,
            AuditPhase::PageContext => 2,
            AuditPhase::AgentIaAssiste => 3,
            AuditPhase::AgentPartial => 4,
            AuditPhase::Merging => 5,
        }
    }

    /// Short human-readable label for progress displays.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            AuditPhase::Axe => "Running axe-core checks...",
            AuditPhase::GapFix => "Running gap-fix rules...",
            AuditPhase::PageContext => "Extracting page context...",
            AuditPhase::AgentIaAssiste => "Agentic IA_ASSISTE evaluation...",
            AuditPhase::AgentPartial => "Partially-automatable evaluation...",
            AuditPhase::Merging => "Merging results...",
        }
    }

    /// Fraction complete when this phase starts (6 phases, evenly weighted).
    #[must_use]
    pub fn progress(self) -> f32 {
        self.index() as f32 / 6.0
    }
}

fn partially_automatable_status() -> CriterionStatus {
    CriterionStatus::NeedsReview
}

fn manual_status() -> CriterionStatus {
    CriterionStatus::NeedsReview
}

fn calculate_compliance(criteria: &[CriterionResult]) -> f64 {
    rgaa_report::compliance_rate(criteria)
}

/// Catalog criteria whose automatic estimate or routed test outcome is missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverageError {
    pub missing_criterion_ids: Vec<String>,
}

impl std::fmt::Display for CoverageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "automatic verdict coverage is incomplete for {} criterion(s): {}",
            self.missing_criterion_ids.len(),
            self.missing_criterion_ids.join(", ")
        )
    }
}

impl std::error::Error for CoverageError {}

/// Ensure every catalog criterion owned by an automatic mechanism has a
/// prediction and every *machined* test has an outcome from an allowed source.
///
/// Manual criteria and tests with no mechanism are explicitly routed to human
/// review: the absence of a machine verdict there is a decision, not a gap.
/// A model estimate may close an automatic verdict slot on a partial route,
/// but it remains an estimate — never proof of conformance.
pub fn validate_automatic_verdict_coverage(
    results: &[CriterionResult],
    audit_type: AuditType,
) -> Result<(), CoverageError> {
    validate_automatic_verdict_coverage_with_transverse(results, &[], audit_type)
}

/// Validate a source page while resolving `transverse_reference` rows from the
/// sparse virtual page. A reference without a matching transverse result stays missing.
pub fn validate_automatic_verdict_coverage_with_transverse(
    results: &[CriterionResult],
    transverse_results: &[CriterionResult],
    audit_type: AuditType,
) -> Result<(), CoverageError> {
    let mut by_id = HashMap::with_capacity(results.len());
    let mut duplicate_ids = std::collections::HashSet::new();
    for result in results {
        if by_id.insert(result.criterion_id.as_str(), result).is_some() {
            duplicate_ids.insert(result.criterion_id.as_str());
        }
    }
    let transverse_by_id: HashMap<_, _> = transverse_results
        .iter()
        .map(|result| (result.criterion_id.as_str(), result))
        .collect();

    let mut missing = Vec::new();
    for criterion in RgaaCriteria::all() {
        if !audit_type.contains(criterion.id) {
            continue;
        }
        let id = criterion.id;
        // A human-owned criterion is covered by a human decision; asking for
        // an automatic verdict on it would turn "needs a human" into a defect.
        if criterion.classification == Classification::Manuel
            || EnginePlan::primary(id) == Some(PlanEngine::Human)
        {
            continue;
        }
        let Some(result) = by_id.get(id).copied() else {
            missing.push(id.to_owned());
            continue;
        };
        let result = if result.source == rgaa_core::TRANSVERSE_REFERENCE_SOURCE {
            let Some(transverse) = transverse_by_id.get(id).copied() else {
                missing.push(id.to_owned());
                continue;
            };
            transverse
        } else {
            result
        };
        if result.review_events.last().is_some()
            && rgaa_report::verified_status_for(result).is_some()
        {
            continue;
        }
        let mut complete = !duplicate_ids.contains(id);
        if let Some(test_map) = RgaaCatalog::tests(id) {
            let mut has_complete_route = false;
            let mut has_machine_route = false;
            for test_key in test_map.keys() {
                let Some(route) = EnginePlan::route_test(id, test_key) else {
                    complete = false;
                    continue;
                };
                if !route.has_mechanism() {
                    // Unsupported test: the route itself says "human review".
                    continue;
                }
                has_machine_route = true;
                has_complete_route |= route.coverage == CoverageLevel::Complete;
                let outcome_present = result.tests.iter().any(|outcome| {
                    outcome.test_key == *test_key && outcome_is_allowed(outcome, route.coverage)
                });
                complete &= outcome_present;
            }
            if has_machine_route && result.automated_verdict.is_none() {
                complete = false;
            }
            // A criterion-wide deterministic failure is valid verified
            // evidence, but it does not identify which complete-route test
            // failed. Keep the audit open until a mechanism supplies that key.
            if has_complete_route
                && result.status == CriterionStatus::Fail
                && !result.tests.iter().any(|outcome| {
                    outcome.status == CriterionStatus::Fail
                        && is_deterministic_source(&outcome.source)
                })
            {
                complete = false;
            }
            let site_comparison_failed = (result.source == "site-comparison"
                && result.status == CriterionStatus::Fail)
                || result
                    .justification
                    .as_deref()
                    .is_some_and(|justification| {
                        justification.contains("Site-level comparison returned Fail:")
                    });
            if result.status == CriterionStatus::Fail
                && site_comparison_failed
                && !result.tests.iter().any(|outcome| {
                    outcome.status == CriterionStatus::Fail && outcome.source == "site-comparison"
                })
            {
                complete = false;
            }
        } else {
            complete = false;
        }
        if !complete {
            missing.push(id.to_owned());
        }
    }

    if missing.is_empty() {
        Ok(())
    } else {
        Err(CoverageError {
            missing_criterion_ids: missing,
        })
    }
}

/// Merge page-level candidates, complete the catalog, apply deterministic
/// inapplicability observations, and build the same audited result used by the
/// production page pipeline.
///
/// This is the final page assembly boundary shared by `audit_one` and tests
/// with mocked browser observations. Candidates must already contain outputs
/// from the evaluators that actually ran; missing model estimates remain
/// unresolved and prevent `audit_complete`.
pub fn assemble_page_audit(
    url: String,
    title: Option<String>,
    candidates: impl IntoIterator<Item = (String, CriterionResult)>,
    na_map: &HashMap<&'static str, bool>,
    duration_ms: u64,
    audit_type: AuditType,
) -> AuditResult {
    // Only the criteria in the requested scope are audited. An out-of-scope
    // candidate is evidence produced for a criterion nobody asked about; it
    // must never leak into a partial audit's rate or report.
    let mut all_results = merge::merge_results(
        candidates
            .into_iter()
            .filter(|(id, _)| audit_type.contains(id)),
    );

    // Preserve a row for every in-scope criterion, while keeping silence
    // unresolved rather than turning it into an automatic pass.
    // Use EnginePlan to route each criterion to its correct primary engine.
    for criterion in RgaaCriteria::all() {
        if !audit_type.contains(criterion.id) {
            continue;
        }
        // Manual and partially-automatable criteria keep their NeedsReview row,
        // built by the loop below; the plan must not shadow it with NotTested.
        let partially_automatable = RgaaCatalog::by_id(criterion.id)
            .is_some_and(|(_, cat)| cat.automatable == Automatable::PartiallyAutomatable);
        if criterion.classification == Classification::Manuel || partially_automatable {
            continue;
        }
        let primary_engine = EnginePlan::primary(criterion.id);
        // Criterion owned by axe-core: keep axe-core verdict, mark as routed
        if primary_engine == Some(PlanEngine::AxeCore) {
            all_results
                .entry(criterion.id.to_string())
                .or_insert_with(|| CriterionResult {
                    criterion_id: criterion.id.to_string(),
                    title: criterion.title.to_string(),
                    classification: criterion.classification,
                    status: CriterionStatus::NotTested,
                    violations: vec![],
                    confidence: None,
                    raw_confidence: None,
                    justification: Some("Axe-core route — verdict from axe-core phase".into()),
                    source: "axe-core-plan".into(),
                    citations: vec![],
                    considered_sources: vec![],
                    tests: vec![],
                    automated_verdict: None,
                    verdict_basis: vec![],
                    evidence: Vec::new(),
                    confidence_calibration_version: None,
                    review_required: false,
                    review_reason: None,
                    verified_status: None,
                    review_events: Vec::new(),
                });
            continue;
        }
        // Criterion owned by deterministic: keep deterministic probe verdict
        if primary_engine == Some(PlanEngine::Deterministic) {
            all_results
                .entry(criterion.id.to_string())
                .or_insert_with(|| CriterionResult {
                    criterion_id: criterion.id.to_string(),
                    title: criterion.title.to_string(),
                    classification: criterion.classification,
                    status: CriterionStatus::NotTested,
                    violations: vec![],
                    confidence: None,
                    raw_confidence: None,
                    justification: Some(
                        "Deterministic route — probe verdict to be supplied".into(),
                    ),
                    source: "deterministic-plan".into(),
                    citations: vec![],
                    considered_sources: vec![],
                    tests: vec![],
                    automated_verdict: None,
                    verdict_basis: vec![],
                    evidence: Vec::new(),
                    confidence_calibration_version: None,
                    review_required: false,
                    review_reason: None,
                    verified_status: None,
                    review_events: Vec::new(),
                });
            continue;
        }
        // Criterion owned by Holo: will be evaluated by IA
        if primary_engine == Some(PlanEngine::Holo) {
            all_results
                .entry(criterion.id.to_string())
                .or_insert_with(|| CriterionResult {
                    criterion_id: criterion.id.to_string(),
                    title: criterion.title.to_string(),
                    classification: criterion.classification,
                    status: CriterionStatus::NotTested,
                    violations: vec![],
                    confidence: None,
                    raw_confidence: None,
                    justification: Some("Holo route — IA estimate pending".into()),
                    source: "holo-plan".into(),
                    citations: vec![],
                    considered_sources: vec![],
                    tests: vec![],
                    automated_verdict: None,
                    verdict_basis: vec![],
                    evidence: Vec::new(),
                    confidence_calibration_version: None,
                    review_required: false,
                    review_reason: None,
                    verified_status: None,
                    review_events: Vec::new(),
                });
            continue;
        }
        // Criterion owned by human: manual verification required
        if primary_engine == Some(PlanEngine::Human) {
            all_results
                .entry(criterion.id.to_string())
                .or_insert_with(|| CriterionResult {
                    criterion_id: criterion.id.to_string(),
                    title: criterion.title.to_string(),
                    classification: criterion.classification,
                    status: CriterionStatus::NeedsReview,
                    violations: vec![],
                    confidence: None,
                    raw_confidence: None,
                    justification: Some("Human route — manual review required".into()),
                    source: "human-plan".into(),
                    citations: vec![],
                    considered_sources: vec![],
                    tests: vec![],
                    automated_verdict: None,
                    verdict_basis: vec![],
                    evidence: Vec::new(),
                    confidence_calibration_version: None,
                    review_required: true,
                    review_reason: None,
                    verified_status: None,
                    review_events: Vec::new(),
                });
            continue;
        }
        // Fallback: criterion not in EnginePlan
        all_results
            .entry(criterion.id.to_string())
            .or_insert_with(|| CriterionResult {
                criterion_id: criterion.id.to_string(),
                title: criterion.title.to_string(),
                classification: criterion.classification,
                status: CriterionStatus::NotTested,
                violations: vec![],
                confidence: None,
                raw_confidence: None,
                justification: Some("No EnginePlan route found".into()),
                source: "unrouted".into(),
                citations: vec![],
                considered_sources: vec![],
                tests: vec![],
                automated_verdict: None,
                verdict_basis: vec![],
                evidence: Vec::new(),
                confidence_calibration_version: None,
                review_required: false,
                review_reason: None,
                verified_status: None,
                review_events: Vec::new(),
            });
        continue;
    }
    // Preserve a row for every in-scope criterion, while keeping silence
    // unresolved rather than turning it into an automatic pass.
    for criterion in RgaaCriteria::all() {
        if !audit_type.contains(criterion.id) {
            continue;
        }
        if criterion.classification == Classification::Manuel {
            all_results
                .entry(criterion.id.to_string())
                .or_insert_with(|| CriterionResult {
                    criterion_id: criterion.id.to_string(),
                    title: criterion.title.to_string(),
                    classification: Classification::Manuel,
                    status: manual_status(),
                    violations: vec![],
                    confidence: None,
                    raw_confidence: None,
                    justification: Some("Manual verification required".into()),
                    source: "manual".into(),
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
                });
        } else if !all_results.contains_key(criterion.id) {
            let is_partially_automatable = RgaaCatalog::by_id(criterion.id)
                .is_some_and(|(_, cat)| cat.automatable == Automatable::PartiallyAutomatable);

            let (status, justification, source) = if is_partially_automatable {
                (
                    partially_automatable_status(),
                    "Partially automatable — human review required for uncovered portions".into(),
                    "partially-automatable".into(),
                )
            } else {
                (
                    CriterionStatus::NotTested,
                    "Not tested — no automated check covered this criterion".into(),
                    "automated".into(),
                )
            };

            all_results
                .entry(criterion.id.to_string())
                .or_insert_with(|| CriterionResult {
                    criterion_id: criterion.id.to_string(),
                    title: criterion.title.to_string(),
                    classification: criterion.classification,
                    status,
                    violations: vec![],
                    confidence: None,
                    raw_confidence: None,
                    justification: Some(justification),
                    source,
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
                });
        }
    }

    let mut criteria: Vec<CriterionResult> = all_results.into_values().collect();
    for criterion in &mut criteria {
        if let Some(&false) = na_map.get(criterion.criterion_id.as_str()) {
            mark_deterministically_not_applicable(criterion);
        }
    }

    let coverage_result = validate_automatic_verdict_coverage(&criteria, audit_type);
    if let Err(error) = &coverage_result {
        tracing::warn!(missing = ?error.missing_criterion_ids, "automatic verdict coverage is incomplete");
    }

    let compliance = calculate_compliance(&criteria);
    let page = PageResult {
        url: url.clone(),
        title,
        criteria,
        compliance_rate: compliance,
        crawl_depth: 0,
    };

    assemble_site_audit(url, vec![page], duration_ms, audit_type)
}

/// Aggregate assembled page results into the persisted site audit shape.
///
/// Shared by the single-page pipeline, the crawl pipeline, and offline
/// integration tests that inject browser observations at the evaluator
/// boundary. Metric and completion values are always derived here.
pub fn assemble_site_audit(
    url: String,
    all_pages: Vec<PageResult>,
    duration_ms: u64,
    audit_type: AuditType,
) -> AuditResult {
    // The scope is enforced at the aggregation boundary too: a caller that
    // hands us an unfiltered page must not be able to inflate the rate with
    // criteria outside the requested audit type.
    let mut all_pages: Vec<PageResult> = all_pages
        .into_iter()
        .map(|mut page| {
            page.criteria
                .retain(|criterion| audit_type.contains(&criterion.criterion_id));
            page.compliance_rate = calculate_compliance(&page.criteria);
            page
        })
        .collect();
    let site_criteria = extract_site_criteria(&mut all_pages);
    let (taux_global, coverage_percent, measured_state) =
        aggregate_compliance_with_site_criteria(&all_pages, &site_criteria);
    let audit_metrics = rgaa_report::compute_audit_metrics(&all_pages);
    let all_criteria: Vec<CriterionResult> = all_pages
        .iter()
        .flat_map(|page| page.criteria.clone())
        .chain(site_criteria.iter().cloned())
        .collect();
    let total = audit_type.count();
    let pass_count = all_criteria
        .iter()
        .filter(|criterion| criterion.status == CriterionStatus::Pass)
        .count();
    let fail_count = all_criteria
        .iter()
        .filter(|criterion| criterion.status == CriterionStatus::Fail)
        .count();
    let na_count = all_criteria
        .iter()
        .filter(|criterion| criterion.status == CriterionStatus::NotApplicable)
        .count();
    let compliance = calculate_compliance(&all_criteria);
    let audit_complete = audit_scope_is_complete(
        &pages_with_site_criteria(&all_pages, &site_criteria),
        audit_type,
    );
    let etat_conformite = if !audit_type.allows_conformity_declaration() {
        "audit partiel".to_string()
    } else if audit_complete {
        measured_state
    } else {
        "incomplet".to_string()
    };

    info!(
        pass = pass_count,
        fail = fail_count,
        na = na_count,
        total,
        compliance = format!("{:.1}%", compliance),
        taux_global = format!("{:.1}%", taux_global),
        coverage_percent = format!("{:.1}%", coverage_percent),
        etat_conformite,
        "Audit finished"
    );

    AuditResult {
        audit_id: uuid::Uuid::new_v4().to_string(),
        navigateur_audit: None,
        url,
        pages: all_pages,
        site_criteria,
        total_criteria: total,
        passed: pass_count,
        failed: fail_count,
        na: na_count,
        overall_compliance: compliance,
        taux_global,
        coverage_percent,
        automatic_verdict_coverage_percent: audit_metrics.automatic_verdict_coverage_percent,
        test_evidence_coverage_percent: audit_metrics.test_evidence_coverage_percent,
        verified_compliance_percent: audit_metrics.verified_compliance_percent,
        etat_conformite,
        duration_ms,
        audit_complete,
        audit_type,
        domain_observations: Vec::new(),
    }
}

fn extract_site_criteria(pages: &mut [PageResult]) -> Vec<CriterionResult> {
    let mut site_criteria = Vec::new();
    for criterion_id in rgaa_core::SITE_LEVEL_CRITERIA {
        let site_criterion = pages
            .iter()
            .flat_map(|page| &page.criteria)
            .find_map(|criterion| {
                (criterion.criterion_id == *criterion_id && criterion.source == "site-comparison")
                    .then(|| criterion.clone())
            })
            .or_else(|| {
                pages
                    .iter()
                    .flat_map(|page| &page.criteria)
                    .find_map(|criterion| {
                        (criterion.criterion_id == *criterion_id).then(|| {
                            let mut criterion = criterion.clone();
                            criterion.status = CriterionStatus::NeedsReview;
                            criterion.justification = Some(SITE_LEVEL_NOT_EVALUATED.to_string());
                            criterion.automated_verdict = None;
                            criterion
                        })
                    })
            });
        if let Some(criterion) = site_criterion {
            site_criteria.push(criterion);
        }
    }
    for page in pages {
        page.criteria
            .retain(|criterion| !is_site_level_criterion(&criterion.criterion_id));
    }
    site_criteria
}

/// Aggregates page criteria and criteria evaluated once for the whole site.
#[must_use]
pub fn aggregate_compliance_with_site_criteria(
    page_results: &[PageResult],
    site_criteria: &[CriterionResult],
) -> (f64, f64, String) {
    let mut all_pages = page_results.to_vec();
    if !site_criteria.is_empty() {
        all_pages.push(PageResult {
            url: rgaa_core::TRANSVERSE_PAGE_URL.to_string(),
            title: None,
            criteria: site_criteria.to_vec(),
            compliance_rate: calculate_compliance(site_criteria),
            crawl_depth: 0,
        });
    }
    aggregate_site_compliance(&all_pages)
}

/// An `agent-estimate` outcome fills an automatic-verdict slot on a partial
/// route; it is deliberately not a proof source and never settles conformance.
fn outcome_is_allowed(outcome: &TestOutcome, coverage: CoverageLevel) -> bool {
    let decided = matches!(
        outcome.status,
        CriterionStatus::Pass | CriterionStatus::Fail | CriterionStatus::NotApplicable
    );
    if !decided {
        return false;
    }
    if outcome.status == CriterionStatus::NotApplicable {
        return is_deterministic_source(&outcome.source);
    }
    match coverage {
        CoverageLevel::Complete => is_deterministic_source(&outcome.source),
        CoverageLevel::Partial => {
            is_deterministic_source(&outcome.source) || outcome.source == "agent-estimate"
        }
    }
}

fn criterion_has_routed_mechanism(criterion_id: &str, mechanism_id: &str) -> bool {
    RgaaCatalog::tests(criterion_id).is_some_and(|tests| {
        tests.keys().any(|test_key| {
            EnginePlan::route_test(criterion_id, test_key)
                .is_some_and(|route| route.mechanisms.iter().any(|id| id == mechanism_id))
        })
    })
}

fn mechanism_is_routed_for_audit(
    audit_type: AuditType,
    criterion_id: &str,
    mechanism_id: &str,
) -> bool {
    audit_type.contains(criterion_id) && criterion_has_routed_mechanism(criterion_id, mechanism_id)
}

fn mechanism_id(prefix: &str, criterion_id: &str) -> String {
    format!("{prefix}-{}", criterion_id.replace('.', "-"))
}

fn transverse_target_selectors_by_url(
    pages: &[PageResult],
    audit_type: AuditType,
) -> HashMap<String, Vec<(String, String)>> {
    let mut targets_by_url = HashMap::new();
    for page in pages {
        let mut page_target_count = 0;
        for (criterion_index, criterion) in page.criteria.iter().enumerate() {
            if !audit_type.contains(&criterion.criterion_id) {
                continue;
            }
            for (violation_index, violation) in criterion.violations.iter().enumerate() {
                for (node_index, target) in violation.targets.iter().enumerate() {
                    let Some(target) = target.as_ref().filter(|target| {
                        target.selector.len() <= rgaa_obscura::MAX_TRANSVERSE_SELECTOR_LEN
                    }) else {
                        continue;
                    };
                    if page_target_count == rgaa_obscura::MAX_TRANSVERSE_TARGETS_PER_PAGE {
                        continue;
                    }
                    targets_by_url
                        .entry(page.url.clone())
                        .or_insert_with(Vec::new)
                        .push((
                            transverse::target_id(criterion_index, violation_index, node_index),
                            target.selector.clone(),
                        ));
                    page_target_count += 1;
                }
            }
        }
    }
    targets_by_url
}

fn routed_gap_fix_snippets() -> HashMap<String, String> {
    GapFixRules::snippets()
        .iter()
        .filter(|(criterion_id, _)| {
            criterion_has_routed_mechanism(criterion_id, &mechanism_id("gapfix", criterion_id))
        })
        .map(|(criterion_id, snippet)| (criterion_id.clone(), (*snippet).to_owned()))
        .collect()
}

fn admit_routed_results(
    results: impl IntoIterator<Item = (String, CriterionResult)>,
    mechanism_prefix: &str,
) -> HashMap<String, CriterionResult> {
    results
        .into_iter()
        .filter(|(criterion_id, _)| {
            criterion_has_routed_mechanism(
                criterion_id,
                &mechanism_id(mechanism_prefix, criterion_id),
            )
        })
        .collect()
}

/// A successful audit that could not be persisted is a failed unit of work.
///
/// Keeping the audit and logging a warning let callers observe a successful
/// batch whose results were never stored. The conversion is isolated here so
/// the observer and the batch result see the same failure.
fn outcome_after_persistence<T, E: std::fmt::Display>(
    url: &str,
    outcome: Result<T, String>,
    save: Option<Result<(), E>>,
) -> Result<T, String> {
    match (outcome, save) {
        (Ok(_), Some(Err(error))) => Err(format!("failed to save audit for {url}: {error}")),
        (Ok(value), _) => Ok(value),
        (Err(error), _) => Err(error),
    }
}

fn format_persistence_failures(failures: &[(String, String)]) -> String {
    format!(
        "batch could not persist {} audit(s): {}",
        failures.len(),
        failures
            .iter()
            .map(|(url, error)| format!("{url}: {error}"))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn pages_have_complete_automatic_coverage(pages: &[PageResult], audit_type: AuditType) -> bool {
    let transverse_results = pages
        .iter()
        .find(|page| page.url == rgaa_core::TRANSVERSE_PAGE_URL)
        .map_or(&[][..], |page| page.criteria.as_slice());
    let real_pages: Vec<_> = pages
        .iter()
        .filter(|page| page.url != rgaa_core::TRANSVERSE_PAGE_URL)
        .collect();
    !real_pages.is_empty()
        && real_pages.iter().all(|page| {
            validate_automatic_verdict_coverage_with_transverse(
                &page.criteria,
                transverse_results,
                audit_type,
            )
            .is_ok()
        })
}

/// True only when the complete RGAA scope has one evidence-backed decision
/// for every criterion on every page, including human-owned criteria.
#[must_use]
pub fn audit_scope_is_complete(pages: &[PageResult], audit_type: AuditType) -> bool {
    if !audit_type.allows_conformity_declaration()
        || !pages_have_complete_automatic_coverage(pages, audit_type)
    {
        return false;
    }
    if pages
        .iter()
        .find(|page| page.url == rgaa_core::TRANSVERSE_PAGE_URL)
        .is_some_and(|page| {
            page.criteria
                .iter()
                .any(|criterion| !criterion_has_decision(criterion))
        })
    {
        return false;
    }
    let expected: Vec<&str> = RgaaCriteria::all()
        .iter()
        .filter(|criterion| audit_type.contains(criterion.id))
        .map(|criterion| criterion.id)
        .collect();
    let transverse_results = pages
        .iter()
        .find(|page| page.url == rgaa_core::TRANSVERSE_PAGE_URL)
        .map_or(&[][..], |page| page.criteria.as_slice());
    pages
        .iter()
        .filter(|page| page.url != rgaa_core::TRANSVERSE_PAGE_URL)
        .all(|page| {
            expected.iter().all(|id| {
                let mut matches = page
                    .criteria
                    .iter()
                    .filter(|result| result.criterion_id == *id);
                let Some(result) = matches.next() else {
                    return false;
                };
                if matches.next().is_some() {
                    return false;
                }
                let result = if result.source == rgaa_core::TRANSVERSE_REFERENCE_SOURCE {
                    transverse_results
                        .iter()
                        .find(|transverse| transverse.criterion_id == *id)
                } else {
                    Some(result)
                };
                result.is_some_and(criterion_has_decision)
            })
        })
}

fn record_site_comparison_evidence(
    result: &mut CriterionResult,
    site_result: &site_comparison::SiteCriterionObservation,
) {
    let details = format!(
        "{}; sample_complete={}, sampled_pages={}, failed_pages={}",
        site_result.details,
        site_result.sample_complete,
        site_result.sampled_pages,
        site_result.failed_pages
    );
    let existing_failure = result.status == CriterionStatus::Fail;
    let site_finding = format!(
        "Site-level comparison returned {:?}: {details}",
        site_result.status
    );
    if existing_failure {
        result
            .justification
            .get_or_insert_with(String::new)
            .push_str(&format!("; {site_finding}"));
    } else {
        result.status = site_result.status.clone();
        result.source = "site-comparison".to_string();
        result.justification = Some(site_finding);
    }

    if !result
        .considered_sources
        .iter()
        .any(|source| source == "site-comparison")
    {
        result
            .considered_sources
            .push("site-comparison".to_string());
    }
    let evidence = format!("site-comparison: {details}");
    if !result.verdict_basis.contains(&VerdictBasis::Deterministic) {
        result.verdict_basis.push(VerdictBasis::Deterministic);
    }
    if matches!(
        site_result.status,
        CriterionStatus::Pass | CriterionStatus::Fail | CriterionStatus::NotApplicable
    ) {
        result.verified_status = Some(site_result.status.clone());

        // The site comparison can identify a test outcome only when the
        // catalog has one key for this criterion. For multi-test criteria,
        // preserve the aggregate evidence and let the coverage gate stay open
        // on a Fail rather than attributing it to every test.
        if let Some(test_map) = RgaaCatalog::tests(&result.criterion_id) {
            if test_map.len() == 1 {
                let test_key = test_map.keys().next().expect("a single test key exists");
                if !result.tests.iter().any(|outcome| {
                    outcome.test_key == *test_key
                        && outcome.source == "site-comparison"
                        && outcome.status == site_result.status
                }) {
                    result.tests.push(TestOutcome {
                        test_key: test_key.clone(),
                        status: site_result.status.clone(),
                        source: "site-comparison".into(),
                        evidence: Some(evidence),
                    });
                }
            }
        }
    }
}

/// Materialize per-test `Pass` outcomes only when an executed complete
/// mechanism explicitly returned a criterion-wide pass. A criterion-wide
/// failure does not reveal which test failed, so it stays aggregate evidence.
fn attach_complete_mechanism_passes<'a>(
    results: impl IntoIterator<Item = &'a mut CriterionResult>,
) {
    for result in results {
        if result.status != CriterionStatus::Pass {
            continue;
        }
        let Some(test_map) = RgaaCatalog::tests(&result.criterion_id) else {
            continue;
        };
        for test_key in test_map.keys() {
            let Some(route) = EnginePlan::route_test(&result.criterion_id, test_key) else {
                continue;
            };
            let mechanism = match result.source.as_str() {
                "axe-core" => mechanism_id("axe", &result.criterion_id),
                "gap-fix" => mechanism_id("gapfix", &result.criterion_id),
                _ => continue,
            };
            if route.coverage != CoverageLevel::Complete
                || !route.mechanisms.iter().any(|id| id == &mechanism)
            {
                continue;
            }
            if !result
                .tests
                .iter()
                .any(|test| test.test_key == *test_key && test.source == result.source)
            {
                result.tests.push(TestOutcome {
                    test_key: test_key.clone(),
                    status: CriterionStatus::Pass,
                    source: result.source.clone(),
                    evidence: Some(format!(
                        "{} returned a pass under its complete-coverage contract",
                        result.source
                    )),
                });
            }
        }
    }
}

fn mark_deterministically_not_applicable(result: &mut CriterionResult) {
    // An applicability detector only adds evidence: it must never erase a
    // failure, nor a decision a human already recorded on this criterion.
    let has_failure = result.status == CriterionStatus::Fail
        || result.verified_status.as_ref() == Some(&CriterionStatus::Fail)
        || result
            .review_events
            .iter()
            .any(|event| event.status == CriterionStatus::Fail);
    if has_failure
        || result
            .verified_status
            .as_ref()
            .is_some_and(|status| *status != CriterionStatus::NeedsReview)
    {
        return;
    }

    result.status = CriterionStatus::NotApplicable;
    result.verified_status = Some(CriterionStatus::NotApplicable);
    if !result.verdict_basis.contains(&VerdictBasis::Deterministic) {
        result.verdict_basis.push(VerdictBasis::Deterministic);
    }
    if let Some(test_map) = RgaaCatalog::tests(&result.criterion_id) {
        for test_key in test_map.keys() {
            if !result.tests.iter().any(|test| {
                test.test_key == *test_key
                    && test.status == CriterionStatus::NotApplicable
                    && is_deterministic_source(&test.source)
            }) {
                result.tests.push(TestOutcome {
                    test_key: test_key.clone(),
                    status: CriterionStatus::NotApplicable,
                    source: "automated".into(),
                    evidence: Some(
                        "deterministic applicability detector marked criterion not applicable"
                            .into(),
                    ),
                });
            }
        }
    }
}

pub struct Orchestrator {
    storage: Option<Arc<dyn Storage>>,
}

/// Events emitted by the audit pipeline for progress tracking.
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum AuditEvent {
    Phase(AuditPhase),
    Done(Box<Result<AuditResult, String>>),
}

impl Default for Orchestrator {
    fn default() -> Self {
        Self::new()
    }
}

impl Orchestrator {
    pub fn new() -> Self {
        Self { storage: None }
    }

    pub fn with_storage(storage: Arc<dyn Storage>) -> Self {
        Self {
            storage: Some(storage),
        }
    }

    /// Audit a single URL. Behavior is identical to the pre-batch implementation:
    /// it runs the per-URL pipeline and returns a single [`AuditResult`].
    pub async fn run(&self, url: &str, config: &CrawlConfig) -> Result<AuditResult, String> {
        let mut results = self.run_batch(&[url.to_string()], config).await?;
        results
            .remove(url)
            .ok_or_else(|| format!("audit result missing for {url}"))
    }

    /// Audit a URL with full crawl support.
    /// If config.sample_mode is true, uses RGAA mandatory 7-page sampling.
    /// Otherwise, crawls the site up to max_pages/max_depth.
    /// Returns a single AuditResult with all pages and site-wide aggregated metrics.
    pub async fn run_crawl_and_audit(
        &self,
        url: &str,
        config: &CrawlConfig,
    ) -> Result<AuditResult, String> {
        run_crawl_and_audit(self, url, config).await
    }

    /// Audit an explicit, already-discovered list of page URLs, aggregated
    /// into one site-wide [`AuditResult`] the same way
    /// [`Orchestrator::run_crawl_and_audit`] does. For callers that discover
    /// pages another way (e.g. a site's `sitemap.xml`) rather than the RGAA
    /// sample or spider-crawl discovery built into `run_crawl_and_audit`.
    pub async fn run_explicit_audit(
        &self,
        url: &str,
        urls: Vec<String>,
        config: &CrawlConfig,
    ) -> Result<AuditResult, String> {
        run_explicit_audit(self, url, urls, config).await
    }

    /// Audit multiple URLs, returning one [`AuditResult`] per URL keyed by the
    /// URL (successful audits only — a failed URL is logged and skipped, not
    /// allowed to abort the rest of the batch).
    ///
    /// Runs up to [`MAX_CONCURRENT_AUDITS`] audits concurrently under one
    /// shared semaphore rather than one at a time: each audit gets its own
    /// [`BrowserSession`] (via [`ObscuraBridge::handle`], a handle to the
    /// same running server — not a `BrowserSession`/mutex shared across every
    /// in-flight audit), and is persisted to storage as soon as it completes
    /// instead of being held in an accumulator until the whole batch is
    /// done — a crash or kill mid-batch loses only the audits still
    /// in-flight, not every audit that had already finished. The Obscura CDP
    /// server itself is started once before the fan-out and stopped via
    /// [`ObscuraBridge`] `Drop` after every audit has finished.
    pub async fn run_batch(
        &self,
        urls: &[String],
        config: &CrawlConfig,
    ) -> Result<HashMap<String, AuditResult>, String> {
        self.run_batch_observed(urls, config, Arc::new(|_, _| {}))
            .await
    }

    /// [`Orchestrator::run_batch`], plus a callback fired the moment each
    /// individual URL finishes (before the batch as a whole returns).
    ///
    /// Exists because `run_batch` only ever hands back the whole map at the
    /// end: a caller tracking per-URL progress — the REST batch endpoints
    /// (#167) — otherwise had no way to observe anything between "batch
    /// started" and "batch finished", and would have had to fan URLs out
    /// itself, duplicating this concurrency control. The observer runs on
    /// the audit's own task while its semaphore permit is still held, so a
    /// slow observer throttles the fan-out rather than racing ahead of it;
    /// keep it cheap (a store write, not an audit).
    pub async fn run_batch_observed(
        &self,
        urls: &[String],
        config: &CrawlConfig,
        observer: BatchObserver,
    ) -> Result<HashMap<String, AuditResult>, String> {
        let (results, failures, _) = self
            .run_batch_observed_scoped(urls, config, observer, None)
            .await?;
        if !failures.is_empty() {
            return Err(format_persistence_failures(&failures));
        }
        Ok(results)
    }

    /// Run a batch whose results must be stored in the caller's organization.
    pub async fn run_batch_observed_for_org(
        &self,
        org_id: uuid::Uuid,
        urls: &[String],
        config: &CrawlConfig,
        observer: BatchObserver,
    ) -> Result<(), String> {
        self.run_batch_observed_for_org_and_compte(org_id, None, urls, config, observer)
            .await
    }

    pub async fn run_batch_observed_for_org_and_compte(
        &self,
        org_id: uuid::Uuid,
        compte_id: Option<uuid::Uuid>,
        urls: &[String],
        config: &CrawlConfig,
        observer: BatchObserver,
    ) -> Result<(), String> {
        if self.storage.is_none() {
            return Err("tenant-scoped batch requires storage".to_string());
        }
        let (_, failures, _) = self
            .run_batch_observed_scoped(urls, config, observer, Some((org_id, compte_id)))
            .await?;
        if failures.is_empty() {
            Ok(())
        } else {
            Err(format_persistence_failures(&failures))
        }
    }

    async fn run_batch_observed_scoped(
        &self,
        urls: &[String],
        config: &CrawlConfig,
        observer: BatchObserver,
        org_id: Option<(uuid::Uuid, Option<uuid::Uuid>)>,
    ) -> Result<
        (
            HashMap<String, AuditResult>,
            Vec<(String, String)>,
            Option<String>,
        ),
        String,
    > {
        use futures::stream::{self, StreamExt};

        let bridge = {
            let mut b = ObscuraBridge::from_env()
                .with_ephemeral_port()
                .map_err(|e| format!("failed to allocate an ephemeral CDP port: {e}"))?;
            b.start_server().await?;
            b
        };

        let navigateur_audit = bridge.verified_version().map(str::to_owned);
        let result_navigateur_audit = navigateur_audit.clone();

        let agent_config = rgaa_agent::config::AgentConfig::from_env()
            .map_err(|e| format!("invalid agent configuration: {e}"))?;
        let agent = Arc::new(
            rgaa_agent::agent::RgaaAgent::new(&agent_config)
                .await
                .map_err(|e| format!("failed to create agent: {e}"))?,
        );

        let semaphore = Arc::clone(&AUDIT_SLOTS);
        let storage = self.storage.clone();

        let mut outcomes = stream::iter(urls.iter().cloned())
            .map(|url| {
                let agent = Arc::clone(&agent);
                let tool_ctx = ToolContext::new(BrowserSession::new(bridge.handle()));
                let semaphore = Arc::clone(&semaphore);
                let storage = storage.clone();
                let config = config.clone();
                let observer = Arc::clone(&observer);
                let navigateur_audit = navigateur_audit.clone();
                async move {
                    let _permit = semaphore
                        .acquire()
                        .await
                        .expect("semaphore is never closed");

                    let audit_outcome =
                        audit_one(agent, tool_ctx, url.clone(), config, Arc::new(|_| {}))
                            .await
                            .map(|mut audit| {
                                audit.navigateur_audit = navigateur_audit;
                                audit
                            });

                    let save = match (&audit_outcome, &storage) {
                        (Ok(audit), Some(storage)) => Some(match org_id {
                            Some((org_id, compte_id)) => storage
                                .save_audit_for_org_and_compte(org_id, compte_id, audit)
                                .await
                                .map(|_| ()),
                            None => storage.save_audit(audit).await.map(|_| ()),
                        }),
                        _ => None,
                    };
                    let persist_failed = matches!(save, Some(Err(_)));
                    let partial = if persist_failed && org_id.is_none() {
                        audit_outcome.as_ref().ok().cloned()
                    } else {
                        None
                    };
                    let outcome = outcome_after_persistence(&url, audit_outcome, save);

                    // Fired after the persist attempt, so an observer that
                    // marks the URL done can never advertise a result that
                    // is not yet readable from storage.
                    observer(&url, outcome.as_ref().map_err(String::as_str));

                    (url, outcome, persist_failed, partial)
                }
            })
            .buffer_unordered(MAX_CONCURRENT_AUDITS);

        let mut results = HashMap::new();
        let mut persistence_failures = Vec::new();
        while let Some((url, outcome, persist_failed, partial)) = outcomes.next().await {
            match outcome {
                Ok(audit) => {
                    if org_id.is_none() {
                        results.insert(url, audit);
                    }
                }
                Err(e) => {
                    tracing::warn!(url, error = %e, "audit failed; excluded from batch results");
                    if persist_failed {
                        persistence_failures.push((url.clone(), e));
                        if let Some(audit) = partial {
                            results.insert(url, audit);
                        }
                    }
                }
            }
        }
        Ok((results, persistence_failures, result_navigateur_audit))
    }

    /// Audit a single URL with progress reporting.
    pub async fn run_with_progress(
        &self,
        url: &str,
        config: &CrawlConfig,
        on_phase: impl Fn(AuditPhase) + Send + Sync + 'static,
    ) -> Result<AuditResult, String> {
        let mut results = self
            .run_batch_with_progress(&[url.to_string()], config, on_phase)
            .await?;
        results
            .remove(url)
            .ok_or_else(|| format!("audit result missing for {url}"))
    }

    /// Audit multiple URLs with progress reporting.
    ///
    /// Unlike [`Orchestrator::run_batch`], this runs URLs sequentially — a
    /// single `on_phase` callback can't meaningfully report progress for
    /// several audits running concurrently at once.
    pub async fn run_batch_with_progress(
        &self,
        urls: &[String],
        config: &CrawlConfig,
        on_phase: impl Fn(AuditPhase) + Send + Sync + 'static,
    ) -> Result<HashMap<String, AuditResult>, String> {
        let bridge = {
            let mut b = ObscuraBridge::from_env()
                .with_ephemeral_port()
                .map_err(|e| format!("failed to allocate an ephemeral CDP port: {e}"))?;
            b.start_server().await?;
            b
        };
        let navigateur_audit = bridge.verified_version().map(str::to_owned);

        let session = BrowserSession::new(bridge);
        let tool_ctx = ToolContext::new(session);

        let agent_config = rgaa_agent::config::AgentConfig::from_env()
            .map_err(|e| format!("invalid agent configuration: {e}"))?;
        let agent = rgaa_agent::agent::RgaaAgent::new(&agent_config)
            .await
            .map_err(|e| format!("failed to create agent: {e}"))?;

        let semaphore = Arc::clone(&AUDIT_SLOTS);
        let on_phase = Arc::new(on_phase);
        let mut handles = Vec::new();

        for url in urls {
            let permit = semaphore.clone().acquire_owned().await.unwrap();
            let agent = agent.clone();
            let tool_ctx = tool_ctx.clone();
            let config = config.clone();
            let url = url.clone();
            let on_phase = on_phase.clone();
            let navigateur_audit = navigateur_audit.clone();
            handles.push(tokio::spawn(async move {
                let _permit = permit;
                let url_for_result = url.clone();
                let mut audit = audit_one(Arc::new(agent), tool_ctx, url, config, on_phase).await?;
                audit.navigateur_audit = navigateur_audit;
                Ok::<(String, AuditResult), String>((url_for_result, audit))
            }));
        }

        let mut results = HashMap::new();
        for handle in handles {
            let (url, audit) = handle.await.map_err(|e| e.to_string())??;
            results.insert(url, audit);
        }

        let mut save_failures = Vec::new();
        if let Some(storage) = &self.storage {
            for (url, audit) in &results {
                if let Err(error) = storage.save_audit(audit).await {
                    save_failures.push(format!("{url}: {error}"));
                }
            }
        }
        if !save_failures.is_empty() {
            return Err(format!(
                "failed to save {} audit(s): {}",
                save_failures.len(),
                save_failures.join(", ")
            ));
        }

        Ok(results)
    }
}

/// Audit a URL with full crawl support.
/// If config.sample_mode is true, uses RGAA mandatory 7-page sampling.
/// Otherwise, crawls the site up to max_pages/max_depth.
/// Returns a single AuditResult with all pages and site-wide aggregated metrics.
pub async fn run_crawl_and_audit(
    orchestrator: &Orchestrator,
    url: &str,
    config: &CrawlConfig,
) -> Result<AuditResult, String> {
    let start = std::time::Instant::now();

    let (urls, raw_html) = if config.sample_mode {
        (
            discover_rgaa_sample_pages(url, config).await?,
            HashMap::new(),
        )
    } else {
        let spider_args = CrawlSiteArgs {
            url: url.to_string(),
            max_pages: Some(config.max_pages as u32),
            max_depth: Some(config.max_depth),
            respect_robots_txt: Some(config.respect_robots),
            concurrency_limit: None,
            request_delay_ms: None,
            request_timeout_ms: None,
            crawl_timeout_ms: None,
            retry_budget: None,
            url_blacklist: None,
        };
        let output = SpiderTool::new()
            .call(spider_args)
            .await
            .map_err(|e| e.to_string())?;
        let raw_html = output
            .pages
            .iter()
            .cloned()
            .map(|page| (page.url.clone(), page))
            .collect();
        (output.pages.into_iter().map(|p| p.url).collect(), raw_html)
    };

    audit_discovered_urls(orchestrator, url, urls, raw_html, config, start).await
}

/// Audits an explicit, already-discovered list of page URLs and aggregates
/// them into one site-wide [`AuditResult`] — the same aggregation
/// [`run_crawl_and_audit`] does for its own (RGAA-sample or spider-crawl)
/// discovery, shared here for callers that discover pages another way, e.g.
/// from a site's `sitemap.xml`.
pub async fn run_explicit_audit(
    orchestrator: &Orchestrator,
    url: &str,
    urls: Vec<String>,
    config: &CrawlConfig,
) -> Result<AuditResult, String> {
    let start = std::time::Instant::now();
    audit_discovered_urls(orchestrator, url, urls, HashMap::new(), config, start).await
}

async fn audit_discovered_urls(
    orchestrator: &Orchestrator,
    url: &str,
    urls: Vec<String>,
    raw_html: HashMap<String, rgaa_spider::PageSummary>,
    config: &CrawlConfig,
    start: std::time::Instant,
) -> Result<AuditResult, String> {
    if config.domains.as_slice() == [AuditDomain::Seo] {
        let urls: Vec<String> = urls.into_iter().take(config.max_pages).collect();
        let contexts = capture_seo_contexts(&urls).await;
        let mut observations = seo_robots_observations(&urls).await;
        for page_url in &urls {
            let rendered = contexts
                .get(page_url)
                .and_then(|context| context.get("seo_content"));
            let mut observation = seo_content_observation(page_url, rendered);
            compare_raw_and_rendered(&mut observation, raw_html.get(page_url));
            observations.push(observation);
        }
        observations.extend(raw_html.values().map(spider_status_observation));
        observations.push(llms_txt_observation(url).await);
        return Ok(seo_only_audit(url, observations, config.audit_type));
    }
    let audit_type = config.audit_type;
    let discovered_count = urls.len();
    // Cap at max_pages
    let urls: Vec<String> = urls.into_iter().take(config.max_pages).collect();

    if urls.is_empty() {
        return Err("no pages to audit".to_string());
    }

    let failures = Arc::new(std::sync::Mutex::new(HashMap::<String, String>::new()));
    let observed_failures = Arc::clone(&failures);
    let observer: BatchObserver = Arc::new(move |page_url, outcome| {
        if let Err(error) = outcome {
            if let Ok(mut failures) = observed_failures.lock() {
                failures.insert(page_url.to_string(), error.to_string());
            }
        }
    });
    let (mut batch_results, persistence_failures, navigateur_audit) = orchestrator
        .run_batch_observed_scoped(&urls, config, observer, None)
        .await?;
    let mut failures = failures
        .lock()
        .map(|failures| failures.clone())
        .unwrap_or_default();
    for (page_url, error) in persistence_failures {
        failures.insert(page_url, error);
    }

    // Extract PageResults in the caller's requested order — run_batch
    // returns a HashMap, whose iteration order is arbitrary and would
    // otherwise silently discard a meaningful input order (e.g. sitemap
    // priority ranking) that report/export consumers rely on.
    let mut all_pages = Vec::new();
    let mut domain_observations = Vec::new();
    for page_url in &urls {
        if let Some(error) = failures.get(page_url) {
            all_pages.push(failed_page_result(page_url, error, audit_type));
        } else if let Some(audit) = batch_results.remove(page_url) {
            let mut page_observations = audit.domain_observations;
            for observation in &mut page_observations {
                if observation.source == "HTML brut/rendu et JSON-LD" {
                    compare_raw_and_rendered(observation, raw_html.get(page_url));
                }
            }
            domain_observations.extend(page_observations);
            all_pages.extend(audit.pages);
        } else {
            all_pages.push(failed_page_result(
                page_url,
                "audit did not return a result or an error callback",
                audit_type,
            ));
        }
    }

    // One local scrape for this exact crawl sample. The normalized landmark
    // subtrees drive transverse detection (all audit types); the same
    // observations feed the site-level criteria when they are in scope.
    // This is browser instrumentation only — it creates no Holo request.
    let target_selectors_by_url = transverse_target_selectors_by_url(&all_pages, audit_type);
    let site_contexts = {
        let extraction = ObscuraBridge::extract_page_context_batch_with_targets(
            ObscuraBridge::from_env().binary_path().to_string(),
            urls.clone(),
            1,
            target_selectors_by_url,
        )
        .await;
        match extraction {
            Ok(mut contexts) => {
                crate::egress::retain_public_captures(&mut contexts).await;
                contexts
            }
            Err(error) => {
                tracing::warn!(error = %error, "page-context Obscura observation failed; transverse and site-level criteria remain unresolved");
                HashMap::new()
            }
        }
    };

    // #429: a block repeated on more than 80 % of the sample is evaluated once
    // on the `transverses` page. Its findings live there alone, so the review
    // queue holds a single decision for the whole sample (R5).
    let mut page_landmarks = Vec::new();
    for page_url in &urls {
        let context = site_contexts.get(page_url).and_then(|value| {
            match serde_json::from_value::<transverse::PageTransverseContext>(value.clone()) {
                Ok(context) => Some(context),
                Err(error) => {
                    tracing::warn!(page_url, error = %error, "invalid transverse landmark context");
                    None
                }
            }
        });
        page_landmarks.push(transverse::PageLandmarks {
            url: page_url.clone(),
            landmarks: context
                .as_ref()
                .map_or_else(Vec::new, |context| context.transverse_landmarks.clone()),
            target_landmarks: context.map_or_else(HashMap::new, |context| {
                context
                    .transverse_targets
                    .into_iter()
                    .map(|target| (target.id, target.landmarks))
                    .collect()
            }),
        });
    }
    let transverse_signatures = transverse::detect_transverse_landmarks(&page_landmarks);
    if !transverse_signatures.is_empty() {
        info!(
            blocks = transverse_signatures.len(),
            "transverse elements detected on the sample"
        );
        transverse::apply_transverse_pages(
            &mut all_pages,
            &transverse_signatures,
            &page_landmarks,
            audit_type,
        );
    }

    // RGAA 12.1/12.2/12.4/12.5 are scoped to a set of pages. A partial audit
    // has none of these criteria in scope, so it must not emit site-level
    // verdicts at all (#428).
    let site_results = if ["12.1", "12.2", "12.4", "12.5"]
        .iter()
        .any(|id| audit_type.contains(id))
    {
        let sampled_observations: Vec<(String, Option<site_comparison::PageObservation>)> = urls
            .iter()
            .map(|page_url| {
                let observation = site_contexts
                    .get(page_url)
                    .and_then(|value| serde_json::from_value(value.clone()).ok());
                (page_url.clone(), observation)
            })
            .collect();
        let page_observations: Vec<site_comparison::PageObservation> = sampled_observations
            .iter()
            .filter_map(|(_, observation)| observation.clone())
            .collect();
        let failed_pages = urls
            .iter()
            .filter(|page_url| {
                failures.contains_key(*page_url) || !site_contexts.contains_key(*page_url)
            })
            .count();
        let sample_complete = discovered_count < config.max_pages
            && failed_pages == 0
            && page_observations.len() == urls.len();
        let mut results = site_comparison::compare_site(
            &page_observations,
            urls.len(),
            failed_pages,
            sample_complete,
        );
        let (comparable_pages, exclusions) =
            site_comparison::select_comparable_pages(&sampled_observations, url);
        let mut comparable_results = site_comparison::compare_site(
            &comparable_pages,
            comparable_pages.len(),
            0,
            sample_complete,
        );
        site_comparison::apply_comparable_set(
            &mut comparable_results,
            comparable_pages.len(),
            &exclusions,
        );
        for comparable in comparable_results
            .into_iter()
            .filter(|result| matches!(result.criterion_id, "12.2" | "12.5"))
        {
            if let Some(result) = results
                .iter_mut()
                .find(|result| result.criterion_id == comparable.criterion_id)
            {
                *result = comparable;
            }
        }
        results
    } else {
        tracing::info!(
            audit_type = audit_type.as_str(),
            "site-level criteria out of scope; skipping site comparison"
        );
        Vec::new()
    };
    for site_result in site_results {
        let Some(criterion) = RgaaCriteria::all()
            .iter()
            .find(|criterion| criterion.id == site_result.criterion_id)
        else {
            continue;
        };
        for page in &mut all_pages {
            if let Some(existing) = page
                .criteria
                .iter_mut()
                .find(|result| result.criterion_id == site_result.criterion_id)
            {
                record_site_comparison_evidence(existing, &site_result);
                existing.violations.clear();
            } else {
                let mut result = CriterionResult {
                    criterion_id: criterion.id.to_string(),
                    title: criterion.title.to_string(),
                    classification: criterion.classification,
                    status: site_result.status.clone(),
                    violations: vec![],
                    confidence: None,
                    raw_confidence: None,
                    justification: Some(format!(
                        "{}; sample_complete={}, sampled_pages={}, failed_pages={}",
                        site_result.details,
                        site_result.sample_complete,
                        site_result.sampled_pages,
                        site_result.failed_pages
                    )),
                    source: "site-comparison".to_string(),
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
                };
                record_site_comparison_evidence(&mut result, &site_result);
                page.criteria.push(result);
            }
            page.compliance_rate = calculate_compliance(&page.criteria);
        }
    }

    let mut audit = assemble_site_audit(
        url.to_string(),
        all_pages,
        start.elapsed().as_millis() as u64,
        audit_type,
    );
    audit.navigateur_audit = navigateur_audit;
    if config.domains.contains(&AuditDomain::Seo) {
        domain_observations.extend(seo_robots_observations(&urls).await);
        domain_observations.push(llms_txt_observation(url).await);
        for page in raw_html.values() {
            domain_observations.push(spider_status_observation(page));
            if !domain_observations.iter().any(|observation| {
                observation.subject_url == page.url
                    && observation.source == "HTML brut/rendu et JSON-LD"
            }) {
                let mut observation = seo_content_observation(&page.url, None);
                compare_raw_and_rendered(&mut observation, Some(page));
                domain_observations.push(observation);
            }
        }
    }
    audit.domain_observations = domain_observations;
    Ok(audit)
}

fn seo_only_audit(
    url: &str,
    domain_observations: Vec<DomainObservation>,
    audit_type: AuditType,
) -> AuditResult {
    AuditResult {
        audit_id: uuid::Uuid::new_v4().to_string(),
        url: url.to_owned(),
        navigateur_audit: None,
        pages: Vec::new(),
        site_criteria: Vec::new(),
        total_criteria: 0,
        passed: 0,
        failed: 0,
        na: 0,
        overall_compliance: 0.0,
        taux_global: 0.0,
        coverage_percent: 0.0,
        automatic_verdict_coverage_percent: 0.0,
        test_evidence_coverage_percent: 0.0,
        verified_compliance_percent: 0.0,
        etat_conformite: "observations de domaine uniquement".into(),
        duration_ms: 0,
        audit_complete: false,
        audit_type,
        domain_observations,
    }
}

async fn seo_robots_observations(urls: &[String]) -> Vec<DomainObservation> {
    let now = chrono::Utc::now().to_rfc3339();
    let pages: Vec<&str> = urls.iter().map(String::as_str).collect();
    let collection = rgaa_collecteur_domaine::CollecteurDomaine::collecter_robots(&pages)
        .await
        .ok();
    let report = collection.as_ref().and_then(|collection| {
        rgaa_audit_lisibilite_ia::LisibiliteIaAuditor::auditer(collection).ok()
    });
    let observed_at = collection
        .as_ref()
        .map(|collection| collection.collectee_le.to_rfc3339())
        .unwrap_or(now);
    let mut observations: Vec<DomainObservation> =
        if let (Some(collection), Some(report)) = (collection.as_ref(), report.as_ref()) {
            report
                .verdicts
                .values()
                .flat_map(|verdict| {
                    verdict.pages.iter().map(|page| {
                    let state = match page.acces {
                        rgaa_audit_lisibilite_ia::Acces::Autorise => "observed",
                        rgaa_audit_lisibilite_ia::Acces::Bloque => "issue",
                        rgaa_audit_lisibilite_ia::Acces::Inconnu => "unknown",
                    };
                    let file = collection.preuve.fichiers.iter().find(|file| {
                        url::Url::parse(&file.url)
                            .ok()
                            .zip(url::Url::parse(&page.url).ok())
                            .is_some_and(|(robots, page)| robots.origin() == page.origin())
                    });
                    let status = file.and_then(|f| match &f.reponse {
                        rgaa_collecteur_domaine::Lecture::Lue(response) => Some(response.statut),
                        _ => None,
                    });
                    let truncated = file.is_some_and(|f| {
                        matches!(&f.reponse,
            rgaa_collecteur_domaine::Lecture::Lue(response) if response.tronque)
                    });
                    let detail = serde_json::json!({
                        "page_url": page.url, "robot": verdict.robot, "control": verdict.controle,
                        "access": page.acces, "rule": page.motif,
                        "robots_url": file.map(|f| f.url.as_str()), "http_status": status,
                        "truncated": truncated,
                        "collection_sha256": collection.sha256,
                    });
                    DomainObservation {
                        domain: AuditDomain::Seo,
                        subject_url: page.url.clone(),
                        source: format!("robots.txt / {}", verdict.robot),
                        state: if truncated && state == "observed" {
                            "needs_review"
                        } else {
                            state
                        }
                        .into(),
                        detail: detail.clone(),
                        observed_at: observed_at.clone(),
                        complete: state != "unknown" && !truncated,
                        evidence_sha256: Some(empreinte_detail(&detail)),
                    }
                })
                })
                .collect()
        } else {
            let reason = if collection.is_some() {
                "preuve robots invalide"
            } else {
                "collecte robots impossible"
            };
            urls.iter()
                .map(|url| DomainObservation {
                    domain: AuditDomain::Seo,
                    subject_url: url.clone(),
                    source: "robots.txt / contrôles robots IA".into(),
                    state: "unknown".into(),
                    detail: serde_json::json!({"reason": reason}),
                    observed_at: observed_at.clone(),
                    complete: false,
                    evidence_sha256: collection.as_ref().map(|proof| proof.sha256.clone()),
                })
                .collect()
        };

    // Only the root origin's conventional sitemap is consulted; all discovered URLs are
    // constrained by the existing same-host helper and its 50-link cap.
    if let Some(root) = urls.first() {
        if let Ok(mut sitemap) = url::Url::parse(root) {
            sitemap.set_path("/sitemap.xml");
            sitemap.set_query(None);
            sitemap.set_fragment(None);
            let sitemap_url = sitemap.to_string();
            if rgaa_spider::public_http_url(&sitemap_url)
                && crate::egress::validate_audit_url(&sitemap_url)
                    .await
                    .is_ok()
            {
                if let Ok(client) = sitemap_links::link_client() {
                    if let Ok(response) = client.get(&sitemap_url).send().await {
                        let status = response.status().as_u16();
                        let redirect = response
                            .headers()
                            .get(reqwest::header::LOCATION)
                            .and_then(|value| value.to_str().ok())
                            .map(str::to_owned);
                        let redirect_target = redirect
                            .as_deref()
                            .and_then(|location| {
                                url::Url::parse(&sitemap_url).ok()?.join(location).ok()
                            })
                            .map(|url| url.to_string());
                        let mut response = response;
                        let should_read = response.status().is_success();
                        let (bytes, mut complete, read_error) =
                            read_sitemap_body(&mut response, should_read).await;
                        let mut links = Vec::new();
                        if status == 200 {
                            let (parsed, parsed_complete) = parse_sitemap_locs(&bytes);
                            links = parsed;
                            complete &= parsed_complete;
                        }
                        observations.push(DomainObservation {
                            domain: AuditDomain::Seo,
                            subject_url: sitemap_url.clone(),
                            source: "sitemap.xml".into(),
                            state: if status == 200 && complete { "observed" } else { "needs_review" }.into(),
                            detail: serde_json::json!({ "start_url": sitemap_url, "final_url": if (200..300).contains(&status) { Some(sitemap_url.clone()) } else { redirect_target.clone() }, "http_status": status, "redirect_chain": redirect_target.into_iter().collect::<Vec<_>>(), "candidate_count": links.len(), "complete": complete && status == 200, "read_error": read_error }),
                            observed_at: observed_at.clone(), complete: complete && status == 200,
                            evidence_sha256: None,
                        });
                        if status == 200 {
                            let robots_file = collection.as_ref().and_then(|collection| {
                                collection.preuve.fichiers.iter().find(|file| {
                                    url::Url::parse(&file.url)
                                        .ok()
                                        .zip(url::Url::parse(&sitemap_url).ok())
                                        .is_some_and(|(a, b)| a.origin() == b.origin())
                                })
                            });
                            let robots_policy_known =
                                robots_file.is_some_and(|file| match &file.reponse {
                                    rgaa_collecteur_domaine::Lecture::Lue(response) => {
                                        (200..300).contains(&response.statut) && !response.tronque
                                            || matches!(response.statut, 404 | 410)
                                    }
                                    _ => false,
                                });
                            let robots = robots_file.and_then(|file| match &file.reponse {
                                rgaa_collecteur_domaine::Lecture::Lue(response)
                                    if (200..300).contains(&response.statut)
                                        && !response.tronque =>
                                {
                                    Some(response.contenu.as_str())
                                }
                                _ => None,
                            });
                            let same_host_links =
                                sitemap_links::same_host_links(&sitemap_url, &links);
                            let link_cap = sitemap_links::link_cap_from_env();
                            let mut public_links = Vec::with_capacity(link_cap);
                            for link in same_host_links.iter().take(link_cap) {
                                if robots_policy_known
                                    && rgaa_spider::public_http_url(link)
                                    && crate::egress::validate_audit_url(link).await.is_ok()
                                {
                                    public_links.push(link.clone());
                                }
                            }
                            let skipped_policy_unknown = if !robots_policy_known {
                                same_host_links.len().min(link_cap)
                            } else {
                                0
                            };
                            let skipped_egress = if robots_policy_known {
                                same_host_links
                                    .len()
                                    .min(link_cap)
                                    .saturating_sub(public_links.len())
                            } else {
                                0
                            };
                            let check = sitemap_links::check_links(
                                &client,
                                &sitemap_url,
                                &public_links,
                                link_cap,
                                robots,
                            )
                            .await;
                            for (link, http_status, location) in check.statuses {
                                let redirect_target =
                                    cible_redirection_http(&link, http_status, location.as_deref());
                                let final_url = if est_redirection_http(http_status) {
                                    redirect_target.clone()
                                } else if http_status == 0 {
                                    None
                                } else {
                                    Some(link.clone())
                                };
                                let detail = serde_json::json!({ "start_url": link, "final_url": final_url, "http_status": http_status, "redirect_chain": redirect_target.into_iter().collect::<Vec<_>>(), "sitemap_url": sitemap_url });
                                let complete =
                                    statut_http_complet(http_status, final_url.as_deref());
                                observations.push(DomainObservation {
                                    domain: AuditDomain::Seo,
                                    subject_url: link.clone(),
                                    source: "sitemap link HEAD".into(),
                                    state: if matches!(http_status, 404 | 410) {
                                        "issue"
                                    } else if http_status == 0 || (500..600).contains(&http_status)
                                    {
                                        "needs_review"
                                    } else {
                                        "observed"
                                    }
                                    .into(),
                                    detail: detail.clone(),
                                    observed_at: observed_at.clone(),
                                    complete,
                                    evidence_sha256: complete.then(|| empreinte_detail(&detail)),
                                });
                            }
                            if !complete
                                || skipped_egress > 0
                                || skipped_policy_unknown > 0
                                || check.checked + check.skipped_by_robots
                                    < check.candidates.min(check.cap)
                            {
                                observations.push(DomainObservation {
                                    domain: AuditDomain::Seo, subject_url: sitemap_url.clone(),
                                    source: "sitemap link check".into(), state: "needs_review".into(),
                                    detail: serde_json::json!({ "candidate_count": same_host_links.len().min(link_cap), "checked": check.checked, "skipped_by_robots": check.skipped_by_robots, "skipped_by_egress": skipped_egress, "skipped_policy_unknown": skipped_policy_unknown, "cap": check.cap }),
                                    observed_at: observed_at.clone(), complete: false, evidence_sha256: None,
                                });
                            }
                        }
                    } else {
                        observations.push(DomainObservation {
                            domain: AuditDomain::Seo, subject_url: sitemap_url.clone(),
                            source: "sitemap.xml".into(), state: "unknown".into(),
                            detail: serde_json::json!({ "reason": "collecte HTTP impossible", "start_url": sitemap_url }),
                            observed_at: observed_at.clone(), complete: false, evidence_sha256: None,
                        });
                    }
                }
            }
        }
    }
    observations
}

/// `<loc>` values of a sitemap, XML-unescaped (`&amp;` in a query string is `&`).
fn parse_sitemap_locs(bytes: &[u8]) -> (Vec<String>, bool) {
    let mut links = Vec::new();
    let mut reader = quick_xml::Reader::from_reader(bytes);
    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Start(tag)) if tag.name().as_ref() == b"loc" => {
                if let Ok(value) = reader.read_text(tag.name()) {
                    if let Ok(value) = value.decode() {
                        let text = quick_xml::escape::unescape(&value)
                            .map_or_else(|_| value.to_string(), |text| text.into_owned());
                        links.push(text.trim().to_owned());
                    }
                }
            }
            Ok(quick_xml::events::Event::Eof) => return (links, true),
            Err(_) => return (links, false),
            _ => {}
        }
    }
}

async fn read_sitemap_body(
    response: &mut reqwest::Response,
    should_read: bool,
) -> (Vec<u8>, bool, Option<String>) {
    let mut bytes = Vec::new();
    let mut complete = true;
    let mut read_error = None;
    if should_read {
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    let remaining = 2 * 1024 * 1024usize - bytes.len();
                    bytes.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
                    if chunk.len() > remaining {
                        complete = false;
                        break;
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    complete = false;
                    read_error = Some(error.to_string());
                    break;
                }
            }
        }
    }
    (bytes, complete, read_error)
}

fn spider_status_observation(page: &rgaa_spider::PageSummary) -> DomainObservation {
    let status = page.status_code;
    let detail = serde_json::json!({
        "start_url": page.url,
        "final_url": null,
        "http_status": status,
        "redirect_chain": [],
        "html_truncated": page.truncated,
    });
    let complete = !page.truncated && (200..500).contains(&status) && !est_redirection_http(status);
    DomainObservation {
        domain: AuditDomain::Seo,
        subject_url: page.url.clone(),
        source: "spider HTTP response".into(),
        state: if page.truncated || (500..600).contains(&status) {
            "needs_review"
        } else if matches!(status, 404 | 410) {
            "issue"
        } else {
            "observed"
        }
        .into(),
        detail: detail.clone(),
        observed_at: chrono::Utc::now().to_rfc3339(),
        complete,
        evidence_sha256: complete.then(|| empreinte_detail(&detail)),
    }
}

fn est_redirection_http(status: u16) -> bool {
    matches!(status, 300 | 301 | 302 | 303 | 307 | 308)
}

fn cible_redirection_http(start_url: &str, status: u16, location: Option<&str>) -> Option<String> {
    if !est_redirection_http(status) {
        return None;
    }
    location
        .and_then(|location| url::Url::parse(start_url).ok()?.join(location).ok())
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
        .map(|url| url.to_string())
}

fn statut_http_complet(status: u16, final_url: Option<&str>) -> bool {
    status != 0
        && match status {
            300..=303 | 307..=308 => final_url.is_some_and(|url| !url.is_empty()),
            304 => true,
            305..=399 => false,
            _ => true,
        }
}

fn empreinte_detail(detail: &serde_json::Value) -> String {
    format!("{:x}", Sha256::digest(detail.to_string().as_bytes()))
}

fn seo_content_observation(url: &str, rendered: Option<&serde_json::Value>) -> DomainObservation {
    let rendered_content = rendered.and_then(crate::seo_content::rendered_page_content);
    let jsonld_bodies: Vec<String> = rendered
        .and_then(|value| value.get("jsonld"))
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .map(str::to_owned)
        .collect();
    let jsonld = crate::seo_content::extract_json_ld_bodies(&jsonld_bodies);
    let captured = rendered_content.is_some();
    DomainObservation {
        domain: AuditDomain::Seo,
        subject_url: url.to_owned(),
        source: "HTML brut/rendu et JSON-LD".into(),
        state: if captured { "needs_review" } else { "unknown" }.into(),
        detail: serde_json::json!({
            "rendered_content": rendered_content,
            "json_ld": jsonld,
            "capture_available": captured,
        }),
        observed_at: chrono::Utc::now().to_rfc3339(),
        complete: false,
        evidence_sha256: None,
    }
}

fn compare_raw_and_rendered(
    observation: &mut DomainObservation,
    page: Option<&rgaa_spider::PageSummary>,
) {
    let rendered = observation
        .detail
        .get("rendered_content")
        .cloned()
        .and_then(|value| serde_json::from_value(value).ok());
    let raw_content = page.map(|page| crate::seo_content::extract_page_content(&page.html));
    let raw_truncated = page.is_some_and(|page| page.truncated);
    let comparison = crate::seo_content::compare_page_content(raw_content, raw_truncated, rendered);
    let capture_available = observation
        .detail
        .get("capture_available")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let state = if !capture_available || comparison.needs_review {
        "needs_review"
    } else {
        "observed"
    };
    observation.state = state.into();
    observation.complete = state == "observed";
    observation.detail = serde_json::json!({
        "html_comparison": comparison,
        "json_ld": observation.detail.get("json_ld"),
        "raw_truncated": raw_truncated,
        "raw_capture_available": page.is_some(),
        "rendered_capture_available": capture_available,
    });
}

async fn capture_seo_contexts(urls: &[String]) -> HashMap<String, serde_json::Value> {
    let result = ObscuraBridge::extract_page_context_batch(
        ObscuraBridge::from_env().binary_path().to_string(),
        urls.to_vec(),
        1,
    )
    .await;
    match result {
        Ok(mut contexts) => {
            crate::egress::retain_public_captures(&mut contexts).await;
            contexts
        }
        Err(error) => {
            tracing::warn!(error = %error, "SEO page-context capture failed");
            HashMap::new()
        }
    }
}

async fn llms_txt_observation(origin: &str) -> DomainObservation {
    let fallback_url = url::Url::parse(origin)
        .ok()
        .and_then(|base| base.join("/llms.txt").ok())
        .map(|url| url.to_string())
        .unwrap_or_else(|| origin.to_owned());
    match rgaa_collecteur_domaine::collecter_llms_txt(origin).await {
        Ok(collection) => {
            let proof = collection.preuve;
            let state = match proof.etat {
                rgaa_collecteur_domaine::EtatLlmsTxt::Lu
                    if proof
                        .statut_http
                        .is_some_and(|status| (200..300).contains(&status)) =>
                {
                    "observed"
                }
                rgaa_collecteur_domaine::EtatLlmsTxt::Incomplet => "needs_review",
                rgaa_collecteur_domaine::EtatLlmsTxt::Echec
                    if proof
                        .statut_http
                        .is_some_and(|status| matches!(status, 404 | 410)) =>
                {
                    "needs_review"
                }
                rgaa_collecteur_domaine::EtatLlmsTxt::Echec => "unknown",
                rgaa_collecteur_domaine::EtatLlmsTxt::Lu => "needs_review",
            };
            let subject_url = proof
                .url_finale
                .clone()
                .unwrap_or(proof.url_demandee.clone());
            DomainObservation {
                domain: AuditDomain::Seo,
                subject_url,
                source: "llms.txt".into(),
                state: state.into(),
                detail: serde_json::to_value(&proof)
                    .unwrap_or_else(|_| serde_json::json!({ "reason": "preuve non sérialisable" })),
                observed_at: proof.lue_le.to_rfc3339(),
                complete: proof.complete && (200..300).contains(&proof.statut_http.unwrap_or(0)),
                evidence_sha256: proof.sha256,
            }
        }
        Err(error) => DomainObservation {
            domain: AuditDomain::Seo,
            subject_url: fallback_url,
            source: "llms.txt".into(),
            state: "unknown".into(),
            detail: serde_json::json!({ "reason": error.to_string() }),
            observed_at: chrono::Utc::now().to_rfc3339(),
            complete: false,
            evidence_sha256: None,
        },
    }
}

fn failed_page_result(url: &str, error: &str, audit_type: AuditType) -> PageResult {
    let criteria = RgaaCriteria::all()
        .iter()
        .filter(|criterion| audit_type.contains(criterion.id))
        .map(|criterion| CriterionResult {
            criterion_id: criterion.id.to_string(),
            title: criterion.title.to_string(),
            classification: criterion.classification,
            status: CriterionStatus::NotTested,
            violations: vec![],
            confidence: None,
            raw_confidence: None,
            justification: Some(format!("Page audit failed: {error}")),
            source: "audit-error".to_string(),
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
        })
        .collect();
    PageResult {
        url: url.to_string(),
        title: None,
        criteria,
        compliance_rate: 0.0,
        crawl_depth: 0,
    }
}

/// Discover RGAA mandatory 7 sample pages.
/// Returns URLs for: Accueil, Contact, Mentions légales, Accessibilité, Aide, Plan du site, Authentification (if exists).
async fn discover_rgaa_sample_pages(
    base_url: &str,
    config: &CrawlConfig,
) -> Result<Vec<String>, String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| e.to_string())?;

    let base = base_url.trim_end_matches('/');
    let mut pages = vec![base.to_string()]; // 1. Accueil

    let patterns = [
        (
            "contact",
            vec!["/contact", "/contactez-nous", "/nous-contacter"],
        ),
        (
            "mentions_legales",
            vec!["/mentions-legales", "/mentions-legales"],
        ),
        (
            "accessibilite",
            vec![
                "/accessibilite",
                "/declaration-accessibilite",
                "/accessibilite",
            ],
        ),
        ("aide", vec!["/aide", "/help", "/faq"]),
        ("plan_site", vec!["/plan-du-site", "/sitemap", "/plan-site"]),
    ];

    for (_name, paths) in patterns {
        for path in paths {
            let test_url = format!("{}{}", base, path);
            if let Ok(resp) = client.head(&test_url).send().await {
                if resp.status().is_success() || resp.status().is_redirection() {
                    pages.push(test_url);
                    break;
                }
            }
        }
    }

    // 7. Auth - only add if ANY auth path exists
    let auth_paths = vec![
        "/connexion",
        "/login",
        "/authentification",
        "/identification",
    ];
    for path in auth_paths {
        let test_url = format!("{}{}", base, path);
        if let Ok(resp) = client.head(&test_url).send().await {
            if resp.status().is_success() || resp.status().is_redirection() {
                pages.push(test_url);
                break;
            }
        }
    }

    // Fallback: if < 7 pages, shallow spider crawl
    if pages.len() < 7 {
        let spider_args = CrawlSiteArgs {
            url: base.to_string(),
            max_pages: Some(20),
            max_depth: Some(1),
            respect_robots_txt: Some(config.respect_robots),
            concurrency_limit: None,
            request_delay_ms: None,
            request_timeout_ms: None,
            crawl_timeout_ms: None,
            retry_budget: None,
            url_blacklist: None,
        };
        if let Ok(output) = SpiderTool::new().call(spider_args).await {
            for page in output.pages {
                if pages.len() >= config.max_pages.min(7) {
                    break;
                }
                if !pages.contains(&page.url) {
                    pages.push(page.url);
                }
            }
        }
    }

    pages.truncate(config.max_pages.min(7));
    Ok(pages)
}

/// One criterion row supports a legal conformance state only when a human
/// decided it, or when non-model evidence covers every catalog test. An
/// `agent-estimate` is a prediction and never counts as that proof.
fn criterion_has_decision(criterion: &CriterionResult) -> bool {
    use rgaa_report::verified_status_for;

    let decided = |status: &CriterionStatus| {
        matches!(
            status,
            CriterionStatus::Pass | CriterionStatus::Fail | CriterionStatus::NotApplicable
        )
    };
    if EnginePlan::primary(&criterion.criterion_id) == Some(PlanEngine::Human) {
        return match verified_status_for(criterion) {
            Some(CriterionStatus::Pass | CriterionStatus::NotApplicable) => {
                criterion.review_events.last().is_some()
            }
            Some(CriterionStatus::Fail) => true,
            _ => false,
        };
    }
    if criterion.classification == Classification::Manuel || criterion.review_required {
        return verified_status_for(criterion).as_ref().is_some_and(decided);
    }
    if criterion.review_events.last().is_some() {
        return verified_status_for(criterion).as_ref().is_some_and(decided);
    }
    match verified_status_for(criterion).unwrap_or(CriterionStatus::NeedsReview) {
        // A failure is an outcome: it cannot establish conformity, but it
        // settles the criterion as non-conforming rather than leaving it open.
        CriterionStatus::Fail => true,
        CriterionStatus::Pass | CriterionStatus::NotApplicable => {
            let Some(test_map) = RgaaCatalog::tests(&criterion.criterion_id) else {
                return is_deterministic_source(&criterion.source);
            };
            test_map.keys().all(|test_key| {
                criterion.tests.iter().any(|outcome| {
                    outcome.test_key == *test_key
                        && matches!(
                            outcome.status,
                            CriterionStatus::Pass | CriterionStatus::NotApplicable
                        )
                        && is_deterministic_source(&outcome.source)
                        && outcome
                            .evidence
                            .as_deref()
                            .is_some_and(|evidence| !evidence.trim().is_empty())
                })
            })
        }
        CriterionStatus::NeedsReview | CriterionStatus::NotTested | CriterionStatus::Error => false,
    }
}

/// Aggregate site-wide compliance per RGAA official rule:
/// A criterion is NonConforme for the entire site if it fails on ANY page of the sample.
/// Returns (taux_global, coverage_percent, etat_conformite).
///
/// `etat_conformite` is `incomplet` whenever any applicable criterion still
/// lacks a decision backed by proof or human review — even when every decided
/// criterion passes. The rate remains a measurement, never a conformance claim.
pub fn aggregate_site_compliance(page_results: &[PageResult]) -> (f64, f64, String) {
    use rgaa_report::verified_status_for;
    use std::collections::{HashMap, HashSet};

    // Group criterion results by criterion_id across all pages
    let mut criterion_statuses: HashMap<String, Vec<CriterionStatus>> = HashMap::new();
    let mut criterion_raw_statuses: HashMap<String, Vec<CriterionStatus>> = HashMap::new();
    let mut unresolved: HashSet<String> = HashSet::new();
    let mut validated_total = 0;
    let mut validated_executed = 0;

    for page in page_results {
        for criterion in &page.criteria {
            if criterion.source == rgaa_core::TRANSVERSE_REFERENCE_SOURCE {
                continue;
            }
            if !criterion_has_decision(criterion) {
                unresolved.insert(criterion.criterion_id.clone());
            }
            criterion_statuses
                .entry(criterion.criterion_id.clone())
                .or_default()
                .push(verified_status_for(criterion).unwrap_or(CriterionStatus::NeedsReview));
            criterion_raw_statuses
                .entry(criterion.criterion_id.clone())
                .or_default()
                .push(criterion.status.clone());
        }
    }

    // Apply RGAA rule: NC if ANY page has Fail/Error
    let mut conforme = 0;
    let mut non_conforme = 0;

    for (criterion_id, statuses) in criterion_statuses {
        // Count for coverage
        if let Some((_theme, cat)) = RgaaCatalog::by_id(&criterion_id) {
            if matches!(
                cat.automatable,
                Automatable::FullyAutomatable | Automatable::PartiallyAutomatable
            ) {
                validated_total += 1;
                if criterion_raw_statuses
                    .get(&criterion_id)
                    .is_some_and(|raw| rgaa_report::is_validated(raw))
                {
                    validated_executed += 1;
                }
            }
        }

        let has_fail_or_error = statuses
            .iter()
            .any(|s| matches!(s, CriterionStatus::Fail | CriterionStatus::Error));
        // Ara's rule (DOCUMENTATION.md), now also applied to the transverses
        // page: NC if NC anywhere, C if C or NA everywhere with at least one C.
        // A mixed Pass/NA set is therefore C, not an unresolved criterion.
        let all_pass_or_na = statuses
            .iter()
            .all(|s| matches!(s, CriterionStatus::Pass | CriterionStatus::NotApplicable));
        let at_least_one_pass = statuses.contains(&CriterionStatus::Pass);

        if has_fail_or_error {
            non_conforme += 1;
        } else if all_pass_or_na && at_least_one_pass {
            conforme += 1;
        } else {
            // All NA (excluded from denominator) or mixed with NeedsReview /
            // NotTested → NonTeste, also excluded from taux.
            continue;
        }
    }

    let taux_global = if conforme + non_conforme > 0 {
        (conforme as f64 / (conforme + non_conforme) as f64) * 100.0
    } else {
        0.0
    };

    let coverage_percent = if validated_total > 0 {
        (validated_executed as f64 / validated_total as f64) * 100.0
    } else {
        0.0
    };

    let etat_conformite = if !unresolved.is_empty() {
        "incomplet"
    } else if taux_global >= 100.0 {
        "totale"
    } else if taux_global >= 50.0 {
        "partielle"
    } else {
        "non conforme"
    }
    .to_string();

    (taux_global, coverage_percent, etat_conformite)
}

/// Run the full per-URL audit pipeline against a browser bridge.
///
/// This is the single source of truth for the audit logic; both [`Orchestrator::run`]
/// and [`Orchestrator::run_batch`] route through it so a single URL produces
/// identical results regardless of entry point.
/// This is the single source of truth for the audit logic; both [`Orchestrator::run`]
/// and [`Orchestrator::run_batch`] route through it so a single URL produces
/// identical results regardless of entry point.
///
/// Takes owned values (not references) so the returned future is `Send` for
/// all lifetimes — required by `tokio::spawn` and `buffer_unordered`.
async fn audit_one(
    agent: Arc<RgaaAgent>,
    tool_ctx: ToolContext,
    url: String,
    config: CrawlConfig,
    on_phase: Arc<dyn Fn(AuditPhase) + Send + Sync>,
) -> Result<AuditResult, String> {
    let audit_type = config.audit_type;
    if config.domains.as_slice() == [AuditDomain::Seo] {
        let urls = [url.clone()];
        let contexts = capture_seo_contexts(&urls).await;
        let rendered = contexts
            .get(url.as_str())
            .and_then(|context| context.get("seo_content"));
        let mut observations = seo_robots_observations(&urls).await;
        observations.push(seo_content_observation(&url, rendered));
        observations.push(llms_txt_observation(&url).await);
        return Ok(seo_only_audit(&url, observations, audit_type));
    }
    // Vérifier le mode LLM avant d'appeler run_automatic_estimates :
    // si RGAA_LLM_MODE=off, aucune appel modèle ne doit être émis.
    use rgaa_core::provider::LlmMode;
    let mode_str = std::env::var("RGAA_LLM_MODE").unwrap_or_else(|_| "managed".to_string());
    let mode = LlmMode::parse(&mode_str.to_lowercase()).unwrap_or(LlmMode::Managed);
    if mode == LlmMode::Off {
        info!(url, "RGAA_LLM_MODE=off: skip model estimates");
    }
    let start = std::time::Instant::now();
    info!(url, audit_type = audit_type.as_str(), "Starting audit");

    // Extract the bridge Arc and release the parking_lot lock before any .await.
    // parking_lot::MutexGuard is not Send, so holding it across .await would
    // prevent buffer_unordered from spawning the future concurrently.
    let bridge = {
        let session_arc = tool_ctx.session().clone();
        let guard = session_arc.lock();
        let b = guard.bridge();
        drop(guard);
        b
    };

    // Single-element slice so every browser call below routes through the same
    // batch entry point multi-URL callers use — one live path, no per-page/
    // snippet one-off browser process spawns on the audit path.
    let urls = vec![url.clone()];

    // 1. Run axe-core
    on_phase(AuditPhase::Axe);
    info!("Running axe-core");
    let mut axe_by_url = bridge.clone().run_axe_batch(urls.clone(), 1).await?;
    let axe_violations = axe_by_url
        .remove(url.as_str())
        .ok_or_else(|| format!("axe-core produced no result for {url}"))?;
    let axe_results = AxeMapper::map(&axe_violations).map_err(|e| e.to_string())?;
    let mut axe_results: HashMap<_, _> = admit_routed_results(axe_results, "axe")
        .into_iter()
        .filter(|(id, _)| audit_type.contains(id))
        .collect();
    attach_complete_mechanism_passes(axe_results.values_mut());

    // 2. Run gap-fix rules for 10 false negatives
    on_phase(AuditPhase::GapFix);
    info!("Running gap-fix rules");
    // Only inject snippets for criteria in scope: an out-of-scope snippet is a
    // plugin call for a criterion this audit is not allowed to evaluate.
    let gap_snippets: HashMap<_, _> = routed_gap_fix_snippets()
        .into_iter()
        .filter(|(id, _)| audit_type.contains(id))
        .collect();
    // clippy's `--all-targets` (dev-profile) check reports the `&` here as a
    // needless borrow, but the actual `[profile.test]` build (cargo test /
    // nextest, and thus CI) requires it — `gap_snippets` alone fails to
    // type-check there with "expected `&HashMap<_, &_>`, found `HashMap<_,
    // &_>`". Keeping the borrow so the real test build stays green.
    #[allow(clippy::needless_borrow)]
    let mut gap_by_url = ObscuraBridge::run_gap_fix_batch(
        bridge.binary_path().to_string(),
        urls.clone(),
        gap_snippets
            .iter()
            .map(|(k, v)| (k.clone(), v.to_string()))
            .collect(),
        1,
    )
    .await?;
    let gap_js_results = gap_by_url.remove(url.as_str()).unwrap_or_default();
    let mut gap_results: HashMap<_, _> =
        admit_routed_results(GapFixRules::parse_results(&gap_js_results), "gapfix")
            .into_iter()
            .filter(|(id, _)| audit_type.contains(id))
            .collect();
    attach_complete_mechanism_passes(gap_results.values_mut());

    // Obscura keyboard actions are limited to Tab key-down/up events. The
    // observation is shared by criteria 12.8 and 12.9; no activation key or
    // pointer click is sent.
    let keyboard_is_routed = [
        ("12.8", "probe-12-8-tab-order"),
        ("12.9", "probe-12-9-keyboard-trap"),
    ]
    .iter()
    .any(|(criterion_id, mechanism)| {
        mechanism_is_routed_for_audit(audit_type, criterion_id, mechanism)
    });
    let keyboard_results = if keyboard_is_routed {
        match bridge.observe_keyboard(&url).await {
            Ok(observation) => {
                if observation.keyboard.status == "not_executable" {
                    GapFixRules::parse_keyboard_observation("not_executable", &[], 0)
                } else {
                    let issue_rules: Vec<String> = observation
                        .keyboard
                        .issues
                        .iter()
                        .map(|issue| issue.rule.clone())
                        .collect();
                    GapFixRules::parse_keyboard_observation(
                        &observation.keyboard.status,
                        &issue_rules,
                        observation.keyboard.igt_elements.len(),
                    )
                }
            }
            Err(error) => {
                tracing::warn!(url, error = %error, "Obscura keyboard probe failed; retain static review results");
                HashMap::new()
            }
        }
    } else {
        HashMap::new()
    };
    let keyboard_results: HashMap<_, _> = keyboard_results
        .into_iter()
        .filter(|(id, _)| audit_type.contains(id))
        .collect();

    // 13.1 redirects by script (#265): a hook installed before the page's scripts, then ~6 s
    // of observation without interaction. Only runs when the plan routes it.
    let redirect_is_routed =
        mechanism_is_routed_for_audit(audit_type, "13.1", "probe-13-1-script-redirect");
    let script_hook_results = if redirect_is_routed {
        match bridge
            .observe_with_hook(
                &url,
                rgaa_rules::script_hooks::REDIRECT_HOOK,
                rgaa_rules::script_hooks::REDIRECT_READ,
                std::time::Duration::from_millis(rgaa_rules::script_hooks::REDIRECT_OBSERVATION_MS),
            )
            .await
        {
            Ok(observation) => rgaa_rules::script_hooks::redirect_results(
                rgaa_rules::script_hooks::parse_redirect_observation(&observation).as_ref(),
            ),
            Err(error) => {
                tracing::warn!(url, error = %error, "Obscura redirect probe failed; 13.1 keeps its fallback");
                HashMap::new()
            }
        }
    } else {
        HashMap::new()
    };

    // 13.2 popups without user action (#266), same hook infrastructure as 13.1.
    let popup_is_routed =
        mechanism_is_routed_for_audit(audit_type, "13.2", "probe-13-2-popup-hook");
    let popup_results = if popup_is_routed {
        match bridge
            .observe_with_hook(
                &url,
                rgaa_rules::script_hooks::POPUP_HOOK,
                rgaa_rules::script_hooks::REDIRECT_READ,
                std::time::Duration::from_millis(rgaa_rules::script_hooks::REDIRECT_OBSERVATION_MS),
            )
            .await
        {
            Ok(observation) => rgaa_rules::script_hooks::popup_results(
                rgaa_rules::script_hooks::parse_popup_observation(&observation).as_ref(),
            ),
            Err(error) => {
                tracing::warn!(url, error = %error, "Obscura popup probe failed; 13.2 keeps its fallback");
                HashMap::new()
            }
        }
    } else {
        HashMap::new()
    };

    // Listener inventory (#272): one hooked load covers 12.10, 13.10, 13.11 and 13.12.
    let listeners_are_routed = ["12.10", "13.10", "13.11", "13.12"]
        .iter()
        .any(|criterion_id| {
            mechanism_is_routed_for_audit(
                audit_type,
                criterion_id,
                &format!(
                    "probe-{}-listener-inventory",
                    criterion_id.replace('.', "-")
                ),
            )
        });
    let listener_results = if listeners_are_routed {
        match bridge
            .observe_with_hook(
                &url,
                rgaa_rules::script_hooks::LISTENER_HOOK,
                rgaa_rules::script_hooks::LISTENER_READ,
                std::time::Duration::from_millis(rgaa_rules::script_hooks::LISTENER_OBSERVATION_MS),
            )
            .await
        {
            Ok(observation) => rgaa_rules::script_hooks::listener_results(&observation),
            Err(error) => {
                tracing::warn!(url, error = %error, "Obscura listener inventory failed; criteria keep their fallback");
                HashMap::new()
            }
        }
    } else {
        HashMap::new()
    };

    // 13.9 portrait/landscape (#268): render at two viewports and compare the visible content.
    let orientation_is_routed =
        mechanism_is_routed_for_audit(audit_type, "13.9", "probe-13-9-orientation-render");
    let orientation_results = if orientation_is_routed {
        match bridge
            .observe_viewports(
                &url,
                rgaa_rules::script_hooks::ORIENTATION_HOOK,
                rgaa_rules::script_hooks::ORIENTATION_READ,
                &rgaa_rules::script_hooks::ORIENTATION_VIEWPORTS,
            )
            .await
        {
            Ok(snapshots) => rgaa_rules::script_hooks::orientation_results(
                rgaa_rules::script_hooks::parse_orientation_observation(&snapshots).as_ref(),
            ),
            Err(error) => {
                tracing::warn!(url, error = %error, "Obscura orientation probe failed; 13.9 keeps its fallback");
                HashMap::new()
            }
        }
    } else {
        HashMap::new()
    };

    // 13.8 automatic movement by script (#267): DOM mutations without interaction. CSS
    // animations are not detectable on Obscura 0.2.4 and are left to the existing mechanisms.
    let motion_is_routed =
        mechanism_is_routed_for_audit(audit_type, "13.8", "probe-13-8-script-motion");
    let motion_results = if motion_is_routed {
        match bridge
            .observe_with_hook(
                &url,
                rgaa_rules::script_hooks::MOTION_HOOK,
                rgaa_rules::script_hooks::MOTION_READ,
                std::time::Duration::from_millis(rgaa_rules::script_hooks::REDIRECT_OBSERVATION_MS),
            )
            .await
        {
            Ok(observation) => rgaa_rules::script_hooks::motion_results(
                rgaa_rules::script_hooks::parse_motion_observation(&observation).as_ref(),
            ),
            Err(error) => {
                tracing::warn!(url, error = %error, "Obscura motion probe failed; 13.8 keeps its fallback");
                HashMap::new()
            }
        }
    } else {
        HashMap::new()
    };

    // 3. Extract page context for LLM evaluation prompts
    on_phase(AuditPhase::PageContext);
    info!("Extracting page context");
    let mut context_by_url = ObscuraBridge::extract_page_context_batch(
        bridge.binary_path().to_string(),
        urls.clone(),
        1,
    )
    .await?;
    crate::egress::retain_public_captures(&mut context_by_url).await;
    let raw_context = context_by_url
        .remove(url.as_str())
        .ok_or_else(|| format!("page context extraction produced no result for {url} (it is also missing when the browser ended on a non-public URL)"))?;
    let rendered_seo = raw_context.get("seo_content").cloned();
    let na_map = na_detection::detect_na(&raw_context);
    // A malformed page context must fail the audit, not silently evaluate as
    // an empty page — an all-empty PageContext would otherwise sail through
    // every criterion and produce green-looking verdicts over no real data.
    let page_context: PageContext = serde_json::from_value(raw_context).map_err(|e| {
        tracing::warn!(url, error = %e, "malformed page context; failing audit instead of evaluating empty data");
        format!("malformed page context for {url}: {e}")
    })?;

    // 4. Request estimates only for unresolved criteria owned by Holo. Other
    // engines provide their own evidence; human-owned criteria remain open.
    on_phase(AuditPhase::AgentIaAssiste);
    let prior_results: Vec<CriterionResult> = axe_results
        .values()
        .chain(gap_results.values())
        .chain(keyboard_results.values())
        .chain(script_hook_results.values())
        .chain(popup_results.values())
        .chain(listener_results.values())
        .chain(orientation_results.values())
        .chain(motion_results.values())
        .cloned()
        .collect();
    let coverage = LlmCoverage::from_env();
    let holo_criteria = select_holo_candidates(audit_type, &prior_results, coverage);
    info!(
        criteria = holo_criteria.len(),
        coverage = coverage.as_str(),
        "Queueing Holo automatic estimates"
    );
    let estimate_results = if mode == LlmMode::Off {
        HashMap::new()
    } else {
        agent
            .run_automatic_estimates(&holo_criteria, &page_context, &prior_results)
            .await
    };

    // Retain the progress event for consumers expecting six ordered phases;
    // this is bookkeeping only and intentionally issues no second Holo call.
    on_phase(AuditPhase::AgentPartial);

    // 5. Merge results
    //
    // Precedence is decided by `merge::merge_results`, not by the order the
    // sources are listed here: an errored evaluation never overwrites a
    // verdict, and deterministic evidence outranks an LLM verdict. The order
    // below only fixes the order of `considered_sources` on each winner.
    on_phase(AuditPhase::Merging);
    let candidates = axe_results
        .into_iter()
        .chain(gap_results)
        .chain(keyboard_results)
        .chain(script_hook_results)
        .chain(popup_results)
        .chain(listener_results)
        .chain(orientation_results)
        .chain(motion_results)
        .chain(estimate_results);
    let mut result = assemble_page_audit(
        url,
        page_context.title,
        candidates,
        &na_map,
        start.elapsed().as_millis() as u64,
        audit_type,
    );
    if config.domains.contains(&AuditDomain::Seo) {
        result
            .domain_observations
            .push(seo_content_observation(&result.url, rendered_seo.as_ref()));
    }
    Ok(result)
}

/// Holo may estimate only its own unresolved criterion routes.
fn select_holo_candidates(
    audit_type: AuditType,
    prior_results: &[CriterionResult],
    coverage: LlmCoverage,
) -> Vec<Criterion> {
    if coverage == LlmCoverage::Exhaustive {
        return RgaaCriteria::all()
            .iter()
            .filter(|criterion| audit_type.contains(criterion.id))
            .cloned()
            .collect();
    }
    let settled: std::collections::HashSet<&str> = prior_results
        .iter()
        .filter(|result| {
            matches!(
                result.status,
                CriterionStatus::Pass | CriterionStatus::Fail | CriterionStatus::NotApplicable
            )
        })
        .map(|result| result.criterion_id.as_str())
        .collect();

    RgaaCriteria::all()
        .iter()
        .filter(|criterion| audit_type.contains(criterion.id))
        .filter(|criterion| EnginePlan::primary(criterion.id) == Some(PlanEngine::Holo))
        .filter(|criterion| !settled.contains(criterion.id))
        .cloned()
        .collect()
}

#[cfg(test)]
mod routing_tests {
    use super::*;

    #[test]
    fn http_redirect_evidence_needs_a_valid_target_and_excludes_304() {
        let target = cible_redirection_http("https://example.test/old", 301, Some("/new"));
        assert_eq!(target.as_deref(), Some("https://example.test/new"));
        assert!(statut_http_complet(301, target.as_deref()));

        let missing_location = cible_redirection_http("https://example.test/old", 301, None);
        assert!(missing_location.is_none());
        assert!(!statut_http_complet(301, missing_location.as_deref()));

        assert!(cible_redirection_http("https://example.test/old", 304, Some("/new")).is_none());
        assert!(statut_http_complet(304, None));
    }

    #[test]
    fn sitemap_locs_are_xml_unescaped() {
        let (links, complete) = parse_sitemap_locs(
            b"<urlset><url><loc>https://e.test/a?x=1&amp;y=2</loc></url></urlset>",
        );
        assert!(complete);
        assert_eq!(links, ["https://e.test/a?x=1&y=2"]);
    }

    #[tokio::test]
    async fn sitemap_body_read_error_is_incomplete() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test listener");
        let address = listener.local_addr().expect("listener address");
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept request");
            let mut request = [0; 1024];
            let _ = socket.read(&mut request).await;
            socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n<urlset><url><loc>https://example.test/</loc></url></urlset>",
                )
                .await
                .expect("write truncated response");
        });

        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("build test client");
        let mut response = client
            .get(format!("http://{address}/sitemap.xml"))
            .send()
            .await
            .expect("receive response headers");
        let (body, complete, read_error) = read_sitemap_body(&mut response, true).await;

        assert!(!body.is_empty());
        assert!(!complete);
        assert!(read_error.is_some());
        server.await.expect("finish test server");
    }

    /// `RGAA_LLM_COVERAGE=exhaustive`: every criterion of the scope reaches the
    /// model, including those an engine already settled — the estimate is a
    /// second opinion, the merge keeps deterministic precedence.
    #[test]
    fn exhaustive_coverage_queues_every_scoped_criterion_even_when_settled() {
        let settled = vec![deterministic_result(
            "1.1",
            CriterionStatus::Fail,
            "axe-core",
        )];
        let owned = select_holo_candidates(AuditType::Complet, &settled, LlmCoverage::Owned);
        let all = select_holo_candidates(AuditType::Complet, &settled, LlmCoverage::Exhaustive);
        assert_eq!(all.len(), 106);
        assert!(all.iter().any(|c| c.id == "1.1"));
        assert!(!owned.iter().any(|c| c.id == "1.1"));
        assert!(owned.len() < all.len());
        assert_eq!(
            select_holo_candidates(AuditType::Rapide, &[], LlmCoverage::Exhaustive).len(),
            25
        );
    }
    use rgaa_core::types::Violation;

    fn deterministic_result(
        criterion_id: &str,
        status: CriterionStatus,
        source: &str,
    ) -> CriterionResult {
        let criterion = RgaaCriteria::find(criterion_id).expect("criterion exists");
        CriterionResult {
            criterion_id: criterion_id.to_string(),
            title: criterion.title.clone(),
            classification: criterion.classification,
            status,
            violations: Vec::<Violation>::new(),
            confidence: None,
            raw_confidence: None,
            justification: None,
            source: source.to_string(),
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

    fn complete_prediction_set() -> Vec<CriterionResult> {
        let mut results: HashMap<String, CriterionResult> = RgaaCriteria::all()
            .iter()
            .map(|criterion| {
                let mut result = deterministic_result(
                    criterion.id,
                    CriterionStatus::NeedsReview,
                    "agent-estimate",
                );
                result.automated_verdict = Some(rgaa_core::AutomatedVerdict::Pass);
                (criterion.id.to_owned(), result)
            })
            .collect();

        for (criterion_id, test_key) in RgaaCatalog::all_test_keys() {
            let route = EnginePlan::route_test(&criterion_id, &test_key)
                .expect("every canonical test has a route");
            let source = if route.coverage == CoverageLevel::Complete {
                "axe-core"
            } else {
                "agent-estimate"
            };
            results
                .get_mut(&criterion_id)
                .expect("criterion belongs to catalog")
                .tests
                .push(TestOutcome {
                    test_key,
                    status: CriterionStatus::Pass,
                    source: source.into(),
                    evidence: None,
                });
        }
        results.into_values().collect()
    }

    fn complete_decision_set() -> Vec<CriterionResult> {
        let mut results = complete_prediction_set();
        for result in &mut results {
            result.status = CriterionStatus::Pass;
            result.source = "axe-core".into();
            result.evidence = vec![rgaa_core::EvidenceRef::new("dom", "sha256:proof")];
            for outcome in &mut result.tests {
                outcome.status = CriterionStatus::Pass;
                outcome.source = "axe-core".into();
                outcome.evidence = Some("dom node inspected".into());
            }
            if result.classification == Classification::Manuel
                || EnginePlan::primary(&result.criterion_id) == Some(PlanEngine::Human)
            {
                result.review_events.push(rgaa_core::ReviewEvent {
                    status: CriterionStatus::Pass,
                    author: "auditor".into(),
                    reviewed_at: "2026-11-30T10:00:00Z".into(),
                    reason: "reviewed".into(),
                    evidence: vec![rgaa_core::EvidenceRef::new("dom", "sha256:review")],
                });
            }
        }
        results
    }

    /// The plan routing must not shadow the manual / partially-automatable
    /// handling: a silent criterion stays `NeedsReview`, never `NotTested`.
    #[test]
    fn silent_manual_and_partially_automatable_criteria_need_review() {
        let audit = assemble_page_audit(
            "https://example.test".to_owned(),
            None,
            Vec::new(),
            &HashMap::new(),
            0,
            AuditType::Complet,
        );
        let mut checked = 0;
        for result in &audit.pages[0].criteria {
            let manual = result.classification == Classification::Manuel;
            let partial = RgaaCatalog::by_id(&result.criterion_id)
                .is_some_and(|(_, cat)| cat.automatable == Automatable::PartiallyAutomatable);
            if manual || partial {
                checked += 1;
                assert_eq!(
                    result.status,
                    CriterionStatus::NeedsReview,
                    "{} ({})",
                    result.criterion_id,
                    result.source
                );
            }
            if manual {
                assert_eq!(result.classification, Classification::Manuel);
            }
        }
        assert!(checked > 0);
    }

    /// A human-owned criterion that the catalog does not label `Manuel`
    /// (13.1, 13.7) keeps its catalog classification: the plan routes the
    /// verdict, it does not re-label the criterion.
    #[test]
    fn human_routed_criteria_keep_their_catalog_classification() {
        let audit = assemble_page_audit(
            "https://example.test".to_owned(),
            None,
            Vec::new(),
            &HashMap::new(),
            0,
            AuditType::Complet,
        );
        let mut checked = 0;
        for result in &audit.pages[0].criteria {
            if EnginePlan::primary(&result.criterion_id) != Some(PlanEngine::Human) {
                continue;
            }
            let catalog = RgaaCriteria::all()
                .iter()
                .find(|c| c.id == result.criterion_id)
                .expect("catalog entry");
            assert_eq!(result.classification, catalog.classification);
            checked += 1;
        }
        assert_eq!(checked, 8);
    }

    /// #428: a partial audit must not evaluate, count or report criteria
    /// outside its official 25/50-criterion scope.
    #[test]
    fn rapide_audit_only_assembles_its_25_criteria() {
        // Only the 25 in-scope criteria pass; every other criterion fails.
        // Model estimates are not verified even when all in-scope rows predict Pass.
        let candidates = complete_prediction_set()
            .into_iter()
            .map(|mut result| {
                let in_scope = rgaa_core::AuditType::Rapide.contains(&result.criterion_id);
                result.status = if in_scope {
                    CriterionStatus::Pass
                } else {
                    CriterionStatus::Fail
                };
                result.verified_status = Some(result.status.clone());
                (result.criterion_id.clone(), result)
            })
            .collect::<Vec<_>>();
        let audit = assemble_page_audit(
            "https://example.test".to_owned(),
            None,
            candidates,
            &HashMap::new(),
            0,
            rgaa_core::AuditType::Rapide,
        );

        assert_eq!(audit.audit_type, rgaa_core::AuditType::Rapide);
        assert_eq!(audit.total_criteria, 25);
        assert_eq!(audit.pages[0].criteria.len(), 25);
        assert!(audit.pages[0]
            .criteria
            .iter()
            .all(|c| rgaa_core::AuditType::Rapide.contains(&c.criterion_id)));
        assert!(validate_automatic_verdict_coverage(
            &audit.pages[0].criteria,
            rgaa_core::AuditType::Rapide
        )
        .is_ok());
        // A rapide audit is never a conformity declaration, even at 100 %.
        assert_eq!(audit.etat_conformite, "audit partiel");
        assert_eq!(audit.overall_compliance, 0.0);
        assert_eq!(audit.taux_global, 0.0);
    }

    #[test]
    fn silent_manual_and_partially_automatable_criteria_stay_needs_review() {
        // No candidate at all: every Manuel / PartiallyAutomatable criterion must keep
        // its pre-routing row (NeedsReview with the original justification).
        let audit = assemble_page_audit(
            "https://example.test".to_owned(),
            None,
            Vec::new(),
            &HashMap::new(),
            0,
            rgaa_core::AuditType::Complet,
        );
        let rows = audit.pages[0].criteria.iter().chain(&audit.site_criteria);
        let mut checked = 0;
        for row in rows {
            let expected = if row.classification == Classification::Manuel {
                Some("Manual verification required")
            } else if RgaaCatalog::by_id(&row.criterion_id)
                .is_some_and(|(_, cat)| cat.automatable == Automatable::PartiallyAutomatable)
            {
                Some("Partially automatable — human review required for uncovered portions")
            } else {
                None
            };
            if let Some(justification) = expected {
                checked += 1;
                assert_eq!(
                    row.status,
                    CriterionStatus::NeedsReview,
                    "{}",
                    row.criterion_id
                );
                assert_eq!(
                    row.justification.as_deref(),
                    Some(justification),
                    "{}",
                    row.criterion_id
                );
            }
        }
        assert!(checked > 0);
    }

    #[test]
    fn complementaire_audit_assembles_its_50_criteria_and_complet_all_106() {
        let candidates = complete_prediction_set()
            .into_iter()
            .map(|result| (result.criterion_id.clone(), result))
            .collect::<Vec<_>>();
        for (scope, expected) in [
            (rgaa_core::AuditType::Complementaire, 50),
            (rgaa_core::AuditType::Complet, 106),
        ] {
            let audit = assemble_page_audit(
                "https://example.test".to_owned(),
                None,
                candidates.clone(),
                &HashMap::new(),
                0,
                scope,
            );
            assert_eq!(audit.total_criteria, expected);
            // Site-level criteria are lifted out of the page into `site_criteria`.
            assert_eq!(
                audit.pages[0].criteria.len() + audit.site_criteria.len(),
                expected
            );
            // Without a site comparison, 12.1-12.5 are deliberately left unevaluated
            // (their automatic verdict is cleared), so they are the only gap allowed.
            let missing = validate_automatic_verdict_coverage(&audit.pages[0].criteria, scope)
                .err()
                .map(|error| error.missing_criterion_ids)
                .unwrap_or_default();
            assert!(
                missing
                    .iter()
                    .all(|id| rgaa_core::is_site_level_criterion(id)),
                "{scope:?} scope must be complete on its own criteria, missing {missing:?}"
            );
            if scope.allows_conformity_declaration() {
                assert_ne!(audit.etat_conformite, "audit partiel");
            } else {
                assert_eq!(
                    audit.etat_conformite, "audit partiel",
                    "{scope:?} must not claim conformance"
                );
            }
        }
    }

    #[test]
    fn only_unique_holo_primary_routes_without_a_deterministic_verdict_are_dispatched() {
        let determined = [deterministic_result(
            "1.2",
            CriterionStatus::Fail,
            "axe-core",
        )];

        let candidates = select_holo_candidates(
            rgaa_core::AuditType::Complet,
            &determined,
            LlmCoverage::Owned,
        );
        let ids: std::collections::HashSet<&str> =
            candidates.iter().map(|criterion| criterion.id).collect();

        assert_eq!(candidates.len(), 31);
        assert_eq!(ids.len(), candidates.len());
        assert!(!ids.contains("1.2"));
        assert!(ids.contains("3.1"));
        assert!(!ids.contains("4.2"));
    }

    #[test]
    fn holo_dispatch_respects_the_audit_scope() {
        let candidates = select_holo_candidates(AuditType::Rapide, &[], LlmCoverage::Owned);

        assert!(candidates
            .iter()
            .all(|criterion| AuditType::Rapide.contains(criterion.id)));
        assert!(candidates.len() < EnginePlan::owned_by(PlanEngine::Holo).len());
    }

    #[test]
    fn failed_page_is_retained_with_every_criterion_not_tested() {
        let page = failed_page_result(
            "https://example.test/forms",
            "navigation timed out",
            rgaa_core::AuditType::Complet,
        );

        assert_eq!(page.url, "https://example.test/forms");
        assert_eq!(page.criteria.len(), 106);
        assert!(page.criteria.iter().all(|criterion| {
            criterion.status == CriterionStatus::NotTested
                && criterion.source == "audit-error"
                && criterion
                    .justification
                    .as_deref()
                    .is_some_and(|reason| reason.contains("navigation timed out"))
        }));
    }

    #[test]
    fn automatic_verdict_coverage_requires_every_routed_test_outcome() {
        let error = validate_automatic_verdict_coverage(&[], rgaa_core::AuditType::Complet)
            .expect_err("an empty page result cannot cover the catalog");
        let human_routes = RgaaCriteria::all()
            .iter()
            .filter(|criterion| {
                criterion.classification == Classification::Manuel
                    || EnginePlan::primary(criterion.id) == Some(PlanEngine::Human)
            })
            .count();
        assert_eq!(
            error.missing_criterion_ids.len(),
            RgaaCriteria::count() - human_routes
        );
        assert!(error.missing_criterion_ids.iter().any(|id| id == "1.1"));
    }

    #[test]
    fn complete_routes_require_deterministic_test_evidence() {
        let mut results = complete_prediction_set();
        assert!(
            validate_automatic_verdict_coverage(&results, rgaa_core::AuditType::Complet).is_ok()
        );

        // 4.3 et non 5.7 : 5.7 est sorti de la couverture complète (#371 : aucune règle
        // ne vérifie la cohérence scope/role, en plus du défaut d'infrastructure). 4.3
        // l'est toujours, avec deux tests, ce qui garde au test son objet.
        let result = results
            .iter_mut()
            .find(|result| result.criterion_id == "4.3")
            .expect("criterion 4.3 exists");
        result.tests[0].source = "agent-estimate".into();

        let error = validate_automatic_verdict_coverage(&results, rgaa_core::AuditType::Complet)
            .expect_err("model estimates alone cannot close a complete route");
        assert_eq!(error.missing_criterion_ids, vec!["4.3"]);
    }

    #[test]
    fn aggregate_failure_without_a_test_key_keeps_the_audit_incomplete() {
        let mut results = complete_prediction_set();
        // 4.3 et non 5.7 : 5.7 est sorti de la couverture complète (#371).
        let result = results
            .iter_mut()
            .find(|result| result.criterion_id == "4.3")
            .expect("criterion 4.3 exists");
        result.status = CriterionStatus::Fail;

        let error = validate_automatic_verdict_coverage(&results, rgaa_core::AuditType::Complet)
            .expect_err("aggregate failure does not identify a test key");
        assert!(error.missing_criterion_ids.iter().any(|id| id == "4.3"));
    }

    #[test]
    fn machine_routed_criteria_need_an_automatic_prediction() {
        let mut results = complete_prediction_set();
        results
            .iter_mut()
            .find(|result| result.criterion_id == "1.1")
            .expect("criterion 1.1 exists")
            .automated_verdict = None;

        let error = validate_automatic_verdict_coverage(&results, rgaa_core::AuditType::Complet)
            .expect_err("missing model output must stay incomplete");
        assert_eq!(error.missing_criterion_ids, vec!["1.1"]);
    }

    #[test]
    // 4.3 et non 1.1 ni 5.7 : 1.1 est sorti de la couverture complète (#366), 5.7 aussi
    // (#371). 4.3 l'est toujours, avec deux tests, ce qui garde au test son objet : un
    // `Pass` de mécanisme complet matérialise une route par test.
    fn complete_mechanism_pass_materializes_routes_but_failure_does_not_guess_test_keys() {
        let mut results: HashMap<String, CriterionResult> = HashMap::new();
        let pass = deterministic_result("4.3", CriterionStatus::Pass, "axe-core");
        results.insert("4.3".into(), pass);
        let fail = deterministic_result("1.2", CriterionStatus::Fail, "gap-fix");
        results.insert("1.2".into(), fail);

        attach_complete_mechanism_passes(results.values_mut());

        assert_eq!(results["4.3"].tests.len(), 2);
        assert!(results["4.3"]
            .tests
            .iter()
            .all(|test| { test.status == CriterionStatus::Pass && test.source == "axe-core" }));
        assert!(results["1.2"].tests.is_empty());
    }

    /// #252 theme 10: a mechanism only counts at runtime if its `{prefix}-{criterion}` id is
    /// in the route of each test it decides; otherwise `admit_routed_results` drops it.
    #[test]
    fn theme_10_mechanisms_are_routed_to_the_tests_they_decide() {
        for (criterion, test, ids) in [
            ("10.4", "1", &["gapfix-10-4"][..]),
            ("10.4", "2", &["axe-10-4", "gapfix-10-4"][..]),
            ("10.12", "1", &["axe-10-12", "gapfix-10-12"][..]),
        ] {
            let route = EnginePlan::route_test(criterion, test).expect("route exists");
            for id in ids {
                assert!(
                    route.mechanisms.iter().any(|m| m == id),
                    "{criterion}/{test}: {id}"
                );
            }
            assert_eq!(route.coverage, CoverageLevel::Partial, "{criterion}/{test}");
        }
        for criterion in ["10.4", "10.12"] {
            assert!(criterion_has_routed_mechanism(
                criterion,
                &mechanism_id("gapfix", criterion)
            ));
            assert!(routed_gap_fix_snippets().contains_key(criterion));
        }
    }

    #[test]
    fn route_plan_controls_mechanism_dispatch_and_result_admission() {
        assert!(criterion_has_routed_mechanism("1.1", "axe-1-1"));
        assert!(!criterion_has_routed_mechanism("1.2", "axe-1-2"));
        assert!(criterion_has_routed_mechanism("1.2", "gapfix-1-2"));
        for criterion in ["5.1", "5.5", "8.1", "8.9", "9.4", "11.6", "11.11"] {
            let id = mechanism_id("gapfix", criterion);
            assert!(criterion_has_routed_mechanism(criterion, &id), "{id}");
        }
        assert!(criterion_has_routed_mechanism("5.4", "axe-5-4"));
        assert!(criterion_has_routed_mechanism("5.4", "gapfix-5-4"));

        let admitted = admit_routed_results(
            [
                (
                    "1.1".to_string(),
                    deterministic_result("1.1", CriterionStatus::Fail, "axe-core"),
                ),
                (
                    "1.2".to_string(),
                    deterministic_result("1.2", CriterionStatus::Fail, "axe-core"),
                ),
            ],
            "axe",
        );
        assert_eq!(admitted.len(), 1);
        assert!(admitted.contains_key("1.1"));

        let snippets = routed_gap_fix_snippets();
        assert!(snippets.contains_key("1.1"));
        assert!(snippets.contains_key("1.2"));
        assert!(
            snippets.contains_key("10.1"),
            "10.1 est routé depuis gapfix-10-1"
        );
        assert!(!snippets.contains_key("1.9"));
        assert!(criterion_has_routed_mechanism(
            "12.8",
            "probe-12-8-tab-order"
        ));
        assert!(criterion_has_routed_mechanism(
            "12.9",
            "probe-12-9-keyboard-trap"
        ));
    }

    #[test]
    fn browser_probes_are_skipped_when_their_criteria_are_out_of_scope() {
        assert!(!mechanism_is_routed_for_audit(
            AuditType::Rapide,
            "13.1",
            "probe-13-1-script-redirect"
        ));
        assert!(mechanism_is_routed_for_audit(
            AuditType::Complementaire,
            "13.1",
            "probe-13-1-script-redirect"
        ));
        assert!(!mechanism_is_routed_for_audit(
            AuditType::Complementaire,
            "13.2",
            "probe-13-2-popup-hook"
        ));
    }

    #[test]
    fn transverse_target_budget_is_applied_per_page() {
        let pages: Vec<_> = ["a", "b"]
            .into_iter()
            .map(|url| {
                let mut criterion = deterministic_result("1.1", CriterionStatus::Fail, "axe-core");
                criterion.violations.push(rgaa_core::Violation {
                    rule_id: "image-alt".into(),
                    impact: "serious".into(),
                    description: "Missing alt".into(),
                    nodes_affected: 40,
                    nodes: Vec::new(),
                    targets: (0..40)
                        .map(|index| {
                            Some(rgaa_core::ViolationTarget {
                                page_url: None,
                                selector: format!("img:nth-child({index})"),
                            })
                        })
                        .collect(),
                });
                PageResult {
                    url: url.into(),
                    title: None,
                    criteria: vec![criterion],
                    compliance_rate: 0.0,
                    crawl_depth: 0,
                }
            })
            .collect();

        let targets = transverse_target_selectors_by_url(&pages, AuditType::Complet);
        assert_eq!(
            targets["a"].len(),
            rgaa_obscura::MAX_TRANSVERSE_TARGETS_PER_PAGE
        );
        assert_eq!(
            targets["b"].len(),
            rgaa_obscura::MAX_TRANSVERSE_TARGETS_PER_PAGE
        );
    }

    #[test]
    fn multi_page_audit_is_complete_only_when_every_page_passes_coverage_gate() {
        let complete = PageResult {
            url: "https://example.test/complete".into(),
            title: None,
            criteria: complete_prediction_set(),
            compliance_rate: 0.0,
            crawl_depth: 0,
        };
        let mut incomplete = complete.clone();
        incomplete.url = "https://example.test/incomplete".into();
        incomplete
            .criteria
            .iter_mut()
            .find(|result| result.criterion_id == "4.3")
            .expect("criterion 4.3 exists")
            .automated_verdict = None;

        let scope = rgaa_core::AuditType::Complet;
        assert!(pages_have_complete_automatic_coverage(
            std::slice::from_ref(&complete),
            scope
        ));
        assert!(pages_have_complete_automatic_coverage(
            &[complete.clone(), complete.clone()],
            scope
        ));
        assert!(!pages_have_complete_automatic_coverage(
            &[complete, incomplete],
            scope
        ));
        assert!(!pages_have_complete_automatic_coverage(&[], scope));
    }

    #[test]
    fn keyed_site_failure_preserves_model_pass_and_is_counted_as_deterministic() {
        let mut results = complete_prediction_set();
        let result = results
            .iter_mut()
            .find(|result| result.criterion_id == "12.1")
            .expect("criterion 12.1 exists");
        let site_failure = site_comparison::SiteCriterionObservation {
            criterion_id: "12.1",
            status: CriterionStatus::Fail,
            details: "one observed page lacks a navigation system".into(),
            sampled_pages: 2,
            failed_pages: 0,
            sample_complete: true,
        };

        record_site_comparison_evidence(result, &site_failure);

        assert_eq!(result.status, CriterionStatus::Fail);
        assert_eq!(result.verified_status, Some(CriterionStatus::Fail));
        assert_eq!(
            result.automated_verdict,
            Some(rgaa_core::AutomatedVerdict::Pass)
        );
        assert!(result.verdict_basis.contains(&VerdictBasis::Deterministic));
        assert!(result
            .considered_sources
            .contains(&"site-comparison".into()));
        assert!(result.tests.iter().any(|outcome| {
            outcome.test_key == "1"
                && outcome.source == "site-comparison"
                && outcome.status == CriterionStatus::Fail
        }));
        assert_eq!(
            rgaa_core::reduce_test_outcomes(&result.tests, &["1".to_string()]),
            Some(CriterionStatus::Fail)
        );
        assert!(
            validate_automatic_verdict_coverage(&results, rgaa_core::AuditType::Complet).is_ok()
        );
    }

    #[test]
    fn unkeyed_site_failure_for_multi_test_criterion_keeps_coverage_incomplete() {
        let mut results = complete_prediction_set();
        let result = results
            .iter_mut()
            .find(|result| result.criterion_id == "12.4")
            .expect("criterion 12.4 exists");
        let site_failure = site_comparison::SiteCriterionObservation {
            criterion_id: "12.4",
            status: CriterionStatus::Fail,
            details: "site-wide sitemap placement signatures differ".into(),
            sampled_pages: 2,
            failed_pages: 0,
            sample_complete: true,
        };

        record_site_comparison_evidence(result, &site_failure);

        assert_eq!(result.status, CriterionStatus::Fail);
        assert_eq!(
            result.automated_verdict,
            Some(rgaa_core::AutomatedVerdict::Pass)
        );
        assert!(!result
            .tests
            .iter()
            .any(|outcome| outcome.source == "site-comparison"));
        let error = validate_automatic_verdict_coverage(&results, rgaa_core::AuditType::Complet)
            .expect_err("an unkeyed site failure cannot be closed by model rows");
        assert!(error.missing_criterion_ids.contains(&"12.4".to_string()));
    }

    #[test]
    fn site_needs_review_does_not_block_an_existing_mechanism_failure() {
        let mut results = complete_prediction_set();
        let result = results
            .iter_mut()
            .find(|result| result.criterion_id == "12.4")
            .expect("criterion 12.4 exists");
        result.status = CriterionStatus::Fail;
        result.source = "gap-fix".into();
        result.considered_sources.push("gap-fix".into());
        let site_review = site_comparison::SiteCriterionObservation {
            criterion_id: "12.4",
            status: CriterionStatus::NeedsReview,
            details: "target relevance still requires review".into(),
            sampled_pages: 2,
            failed_pages: 0,
            sample_complete: true,
        };

        record_site_comparison_evidence(result, &site_review);

        assert_eq!(result.status, CriterionStatus::Fail);
        assert!(result
            .considered_sources
            .contains(&"site-comparison".into()));
        assert!(result
            .justification
            .as_deref()
            .is_some_and(|text| text.contains("Site-level comparison returned NeedsReview:")));
        assert!(
            validate_automatic_verdict_coverage(&results, rgaa_core::AuditType::Complet).is_ok()
        );
    }

    #[test]
    fn deterministic_na_updates_verified_status_without_replacing_model_prediction() {
        let mut result =
            deterministic_result("4.2", CriterionStatus::NeedsReview, "agent-estimate");
        result.automated_verdict = Some(rgaa_core::AutomatedVerdict::Fail);
        result.verdict_basis = vec![VerdictBasis::ModelEstimate];

        mark_deterministically_not_applicable(&mut result);

        assert_eq!(result.status, CriterionStatus::NotApplicable);
        assert_eq!(result.verified_status, Some(CriterionStatus::NotApplicable));
        assert_eq!(
            result.automated_verdict,
            Some(rgaa_core::AutomatedVerdict::Fail)
        );
        assert!(result.verdict_basis.contains(&VerdictBasis::Deterministic));
        assert_eq!(result.tests.len(), RgaaCatalog::tests("4.2").unwrap().len());
    }

    #[test]
    fn deterministic_na_never_erases_a_failure_or_a_human_decision() {
        let mut failed = deterministic_result("1.2", CriterionStatus::Fail, "axe-core");
        mark_deterministically_not_applicable(&mut failed);
        assert_eq!(failed.status, CriterionStatus::Fail);
        assert_eq!(failed.verified_status, None);
        assert!(failed.tests.is_empty());

        let mut reviewed = deterministic_result("1.2", CriterionStatus::Pass, "manual");
        reviewed.verified_status = Some(CriterionStatus::Pass);
        reviewed.review_events.push(rgaa_core::ReviewEvent {
            status: CriterionStatus::Pass,
            author: "auditor".into(),
            reviewed_at: "2026-11-30T09:00:00Z".into(),
            reason: "field is labelled".into(),
            evidence: vec![rgaa_core::EvidenceRef::new("dom", "sha256:test")],
        });
        mark_deterministically_not_applicable(&mut reviewed);
        assert_eq!(reviewed.status, CriterionStatus::Pass);
        assert_eq!(reviewed.verified_status, Some(CriterionStatus::Pass));
    }

    #[test]
    fn model_estimates_never_close_a_complete_route() {
        let estimate = TestOutcome {
            test_key: "1".into(),
            status: CriterionStatus::Pass,
            source: "agent-estimate".into(),
            evidence: None,
        };
        assert!(!outcome_is_allowed(&estimate, CoverageLevel::Complete));
        // A partial route may record the estimate as an automatic verdict,
        // but aggregation still requires proof or a human decision.
        assert!(outcome_is_allowed(&estimate, CoverageLevel::Partial));
    }

    #[test]
    fn manual_and_unsupported_tests_do_not_require_automatic_evidence() {
        let manual = RgaaCriteria::all()
            .iter()
            .find(|criterion| criterion.classification == Classification::Manuel)
            .expect("a manual criterion exists");
        let human = EnginePlan::owned_by(PlanEngine::Human)
            .first()
            .copied()
            .expect("a human-owned criterion exists");
        // 1.3 is Holo-owned (not human-owned) yet every one of its test routes
        // has no mechanism: the route itself is the human-review decision.
        let unsupported = EnginePlan::route_test("1.3", "1")
            .filter(|route| route.requires_human_review())
            .map(|_| "1.3")
            .expect("1.3 has only human-review routes");

        let mut results = complete_prediction_set();
        for id in [manual.id, human, unsupported] {
            let result = results
                .iter_mut()
                .find(|result| result.criterion_id == id)
                .expect("criterion exists");
            result.automated_verdict = None;
            result.tests.clear();
        }

        validate_automatic_verdict_coverage(&results, AuditType::Complet)
            .expect("human-owned routes need no automatic evidence");
    }

    #[test]
    fn failed_persistence_turns_a_successful_audit_into_a_failure() {
        let failed =
            outcome_after_persistence("https://example.test", Ok(42), Some(Err("disk full")));
        assert_eq!(
            failed,
            Err("failed to save audit for https://example.test: disk full".into())
        );
        assert_eq!(
            outcome_after_persistence("u", Ok(42), None::<Result<(), &str>>),
            Ok(42)
        );
        assert_eq!(
            outcome_after_persistence("u", Ok(42), Some(Ok::<(), &str>(()))),
            Ok(42)
        );
        assert_eq!(
            outcome_after_persistence::<i32, &str>(
                "u",
                Err("boom".to_owned()),
                None::<Result<(), &str>>,
            ),
            Err("boom".to_owned())
        );
    }

    #[test]
    fn site_state_is_incomplete_until_every_applicable_test_is_decided() {
        let mut reviewed =
            deterministic_result("1.2", CriterionStatus::NeedsReview, "agent-estimate");
        reviewed.verified_status = Some(CriterionStatus::Pass);
        reviewed.review_required = true;
        reviewed.review_events.push(rgaa_core::ReviewEvent {
            status: CriterionStatus::Pass,
            author: "auditor".into(),
            reviewed_at: "2026-11-30T09:00:00Z".into(),
            reason: "test performed".into(),
            evidence: vec![rgaa_core::EvidenceRef::new("dom", "sha256:review")],
        });
        reviewed.automated_verdict = Some(rgaa_core::AutomatedVerdict::Fail);
        let mut pages = vec![PageResult {
            url: "https://example.test".into(),
            title: None,
            criteria: vec![
                {
                    let mut result = deterministic_result("1.1", CriterionStatus::Pass, "axe-core");
                    result
                        .evidence
                        .push(rgaa_core::EvidenceRef::new("test", "sha256:pass"));
                    result
                },
                reviewed,
            ],
            compliance_rate: 100.0,
            crawl_depth: 0,
        }];
        let (rate, _, state) = aggregate_site_compliance(&pages);
        assert_eq!(rate, 100.0, "the human-reviewed 1.2 is counted as C");
        assert_eq!(state, "incomplet", "1.1 has no proof for its tests");

        pages[0].criteria[0].tests = RgaaCatalog::tests("1.1")
            .map(|tests| {
                tests
                    .keys()
                    .map(|key| TestOutcome {
                        test_key: key.clone(),
                        status: CriterionStatus::Pass,
                        source: "axe-core".into(),
                        evidence: Some("sha256:test".into()),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let (_, _, state) = aggregate_site_compliance(&pages);
        assert_eq!(
            state, "totale",
            "human decision plus deterministic proof closes the site"
        );
        assert_eq!(
            pages[0].criteria[1].automated_verdict,
            Some(rgaa_core::AutomatedVerdict::Fail),
            "reviewing a criterion must not rewrite the automatic prediction"
        );
    }

    #[test]
    fn unresolved_review_keeps_a_site_incomplete_at_one_hundred_percent() {
        let mut automatic = deterministic_result("1.1", CriterionStatus::Pass, "axe-core");
        automatic.evidence = vec![rgaa_core::EvidenceRef::new("test", "sha256:pass")];
        let pages = vec![PageResult {
            url: "https://example.test".into(),
            title: None,
            criteria: vec![
                automatic,
                deterministic_result("1.2", CriterionStatus::NeedsReview, "agent-estimate"),
            ],
            compliance_rate: 100.0,
            crawl_depth: 0,
        }];
        let (rate, _, state) = aggregate_site_compliance(&pages);
        assert_eq!(rate, 100.0);
        assert_eq!(
            state, "incomplet",
            "an unresolved 1.2 blocks the legal state"
        );
    }

    #[test]
    fn human_reviewed_failure_counts_in_global_rate() {
        let mut automatic = deterministic_result("1.1", CriterionStatus::Pass, "axe-core");
        automatic.evidence = vec![rgaa_core::EvidenceRef::new("dom", "sha256:auto")];
        let mut manual = deterministic_result("1.2", CriterionStatus::Fail, "manual");
        manual.classification = Classification::Manuel;
        manual.review_required = true;
        manual.review_events.push(rgaa_core::ReviewEvent {
            status: CriterionStatus::Fail,
            author: "auditor".into(),
            reviewed_at: "2026-11-30T09:00:00Z".into(),
            reason: "alternative missing".into(),
            evidence: vec![rgaa_core::EvidenceRef::new("dom", "sha256:manual")],
        });
        let page = PageResult {
            url: "https://example.test".into(),
            title: None,
            criteria: vec![automatic, manual],
            compliance_rate: 0.0,
            crawl_depth: 0,
        };
        let pages = [page];
        let (rate, _, _) = aggregate_site_compliance(&pages);
        assert_eq!(rate, 50.0);
        assert!(!audit_scope_is_complete(&pages, AuditType::Complet));
    }

    #[test]
    fn valid_human_review_closes_automated_tests_that_remain_unresolved() {
        let mut criteria = complete_decision_set();
        {
            let reviewed = criteria
                .iter_mut()
                .find(|result| result.criterion_id == "1.2")
                .expect("criterion 1.2 exists");
            reviewed.automated_verdict = None;
            for outcome in &mut reviewed.tests {
                outcome.status = CriterionStatus::NeedsReview;
                outcome.evidence = None;
            }
        }
        let pages = [PageResult {
            url: "https://example.test".into(),
            title: None,
            criteria: criteria.clone(),
            compliance_rate: 100.0,
            crawl_depth: 0,
        }];
        assert!(!audit_scope_is_complete(&pages, AuditType::Complet));

        criteria
            .iter_mut()
            .find(|result| result.criterion_id == "1.2")
            .expect("criterion 1.2 exists")
            .review_events
            .push(rgaa_core::ReviewEvent {
                status: CriterionStatus::Pass,
                author: "auditor".into(),
                reviewed_at: "2026-11-30T11:00:00Z".into(),
                reason: "manual review resolves the remaining checks".into(),
                evidence: vec![rgaa_core::EvidenceRef::new("dom", "sha256:reviewed")],
            });
        let pages = [PageResult {
            url: "https://example.test".into(),
            title: None,
            criteria,
            compliance_rate: 100.0,
            crawl_depth: 0,
        }];
        assert!(audit_scope_is_complete(&pages, AuditType::Complet));
    }

    #[test]
    fn human_owned_not_applicable_requires_a_human_review_event() {
        let mut criteria = complete_decision_set();
        {
            let human = criteria
                .iter_mut()
                .find(|result| result.criterion_id == "4.2")
                .expect("criterion 4.2 exists");
            human.status = CriterionStatus::Fail;
            human.review_events.clear();
            assert!(
                criterion_has_decision(human),
                "a verified failure remains a decision"
            );
            human.status = CriterionStatus::NotApplicable;
        }
        let pages = [PageResult {
            url: "https://example.test".into(),
            title: None,
            criteria: criteria.clone(),
            compliance_rate: 100.0,
            crawl_depth: 0,
        }];
        assert!(!audit_scope_is_complete(&pages, AuditType::Complet));

        criteria
            .iter_mut()
            .find(|result| result.criterion_id == "4.2")
            .expect("criterion 4.2 exists")
            .review_events
            .push(rgaa_core::ReviewEvent {
                status: CriterionStatus::NotApplicable,
                author: "auditor".into(),
                reviewed_at: "2026-11-30T11:00:00Z".into(),
                reason: "confirmed not applicable".into(),
                evidence: vec![rgaa_core::EvidenceRef::new("dom", "sha256:reviewed")],
            });
        let pages = [PageResult {
            url: "https://example.test".into(),
            title: None,
            criteria,
            compliance_rate: 100.0,
            crawl_depth: 0,
        }];
        assert!(audit_scope_is_complete(&pages, AuditType::Complet));
    }

    #[test]
    fn reviewed_transverse_reference_completes_source_page_and_sparse_virtual_page() {
        let mut criteria = complete_decision_set();
        let mut transverse_criterion = criteria
            .iter()
            .find(|criterion| criterion.criterion_id == "1.1")
            .expect("criterion 1.1 exists")
            .clone();
        let mut pending_transverse = transverse_criterion.clone();
        pending_transverse.status = CriterionStatus::NeedsReview;
        pending_transverse.review_required = true;
        pending_transverse.review_events.clear();
        let pending_page = PageResult {
            url: rgaa_core::TRANSVERSE_PAGE_URL.into(),
            title: None,
            criteria: vec![pending_transverse],
            compliance_rate: 0.0,
            crawl_depth: 0,
        };
        let complete_source = PageResult {
            url: "https://example.test".into(),
            title: None,
            criteria: criteria.clone(),
            compliance_rate: 100.0,
            crawl_depth: 0,
        };
        assert!(!audit_scope_is_complete(
            &[complete_source.clone(), pending_page],
            AuditType::Complet
        ));
        transverse_criterion.review_required = false;
        transverse_criterion
            .review_events
            .push(rgaa_core::ReviewEvent {
                status: CriterionStatus::Pass,
                author: "auditor".into(),
                reviewed_at: "2026-12-03T10:00:00Z".into(),
                reason: "shared header reviewed".into(),
                evidence: vec![rgaa_core::EvidenceRef::new("dom", "sha256:header")],
            });
        let reference = criteria
            .iter_mut()
            .find(|criterion| criterion.criterion_id == "1.1")
            .expect("criterion 1.1 exists");
        reference.status = CriterionStatus::NeedsReview;
        reference.source = rgaa_core::TRANSVERSE_REFERENCE_SOURCE.into();
        reference.automated_verdict = None;
        reference.verdict_basis.clear();
        reference.evidence.clear();
        reference.tests.clear();
        reference.review_required = false;
        reference.review_events.clear();

        let source = PageResult {
            url: "https://example.test".into(),
            title: None,
            criteria,
            compliance_rate: 100.0,
            crawl_depth: 0,
        };
        let transverse = PageResult {
            url: rgaa_core::TRANSVERSE_PAGE_URL.into(),
            title: None,
            criteria: vec![transverse_criterion],
            compliance_rate: 100.0,
            crawl_depth: 0,
        };
        assert!(!audit_scope_is_complete(
            std::slice::from_ref(&source),
            AuditType::Complet
        ));
        assert!(audit_scope_is_complete(
            &[source, transverse],
            AuditType::Complet
        ));
    }
}
