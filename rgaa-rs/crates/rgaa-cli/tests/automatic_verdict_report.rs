use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use chrono::Utc;
use rgaa_agent::agent::RgaaAgent;
use rgaa_agent::config::AgentConfig;
use rgaa_cli::commands::report::{run as render_cli_report, ReportArgs};
use rgaa_cli::commands::review::apply_review;
use rgaa_cli::commands::CommonArgs;
use rgaa_core::test_plan::{CoverageLevel, TestRoutePlan};
use rgaa_core::{
    AuditBundle, AuditResult, AuditType, Classification, CriterionResult, CriterionStatus,
    RgaaCatalog, RgaaCriteria, TestOutcome, VerdictBasis, Violation,
};
use rgaa_orchestrator::pipeline::{
    assemble_page_audit, assemble_site_audit, validate_automatic_verdict_coverage,
};
use rgaa_report::ReportFormat;

/// A bounded local OpenAI-compatible endpoint. Its response uses the real
/// Task 4 batch JSON contract and is consumed by the unchanged agent parser.
struct MockProvider {
    stop: Arc<AtomicBool>,
    requests: Arc<AtomicUsize>,
    server: Option<JoinHandle<()>>,
    base_url: String,
}

impl MockProvider {
    fn start(response: String, status: u16) -> Self {
        Self::start_content(serde_json::Value::String(response), status)
    }

    /// As [`Self::start`], with `message.content` given as raw JSON, e.g. the
    /// block list Mistral Large 4 returns.
    fn start_content(content: serde_json::Value, status: u16) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("local mock should bind");
        listener
            .set_nonblocking(true)
            .expect("local mock should be nonblocking");
        let address = listener.local_addr().expect("local address");
        let stop = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(AtomicUsize::new(0));
        let thread_stop = Arc::clone(&stop);
        let thread_requests = Arc::clone(&requests);
        let server = thread::spawn(move || {
            while !thread_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        thread_requests.fetch_add(1, Ordering::Relaxed);
                        let _ = serve_completion(stream, &content, status);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            stop,
            requests,
            server: Some(server),
            base_url: format!("http://{address}/v1"),
        }
    }

    fn request_count(&self) -> usize {
        self.requests.load(Ordering::Relaxed)
    }
}

impl Drop for MockProvider {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
    }
}

fn serve_completion(
    mut stream: TcpStream,
    content: &serde_json::Value,
    status: u16,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut request = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        request.extend_from_slice(&chunk[..read]);
        if let Some(header_end) = request.windows(4).position(|window| window == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&request[..header_end]);
            let body_len = headers
                .lines()
                .find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            if request.len() >= header_end + 4 + body_len {
                break;
            }
        }
    }

    let body = serde_json::json!({
        "id": "mock-completion",
        "object": "chat.completion",
        "model": "mock-model",
        "created": 0,
        "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2},
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": content},
            "finish_reason": "stop"
        }]
    })
    .to_string();
    let reason = if status == 200 { "OK" } else { "Unavailable" };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

fn provider_response() -> String {
    let routes = TestRoutePlan::builtin();
    let items: Vec<_> = RgaaCriteria::all()
        .iter()
        .map(|criterion| {
            let tests: Vec<_> = routes
                .routes()
                .iter()
                .filter(|route| {
                    route.criterion_id == criterion.id && route.fallback == "holo_estimate"
                })
                .map(|route| {
                    serde_json::json!({
                        "test_key": route.test_key,
                        "verdict": "pass",
                        "justification": "mock model observed the supplied page context"
                    })
                })
                .collect();
            serde_json::json!({
                "criterion_id": criterion.id,
                "tests": tests,
                "verdict": "pass",
                "justification": "mock automatic estimate",
                "confidence": if criterion.id == "1.1" { 0.25 } else { 0.82 },
                "review_required": true,
                "evidence": []
            })
        })
        .collect();
    serde_json::to_string(&items).expect("response JSON")
}

fn test_agent(base_url: String) -> AgentConfig {
    AgentConfig {
        provider: "local-mock".to_owned(),
        base_url,
        api_key: "mock-only".to_owned(),
        model: "mock-model".to_owned(),
        model_tactical: "mock-model".to_owned(),
        model_reasoning: "mock-model".to_owned(),
        tactical_rpm: 0,
        reasoning_rpm: 0,
        agent_concurrency: 4,
        timeout: Duration::from_secs(5),
        ..AgentConfig::default()
    }
}

