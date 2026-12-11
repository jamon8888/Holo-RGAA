use rgaa_test_corpus::{
    run_golden_account, EvaluationCase, EvaluationManifest, ExpectedVerdict, GoldenMetrics,
    GoldenReport, TestCorpus, GOLDEN_CATALOG_PRICE_THRESHOLD_PERCENT,
    GOLDEN_CITED_EVIDENCE_THRESHOLD_PERCENT, GOLDEN_FALSE_VERDICTS_THRESHOLD,
    GOLDEN_RECALL_MIN_ACCOUNTS, GOLDEN_RECALL_THRESHOLD_PERCENT,
};
use serde::Deserialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const CONTRADICTORY_CASSETTE_ACCOUNT: &str = "atelier-accessible";

#[derive(Deserialize)]
struct GoldenCatalogue {
    opportunity_ids: Vec<String>,
}

fn criteria_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("criteria")
}

fn golden_accounts_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("golden-accounts")
}

#[tokio::test]
async fn every_golden_account_replays_offline_and_meets_blocking_invariants() {
    let mut directory = tokio::fs::read_dir(golden_accounts_dir())
        .await
        .expect("golden-accounts directory exists");
    let mut accounts = Vec::new();
    while let Some(entry) = directory
        .next_entry()
        .await
        .expect("golden account entry is readable")
    {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "json")
            && path
                .file_name()
                .is_some_and(|name| name != "catalogue.json")
            && !path.to_string_lossy().ends_with(".cassette.json")
        {
            accounts.push(path);
        }
    }
    accounts.sort();
    assert_eq!(
        accounts.len(),
        30,
        "all thirty positive golden accounts must replay"
    );
    let golden_account_count = accounts.len();

    let corpus_path = criteria_dir();
    let catalogue: GoldenCatalogue =
        serde_json::from_str(include_str!("../golden-accounts/catalogue.json"))
            .expect("golden opportunity catalogue is valid");
    let catalogue_ids: HashSet<&str> = catalogue
        .opportunity_ids
        .iter()
        .map(String::as_str)
        .collect();
    let mut domains = HashSet::new();
    let corpus = tokio::task::spawn_blocking(move || TestCorpus::load(&corpus_path))
        .await
        .expect("criteria fixture loader did not panic")
        .expect("criteria fixtures load");
    let mut aggregate = GoldenReport {
        account_id: "corpus".into(),
        results: Vec::new(),
    };
    for account_path in accounts {
        let cassette_path = account_path.with_file_name(format!(
            "{}.cassette.json",
            account_path
                .file_stem()
                .expect("account filename")
                .to_string_lossy()
        ));
        let account = tokio::fs::read_to_string(&account_path)
            .await
            .unwrap_or_else(|error| panic!("{}: {error}", account_path.display()));
        let cassette = tokio::fs::read_to_string(&cassette_path)
            .await
            .unwrap_or_else(|error| {
                panic!("{}: cassette is required: {error}", cassette_path.display())
            });
        let report = run_golden_account(&account, &cassette, &criteria_dir())
            .await
            .unwrap_or_else(|error| panic!("{}: {error}", account_path.display()));

        let account_data: rgaa_test_corpus::GoldenAccount =
            serde_json::from_str(&account).expect("golden account is valid");
        domains.insert(account_data.domain);
        assert!(
            account_data
                .expected_opportunities
                .iter()
                .all(|id| catalogue_ids.contains(id.as_str())),
            "{} references an opportunity outside the catalogue",
            account_data.account_id
        );

        assert!(
            !report.results.is_empty(),
            "{} has no cases",
            report.account_id
        );
        let metrics = report.metrics();
        assert_eq!(metrics.evidence_percent, 100);
        assert_eq!(metrics.catalog_price_percent, 100);
        println!(
            "account={} recall={} false_verdicts={} recall_ci95=({:.2},{:.2}) cost_ms={}",
            report.account_id,
            metrics.recall_percent,
            metrics.false_verdicts,
            metrics.recall_ci95.0,
            metrics.recall_ci95.1,
            metrics.cost_ms_per_account
        );
        for result in &report.results {
            let fixture_name = result.fixture.trim_end_matches(".html");
            let fixture = corpus
                .all_pages()
                .iter()
                .find(|page| page.name == fixture_name)
                .unwrap_or_else(|| panic!("{}: fixture is not registered", result.fixture));
            let expected = match result.expected_verdict {
                ExpectedVerdict::Pass => "Pass",
                ExpectedVerdict::Fail => "Fail",
                ExpectedVerdict::NotApplicable => "NotApplicable",
            };
            assert_eq!(fixture.expected_status, expected, "{}", result.case_id);
            assert!(!result.fixture_html.trim().is_empty(), "{}", result.case_id);
        }
        // Cassette volontairement contradictoire (scénario négatif de fusion
        // axe/modèle) : exclue des métriques agrégées, sinon elle compte comme faux verdict.
        if report.account_id != CONTRADICTORY_CASSETTE_ACCOUNT {
            aggregate.results.extend(report.results);
        }
    }
    assert_eq!(domains.len(), 6, "all six account domains must be covered");
    let metrics = aggregate.metrics();
    assert!(
        metrics.passes_quality_gate(golden_account_count),
        "{golden_account_count} accounts: recall={}%, recall_ci95={:?}, false_verdicts={}",
        metrics.recall_percent,
        metrics.recall_ci95,
        metrics.false_verdicts
    );
}

