use rgaa_test_corpus::{run_golden_account, ExpectedVerdict, TestCorpus};
use serde::Deserialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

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
        for result in report.results {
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
    }
    assert_eq!(domains.len(), 6, "all six account domains must be covered");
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