fn page_context(url: &str) -> rgaa_holo::PageContext {
    rgaa_holo::PageContext {
        title: Some(format!("Mock audit page {url}")),
        lang: Some("fr".to_owned()),
        headings: vec![],
        images: vec![],
        iframes: vec![],
        links: vec![],
        forms: vec![],
        media: vec![],
        navigation: vec![],
        tables: vec![],
    }
}

/// Applies route-owned deterministic tests to the provider's actual estimates.
/// Complete routes are tested by the deterministic fake; partial routes retain
/// the Task 4 estimate and evidence gap.
fn deterministic_route_candidate(
    estimate: &CriterionResult,
    finding: Option<(&str, &str)>,
) -> Option<CriterionResult> {
    let route_plan = TestRoutePlan::builtin();
    let mut deterministic = estimate.clone();
    deterministic.source = "axe-core".to_owned();
    deterministic.status = if finding.is_some() {
        CriterionStatus::Fail
    } else {
        CriterionStatus::NeedsReview
    };
    deterministic.automated_verdict = None;
    deterministic.raw_confidence = None;
    deterministic.confidence = None;
    deterministic.confidence_calibration_version = None;
    deterministic.verdict_basis = vec![VerdictBasis::Axe];
    deterministic.evidence.clear();
    deterministic.review_required = false;
    deterministic.review_reason = None;
    deterministic.verified_status = None;
    deterministic.tests.clear();
    deterministic.violations.clear();

    for route in route_plan
        .routes()
        .iter()
        .filter(|route| route.criterion_id == estimate.criterion_id)
    {
        if route.coverage == CoverageLevel::Complete {
            let failed = finding.is_some_and(|(key, _)| key == route.test_key);
            deterministic.tests.push(TestOutcome {
                test_key: route.test_key.clone(),
                status: if failed {
                    CriterionStatus::Fail
                } else {
                    CriterionStatus::Pass
                },
                source: "axe-core".to_owned(),
                evidence: Some("deterministic mock observed the test target".to_owned()),
            });
        }
    }
    if let Some((test_key, description)) = finding {
        deterministic.violations.push(Violation {
            rule_id: "mock-deterministic-finding".to_owned(),
            impact: "serious".to_owned(),
            description: description.to_owned(),
            nodes_affected: 1,
            nodes: vec![],
            targets: vec![],
        });
        debug_assert!(deterministic
            .tests
            .iter()
            .any(|test| { test.test_key == test_key && test.status == CriterionStatus::Fail }));
    }

    (!deterministic.tests.is_empty()).then_some(deterministic)
}

fn chosen_finding_route() -> (String, String) {
    let route = TestRoutePlan::builtin()
        .routes()
        .iter()
        .find(|route| route.coverage == CoverageLevel::Complete)
        .expect("catalog has a complete route");
    (route.criterion_id.clone(), route.test_key.clone())
}

/// A criterion no complete mechanism can decide on its own.
///
/// The provider-outage fixture needs one of these. When the provider fails for
/// a criterion a complete mechanism *can* close, the surviving deterministic
/// evidence legitimately backfills `automated_verdict` inside `merge_candidates`,
/// and the audit is complete after all — which is correct behaviour, not the leak
/// this test guards against. Only a criterion whose every route is a partial
/// observation plus the `holo_estimate` fallback leaves a real hole behind.
///
/// `1.1` is not such a criterion: it is also the first criterion with a complete
/// route, so a deterministic candidate is injected for it and backfills the
/// verdict. Hardcoding a replacement id would re-couple this fixture to the plan
/// the same way, so derive it from `coverage` instead.
fn chosen_provider_only_criterion() -> rgaa_core::Criterion {
    let plan = TestRoutePlan::builtin();
    RgaaCriteria::all()
        .iter()
        .find(|criterion| {
            !plan.routes().iter().any(|route| {
                route.criterion_id == criterion.id && route.coverage == CoverageLevel::Complete
            })
        })
        .cloned()
        .expect("catalog has a criterion with no complete route")
}