#[tokio::test]
async fn golden_metrics_publish_recall_false_verdicts_confidence_and_cost() {
    const ACCOUNT: &str = include_str!("../golden-accounts/atelier-accessible.json");
    const CASSETTE: &str = include_str!("../golden-accounts/atelier-accessible.cassette.json");
    let report = run_golden_account(ACCOUNT, CASSETTE, &criteria_dir())
        .await
        .expect("cassette replay");
    let metrics = report.metrics();
    assert_eq!(metrics.total_cases, 1);
    assert_eq!(metrics.recall_percent, 0);
    assert_eq!(metrics.false_verdicts, 1);
    assert_eq!(metrics.cost_ms_per_account, 180);
    assert!(metrics.recall_ci95.0 <= metrics.recall_percent as f64);
    assert!(metrics.recall_ci95.1 >= metrics.recall_percent as f64);
    assert!(!metrics.passes_quality_gate(GOLDEN_RECALL_MIN_ACCOUNTS));
    assert_eq!(GOLDEN_RECALL_THRESHOLD_PERCENT, 95);
    assert_eq!(GOLDEN_FALSE_VERDICTS_THRESHOLD, 0);
}

#[test]
fn quality_gate_is_enforced_once_enough_accounts_exist() {
    let metrics = |recall_percent, false_verdicts| GoldenMetrics {
        total_cases: 100,
        recall_percent,
        false_verdicts,
        recall_ci95: (0.0, 100.0),
        evidence_percent: 100,
        catalog_price_percent: 100,
        cost_ms_per_account: 0,
    };
    let n = GOLDEN_RECALL_MIN_ACCOUNTS;
    assert!(metrics(100, 0).passes_quality_gate(n));
    assert!(metrics(GOLDEN_RECALL_THRESHOLD_PERCENT, 0).passes_quality_gate(n));
    assert!(!metrics(GOLDEN_RECALL_THRESHOLD_PERCENT - 1, 0).passes_quality_gate(n));
    assert!(!metrics(100, 1).passes_quality_gate(n));
    assert!(metrics(0, 5).passes_quality_gate(n - 1));
}

#[tokio::test]
async fn replaying_the_same_account_and_capture_is_identical() {
    const ACCOUNT: &str = include_str!("../golden-accounts/titre-document-conforme.json");
    const CASSETTE: &str = include_str!("../golden-accounts/titre-document-conforme.cassette.json");
    let first = run_golden_account(ACCOUNT, CASSETTE, &criteria_dir())
        .await
        .expect("first replay");
    let second = run_golden_account(ACCOUNT, CASSETTE, &criteria_dir())
        .await
        .expect("second replay");
    assert_eq!(first, second);
}

