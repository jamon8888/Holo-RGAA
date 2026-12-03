use rgaa_test_corpus::run_golden_account;
use std::path::Path;

const ACCOUNT: &str = include_str!("../golden-accounts/atelier-accessible.json");
const CASSETTE: &str = include_str!("../golden-accounts/atelier-accessible.cassette.json");

fn criteria_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("criteria")
}

#[tokio::test]
async fn golden_account_replays_without_a_live_model_and_checks_fixture_and_evidence() {
    let report = run_golden_account(ACCOUNT, CASSETTE, &criteria_dir())
        .await
        .expect("cassette replay and deterministic invariants should pass");
    assert_eq!(report.account_id, "atelier-accessible");
    assert_eq!(report.results.len(), 1);
    assert_eq!(
        report.results[0].expected_verdict,
        rgaa_test_corpus::ExpectedVerdict::Fail
    );
    assert!(report.results[0]
        .fixture_html
        .contains("<img src=\"photo.jpg\">"));
    assert_eq!(report.results[0].response.verdict, "pass");
}

#[tokio::test]
async fn missing_cited_evidence_fails_the_golden_run() {
    let mut invalid: serde_json::Value = serde_json::from_str(ACCOUNT).expect("valid fixture");
    invalid["cases"][0]["cited_evidence"][0] = serde_json::json!("rgaa:9.9.9");
    let error = run_golden_account(&invalid.to_string(), CASSETTE, &criteria_dir())
        .await
        .expect_err("an absent cited proof must fail the CI test");
    assert!(error.contains("cited evidence does not exist"), "{error}");
}