fn assert_cli_report_does_not_claim_conformance(audit: &AuditResult) {
    let directory = tempfile::tempdir().expect("temporary report directory");
    let input = directory.path().join("audit-bundle.json");
    let output = directory.path().join("report.html");
    let mut bundle = AuditBundle::try_from(audit.clone()).unwrap();
    // The current conversion stores each violation at both bundle and page
    // scope, while validation requires finding IDs to be unique globally.
    // Keep the page-scoped copies that the HTML renderer uses.
    bundle.findings.clear();
    let bundle_json = serde_json::to_vec(&bundle).expect("bundle JSON");
    let expected_audit_state = if audit.audit_complete {
        "Audit automatique complet"
    } else {
        "Audit automatique incomplet"
    };
    if !audit.audit_complete {
        let serialized_bundle: serde_json::Value =
            serde_json::from_slice(&bundle_json).expect("serialized bundle should be JSON");
        assert_eq!(serialized_bundle["audit_complete"], false);
    }
    std::fs::write(&input, bundle_json).expect("bundle fixture should be written");
    let expected_coverage = format!("{:.1}%", audit.automatic_verdict_coverage_percent);
    let native_html = rgaa_report::render(&bundle, ReportFormat::Html)
        .expect("native report renderer should succeed");
    assert!(native_html.contains(&expected_coverage));
    assert!(native_html.contains("Non Conforme"));
    assert!(native_html.contains(expected_audit_state));
    assert!(!native_html.contains("status-badge pass\">Conforme</span>"));

    let exit = render_cli_report(ReportArgs {
        common: CommonArgs {
            config: None,
            output: Some(output.clone()),
            format: Some("html".to_owned()),
            log_file: None,
        },
        input,
        marque: None,
        pdf: None,
    })
    .expect("CLI report renderer should succeed");
    assert_eq!(exit, 0);
    let html = std::fs::read_to_string(output).expect("HTML report should be written");
    assert!(html.contains("Couverture des verdicts automatiques"));
    assert!(html.contains("Conformité vérifiée"));
    assert!(html.contains(&expected_coverage));
    assert!(html.contains("Non Conforme"));
    assert!(html.contains(expected_audit_state));
    assert!(!html.contains("status-badge pass\">Conforme</span>"));
}