#[test]
fn blocking_thresholds_and_human_corrections_are_explicit() {
    assert_eq!(GOLDEN_CITED_EVIDENCE_THRESHOLD_PERCENT, 100);
    assert_eq!(GOLDEN_CATALOG_PRICE_THRESHOLD_PERCENT, 100);
    let manifest = EvaluationManifest {
        version: "test".into(),
        cases: vec![EvaluationCase {
            case_id: "human-correction-1".into(),
            criterion_id: "1.1".into(),
            test_key: "1".into(),
            expected_verdict: ExpectedVerdict::Fail,
            fixture: "1.1-image-alt-fail.html".into(),
            rationale: "correction humaine".into(),
            evidence: rgaa_test_corpus::EvidenceAnnotation {
                kind: "human_review".into(),
                note: "sortie corrigée".into(),
            },
        }],
    };
    assert_eq!(manifest.human_correction_count(), 1);

    let corrections = EvaluationManifest::from_json(
        include_str!("../evaluation-corrections.json"),
        &criteria_dir(),
    )
    .expect("human corrections are valid evaluation cases");
    assert_eq!(corrections.human_correction_count(), 1);
    println!(
        "human_correction_cases={}",
        corrections.human_correction_count()
    );
}

#[tokio::test]
async fn missing_cited_evidence_fails_the_golden_run() {
    const ACCOUNT: &str = include_str!("../negative-golden-accounts/preuve-absente.json");
    const CASSETTE: &str = include_str!("../negative-golden-accounts/preuve-absente.cassette.json");
    let error = run_golden_account(ACCOUNT, CASSETTE, &criteria_dir())
        .await
        .expect_err("an absent cited proof must fail the blocking threshold");
    assert!(error.contains("preuves citées = 0/1 (0 %)"), "{error}");
    assert!(error.contains("rgaa:1.1.1"), "{error}");
    assert!(
        error.contains("seuil bloquant : preuves citées = 100 %"),
        "{error}"
    );

    let mut ungrounded: serde_json::Value = serde_json::from_str(ACCOUNT).expect("valid fixture");
    ungrounded["cases"][0]["cited_evidence"] = serde_json::json!([]);
    let error = run_golden_account(&ungrounded.to_string(), CASSETTE, &criteria_dir())
        .await
        .expect_err("zero citations must fail the 100% threshold");
    assert!(error.contains("preuves citées = 0/0 (0 %)"), "{error}");
    assert!(
        error.contains("seuil bloquant : preuves citées = 100 %"),
        "{error}"
    );
}

#[tokio::test]
async fn cited_evidence_accepts_bare_and_prefixed_catalog_ids() {
    const ACCOUNT: &str = include_str!("../golden-accounts/atelier-accessible.json");
    const CASSETTE: &str = include_str!("../golden-accounts/atelier-accessible.cassette.json");
    let mut account: serde_json::Value = serde_json::from_str(ACCOUNT).expect("valid fixture");
    account["cases"][0]["available_evidence"][0] = serde_json::json!("1.1.1");
    run_golden_account(&account.to_string(), CASSETTE, &criteria_dir())
        .await
        .expect("equivalent catalog IDs must satisfy the 100% threshold");
}

#[tokio::test]
async fn unknown_criterion_fails_the_golden_run() {
    const ACCOUNT: &str = include_str!("../golden-accounts/atelier-accessible.json");
    const CASSETTE: &str = include_str!("../golden-accounts/atelier-accessible.cassette.json");
    let mut account: serde_json::Value = serde_json::from_str(ACCOUNT).expect("valid fixture");
    account["cases"][0]["criterion_id"] = serde_json::json!("99.99");
    let error = run_golden_account(&account.to_string(), CASSETTE, &criteria_dir())
        .await
        .expect_err("an unknown criterion must fail validation");
    assert!(error.contains("unknown RGAA criterion: 99.99"), "{error}");
}
