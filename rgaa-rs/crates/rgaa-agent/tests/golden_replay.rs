use rgaa_agent::rag::{run_baseline_with_cassette, BaselineCase};
use rgaa_core::{Citation, CriterionStatus};
use rgaa_holo::{Cassette, CassetteBackend};
use rgaa_test_corpus::{ExpectedVerdict, GoldenAccount};
use std::path::{Path, PathBuf};

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../rgaa-test-corpus")
}

fn expected_status(verdict: ExpectedVerdict) -> CriterionStatus {
    match verdict {
        ExpectedVerdict::Pass => CriterionStatus::Pass,
        ExpectedVerdict::Fail => CriterionStatus::Fail,
        ExpectedVerdict::NotApplicable => CriterionStatus::NotApplicable,
    }
}

#[tokio::test]
async fn golden_accounts_are_evaluated_by_the_agent_harness_offline() {
    let corpus = corpus_dir();
    let mut directory = tokio::fs::read_dir(corpus.join("golden-accounts"))
        .await
        .expect("golden account directory exists");
    let mut account_paths = Vec::new();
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
            account_paths.push(path);
        }
    }
    account_paths.sort();
    assert_eq!(
        account_paths.len(),
        30,
        "all thirty golden accounts are evaluated"
    );

    let mut totals = (0, 0, 0);
    for account_path in account_paths {
        let cassette_path = account_path.with_file_name(format!(
            "{}.cassette.json",
            account_path
                .file_stem()
                .expect("account filename")
                .to_string_lossy()
        ));
        let account_json = tokio::fs::read_to_string(&account_path)
            .await
            .unwrap_or_else(|error| panic!("{}: {error}", account_path.display()));
        let account: GoldenAccount = serde_json::from_str(&account_json)
            .unwrap_or_else(|error| panic!("{}: {error}", account_path.display()));
        let cassette_json = tokio::fs::read_to_string(&cassette_path)
            .await
            .unwrap_or_else(|error| panic!("{}: {error}", cassette_path.display()));
        let cassette = Cassette::from_json(&cassette_json)
            .unwrap_or_else(|error| panic!("{}: {error}", cassette_path.display()));
        let backend = CassetteBackend::new("cassette", "recorded", cassette);
        let criteria_dir = corpus.join("criteria");
        let baseline_cases: Vec<_> = account
            .cases
            .iter()
            .map(|case| BaselineCase {
                page_url: account.site.clone(),
                criterion_id: case.criterion_id.clone(),
                prompt: case.prompt.clone(),
                expected: expected_status(case.expected_verdict),
                citations: case
                    .cited_evidence
                    .iter()
                    .map(|id| {
                        Citation::referentiel(id.strip_prefix("rgaa:").unwrap_or(id), "4.1.2")
                    })
                    .collect(),
            })
            .collect();

        // Run the corpus checks before measuring the model's mapped verdicts.
        rgaa_test_corpus::run_golden_account(&account_json, &cassette_json, &criteria_dir)
            .await
            .unwrap_or_else(|error| panic!("{}: {error}", account_path.display()));
        let report = run_baseline_with_cassette(&backend, &baseline_cases).await;
        assert_eq!(report.hallucinations.total_cases, baseline_cases.len());
        assert_eq!(report.cost.call_count, baseline_cases.len());
        let expected_cases: usize = report
            .confusion
            .iter()
            .flat_map(|criterion| &criterion.entries)
            .map(|entry| entry.count)
            .sum();
        assert_eq!(expected_cases, baseline_cases.len());

        for criterion in report.confusion {
            for entry in criterion.entries {
                let count = entry.count;
                if entry.expected == entry.actual {
                    totals.0 += count;
                } else if entry.expected == CriterionStatus::Fail
                    && entry.actual == CriterionStatus::Pass
                {
                    totals.1 += count;
                } else {
                    totals.2 += count;
                }
            }
        }
    }

    assert_eq!(totals, (29, 1, 0), "cassette verdict baseline changed");
}