#[tokio::test]
async fn four_page_mock_audit_keeps_predictions_evidence_and_human_review_separate() {
    let provider = MockProvider::start(provider_response(), 200);
    let agent = RgaaAgent::new(&test_agent(provider.base_url.clone()))
        .await
        .expect("agent should use the local mock endpoint");
    let (finding_criterion, finding_key) = chosen_finding_route();
    let urls = [
        "https://example.test/",
        "https://example.test/contact",
        "https://example.test/services",
        "https://example.test/accessibilite",
    ];
    let mut pages = Vec::new();

    for (page_index, url) in urls.iter().enumerate() {
        let estimates = agent
            .run_automatic_estimates(RgaaCriteria::all(), &page_context(url), &[])
            .await;
        assert_eq!(estimates.len(), 106, "every catalog ID should be returned");
        let mut candidates = Vec::with_capacity(212);
        for criterion in RgaaCriteria::all() {
            let estimate = estimates
                .get(criterion.id)
                .expect("the agent returns every requested criterion")
                .clone();
            assert!(estimate.automated_verdict.is_some(), "{}", criterion.id);
            if criterion.id == "1.1" {
                assert_eq!(estimate.raw_confidence, Some(0.25));
                assert!(estimate.review_required);
            }
            let finding = (page_index == 0 && criterion.id == finding_criterion)
                .then_some((finding_key.as_str(), "mock deterministic failure"));
            candidates.push((criterion.id.to_owned(), estimate.clone()));
            if let Some(deterministic) = deterministic_route_candidate(&estimate, finding) {
                candidates.push((criterion.id.to_owned(), deterministic));
            }
        }

        let mut na_map = std::collections::HashMap::new();
        if page_index == 0 {
            na_map.insert("4.2", false);
        }
        let mut page_audit = assemble_page_audit(
            (*url).to_owned(),
            Some(format!("Mock page {page_index}")),
            candidates,
            &na_map,
            1,
            AuditType::Complet,
        );
        // 12.1-12.5 are decided once at site level (#269), not per page.
        assert_eq!(
            page_audit.pages[0].criteria.len(),
            106 - rgaa_core::SITE_LEVEL_CRITERIA.len()
        );
        assert_eq!(
            page_audit.site_criteria.len(),
            rgaa_core::SITE_LEVEL_CRITERIA.len()
        );
        // No site comparison runs on a single mocked page, so 12.1-12.5 stay unresolved
        // and the audit cannot be complete (#269).
        assert!(!page_audit.audit_complete);

        if page_index == 0 {
            let human_review = page_audit.pages[0]
                .criteria
                .iter_mut()
                .find(|criterion| criterion.criterion_id == "1.1")
                .expect("criterion 1.1 exists");
            let original_prediction = human_review.automated_verdict;
            let original_raw_confidence = human_review.raw_confidence;
            let original_calibrated_confidence = human_review.confidence;
            human_review
                .evidence
                .push(rgaa_core::EvidenceRef::new("dom", "sha256:manual-review"));
            apply_review(
                human_review,
                CriterionStatus::Fail,
                "Auditeur RGAA",
                Utc::now(),
                "l’image observée ne possède pas d’alternative adaptée",
            )
            .expect("human review should be recorded");
            assert_eq!(human_review.verified_status, Some(CriterionStatus::Fail));
            assert_eq!(human_review.automated_verdict, original_prediction);
            assert_eq!(human_review.raw_confidence, original_raw_confidence);
            assert_eq!(human_review.confidence, original_calibrated_confidence);
            assert_eq!(human_review.review_events.len(), 1);
        }

        // The engine hands site-level criteria back separately (#269); put them back so
        // the multi-page assembly sees the full per-page set it would get from a crawl.
        pages.extend(rgaa_core::pages_with_site_criteria(
            &page_audit.pages,
            &page_audit.site_criteria,
        ));
    }

    assert!(
        provider.request_count() >= 4 * 20,
        "expected batched local calls"
    );
    let audit = assemble_site_audit(
        "https://example.test".to_owned(),
        pages,
        4,
        AuditType::Complet,
    );
    let row_count: usize = audit.pages.iter().map(|page| page.criteria.len()).sum();
    let verdict_count: usize = audit
        .pages
        .iter()
        .flat_map(|page| &page.criteria)
        .filter(|criterion| criterion.automated_verdict.is_some())
        .count();
    // 12.1-12.5 are reported once at site level (#269), so each page carries 101 rows.
    let page_rows = 106 - rgaa_core::SITE_LEVEL_CRITERIA.len();
    assert_eq!(row_count, 4 * page_rows);
    assert_eq!(verdict_count, 4 * page_rows);
    assert_eq!(
        audit.site_criteria.len(),
        rgaa_core::SITE_LEVEL_CRITERIA.len()
    );
    // The mock runs no site comparison: 12.1-12.5 carry no automatic verdict, so the
    // site-level criteria keep the audit incomplete and below full verdict coverage.
    assert!(!audit.audit_complete);
    assert!(audit
        .site_criteria
        .iter()
        .all(|criterion| criterion.automated_verdict.is_none()));
    assert_eq!(
        audit.automatic_verdict_coverage_percent,
        rgaa_report::compute_audit_metrics(&rgaa_core::pages_with_site_criteria(
            &audit.pages,
            &audit.site_criteria
        ))
        .automatic_verdict_coverage_percent
    );
    assert!(audit.automatic_verdict_coverage_percent < 100.0);
    let complete_route_count = TestRoutePlan::builtin()
        .routes()
        .iter()
        .filter(|route| route.coverage == CoverageLevel::Complete)
        .count();
    let not_applicable_test_count = RgaaCatalog::tests("4.2")
        .expect("criterion 4.2 is in the test catalog")
        .len();
    let expected_evidence_percent =
        100.0 * (4 * complete_route_count + not_applicable_test_count) as f64 / (4 * 258) as f64;
    assert_eq!(
        audit.test_evidence_coverage_percent,
        expected_evidence_percent
    );
    assert!(audit.test_evidence_coverage_percent < 100.0);
    assert!(audit.verified_compliance_percent < 100.0);
    assert!(audit.pages[0]
        .criteria
        .iter()
        .any(|criterion| !criterion.violations.is_empty()));
    let deterministically_not_applicable = audit.pages[0]
        .criteria
        .iter()
        .find(|criterion| criterion.criterion_id == "4.2")
        .expect("NA criterion exists");
    assert_eq!(
        deterministically_not_applicable.verified_status,
        Some(CriterionStatus::NotApplicable)
    );
    let manual_estimate = audit.pages[0]
        .criteria
        .iter()
        .find(|result| {
            RgaaCriteria::find(&result.criterion_id)
                .is_some_and(|criterion| criterion.classification == Classification::Manuel)
        })
        .expect("at least one manually classified criterion exists");
    assert!(manual_estimate.automated_verdict.is_some());
    assert!(manual_estimate
        .verdict_basis
        .contains(&VerdictBasis::ModelEstimate));
    let report = rgaa_report::render(
        &AuditBundle::try_from(audit.clone()).unwrap(),
        ReportFormat::Html,
    )
    .expect("native report should render");
    assert!(report.contains("Couverture des verdicts automatiques"));
    assert!(report.contains(&format!("{:.1}%", audit.automatic_verdict_coverage_percent)));
    assert!(report.contains("estimation"));
    assert_cli_report_does_not_claim_conformance(&audit);
}

#[tokio::test]
async fn one_required_provider_failure_remains_incomplete_in_metrics_and_cli_report() {
    let healthy = MockProvider::start(provider_response(), 200);
    let agent = RgaaAgent::new(&test_agent(healthy.base_url.clone()))
        .await
        .expect("agent should use the local healthy endpoint");
    let estimates = agent
        .run_automatic_estimates(
            RgaaCriteria::all(),
            &page_context("https://example.test/outage"),
            &[],
        )
        .await;
    assert!(estimates
        .values()
        .all(|result| result.automated_verdict.is_some()));

    let missing = chosen_provider_only_criterion();
    let outage = MockProvider::start("provider unavailable".to_owned(), 503);
    let outage_agent = RgaaAgent::new(&test_agent(outage.base_url.clone()))
        .await
        .expect("agent should initialize against outage mock");
    let failed = outage_agent
        .run_automatic_estimates(
            std::slice::from_ref(&missing),
            &page_context("outage page"),
            &[],
        )
        .await;
    let unresolved = failed
        .get(missing.id)
        .expect("requested ID remains visible");
    assert_eq!(unresolved.source, "agent-estimate-incomplete");
    assert!(unresolved
        .justification
        .as_deref()
        .is_some_and(|reason| reason.contains("automatic estimate provider call failed")));
    assert_eq!(unresolved.automated_verdict, None);
    assert_eq!(unresolved.verified_status, None);
    assert!(unresolved.review_required);
    assert!(outage.request_count() >= 1);
    let (finding_criterion, finding_key) = chosen_finding_route();
    let mut candidates = Vec::with_capacity(212);
    for criterion in RgaaCriteria::all() {
        let estimate = if criterion.id == missing.id {
            unresolved.clone()
        } else {
            estimates
                .get(criterion.id)
                .expect("healthy mock returned every criterion")
                .clone()
        };
        candidates.push((criterion.id.to_owned(), estimate.clone()));
        let finding = (criterion.id == finding_criterion)
            .then_some((finding_key.as_str(), "mock deterministic failure"));
        if let Some(deterministic) = deterministic_route_candidate(&estimate, finding) {
            candidates.push((criterion.id.to_owned(), deterministic));
        }
    }
    let incomplete = assemble_page_audit(
        "https://example.test/outage".to_owned(),
        Some("Provider outage fixture".to_owned()),
        candidates,
        &std::collections::HashMap::new(),
        1,
        AuditType::Complet,
    );
    assert!(!incomplete.audit_complete);
    assert!(incomplete.automatic_verdict_coverage_percent < 100.0);
    assert!(
        validate_automatic_verdict_coverage(&incomplete.pages[0].criteria, AuditType::Complet)
            .is_err()
    );
    assert_cli_report_does_not_claim_conformance(&incomplete);
}

/// Mistral Large 4 always reasons and returns `message.content` as a list of
/// `thinking` and `text` blocks (strategy note B.3). Before the agent's HTTP
/// backend normalised it, rig failed every such batch with "status 200 OK".
#[tokio::test]
async fn mistral_large_4_block_content_is_read_and_thinking_is_ignored() {
    let content = serde_json::json!([
        {"type": "thinking", "thinking": [{"type": "text", "text": "brouillon, pas un verdict"}]},
        {"type": "text", "text": provider_response()}
    ]);
    let provider = MockProvider::start_content(content, 200);
    let agent = RgaaAgent::new(&test_agent(provider.base_url.clone()))
        .await
        .expect("agent should use the local mock endpoint");
    let estimates = agent
        .run_automatic_estimates(
            RgaaCriteria::all(),
            &page_context("https://example.test/ml4"),
            &[],
        )
        .await;
    assert_eq!(estimates.len(), 106);
    assert!(
        estimates.values().all(|r| r.automated_verdict.is_some()),
        "block-list content must decode instead of failing the batch"
    );
    assert_eq!(
        estimates["1.1"].raw_confidence,
        Some(0.25),
        "read from the text block"
    );
}
