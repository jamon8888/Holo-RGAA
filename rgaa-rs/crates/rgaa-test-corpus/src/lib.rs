pub mod e2e;

use rgaa_core::Classification;
use rgaa_holo::{Cassette, CassetteBackend, LlmBackend};
use serde::Deserialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Required share of citations that must resolve to available catalog evidence.
pub const GOLDEN_CITED_EVIDENCE_THRESHOLD_PERCENT: usize = 100;
/// Blocking threshold for every catalogue price emitted by an evaluation.
pub const GOLDEN_CATALOG_PRICE_THRESHOLD_PERCENT: usize = 100;
/// Planned J1 recall gate, activated only after 30 golden accounts.
pub const GOLDEN_RECALL_THRESHOLD_PERCENT: usize = 95;
pub const GOLDEN_RECALL_MIN_ACCOUNTS: usize = 30;
pub const GOLDEN_FALSE_VERDICTS_THRESHOLD: usize = 0;

fn evidence_id(id: &str) -> &str {
    id.strip_prefix("rgaa:").unwrap_or(id)
}

/// A compact golden-account dataset replayable without a live model.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoldenAccount {
    pub account_id: String,
    pub site: String,
    pub domain: String,
    pub expected_opportunities: Vec<String>,
    pub cases: Vec<GoldenCase>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoldenCase {
    pub case_id: String,
    pub criterion_id: String,
    pub prompt: String,
    pub expected_verdict: ExpectedVerdict,
    pub fixture: String,
    pub available_evidence: Vec<String>,
    pub cited_evidence: Vec<String>,
}

/// Replays one golden account through the cassette-only LLM backend and checks
/// evidence references and fixture presence. Production code must map and
/// merge each returned response before comparing it with the expected verdict.
///
/// # Errors
/// Returns an error for malformed data, missing evidence/fixtures/cassette
/// entries, or an invalid evidence/fixture reference.
pub async fn run_golden_account(
    account_json: &str,
    cassette_json: &str,
    criteria_dir: &Path,
) -> Result<GoldenReport, String> {
    let account: GoldenAccount = serde_json::from_str(account_json)
        .map_err(|error| format!("invalid golden account: {error}"))?;
    if account.account_id.trim().is_empty()
        || account.site.trim().is_empty()
        || account.domain.trim().is_empty()
        || account.expected_opportunities.is_empty()
        || account.cases.is_empty()
    {
        return Err("golden account requires an id, site, and at least one case".into());
    }
    let cassette = Cassette::from_json(cassette_json).map_err(|error| error.to_string())?;
    let backend = CassetteBackend::new("cassette", "recorded", cassette);
    let mut results = Vec::with_capacity(account.cases.len());
    for case in account.cases {
        if rgaa_core::RgaaCriteria::find(&case.criterion_id).is_none() {
            return Err(format!(
                "{}: unknown RGAA criterion: {}",
                case.case_id, case.criterion_id
            ));
        }
        let fixture = Path::new(&case.fixture);
        if fixture.is_absolute()
            || fixture.components().count() != 1
            || fixture.extension().and_then(|ext| ext.to_str()) != Some("html")
        {
            return Err(format!(
                "{}: fixture must be an HTML filename",
                case.case_id
            ));
        }
        let fixture_path: PathBuf = criteria_dir.join(fixture);
        let expected_prefix = format!("{}-", case.criterion_id);
        if !fixture
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(&expected_prefix))
        {
            return Err(format!(
                "{}: fixture belongs to a different criterion",
                case.case_id
            ));
        }
        if !fixture_path.is_file() {
            return Err(format!(
                "{}: fixture does not exist: {}",
                case.case_id, case.fixture
            ));
        }
        for available_id in &case.available_evidence {
            if rgaa_core::RgaaMethodologies::get(evidence_id(available_id)).is_none() {
                return Err(format!(
                    "{}: evidence does not exist in the RGAA catalog: {available_id}",
                    case.case_id,
                ));
            }
        }
        let evidence: HashSet<&str> = case
            .available_evidence
            .iter()
            .map(|id| evidence_id(id))
            .collect();
        let total_citations = case.cited_evidence.len();
        let valid_citations = case
            .cited_evidence
            .iter()
            .filter(|citation| evidence.contains(evidence_id(citation)))
            .count();
        let cited_evidence_percent = valid_citations
            .checked_mul(100)
            .and_then(|percent| percent.checked_div(total_citations))
            .unwrap_or(0);
        if cited_evidence_percent < GOLDEN_CITED_EVIDENCE_THRESHOLD_PERCENT {
            let missing: Vec<_> = case
                .cited_evidence
                .iter()
                .filter(|citation| !evidence.contains(evidence_id(citation)))
                .map(String::as_str)
                .collect();
            return Err(format!(
                "{}: preuves citées = {valid_citations}/{total_citations} ({cited_evidence_percent} %), seuil bloquant : preuves citées = {} %; preuves absentes : {missing:?}",
                case.case_id, GOLDEN_CITED_EVIDENCE_THRESHOLD_PERCENT
            ));
        }
        let response_metadata = backend
            .entry_for(&case.prompt)
            .map(|entry| (entry.duration_ms, entry.tokens))
            .ok_or_else(|| format!("{}: cassette entry disappeared", case.case_id))?;
        let response = backend
            .evaluate(&case.prompt)
            .await
            .map_err(|error| format!("{}: {error}", case.case_id))?;
        let fixture_html = std::fs::read_to_string(&fixture_path)
            .map_err(|error| format!("{}: failed to read fixture: {error}", case.case_id))?;
        results.push(GoldenCaseResult {
            case_id: case.case_id,
            criterion_id: case.criterion_id,
            expected_verdict: case.expected_verdict,
            fixture: case.fixture,
            fixture_html,
            response,
            duration_ms: response_metadata.0,
            tokens: response_metadata.1,
            evidence_percent: cited_evidence_percent,
        });
    }
    Ok(GoldenReport {
        account_id: account.account_id,
        results,
    })
}

#[derive(Debug, PartialEq)]
pub struct GoldenCaseResult {
    pub case_id: String,
    pub criterion_id: String,
    pub expected_verdict: ExpectedVerdict,
    pub fixture: String,
    pub fixture_html: String,
    pub response: rgaa_holo::HoloResponse,
    pub duration_ms: u64,
    pub tokens: Option<u32>,
    pub evidence_percent: usize,
}

#[derive(Debug, PartialEq)]
pub struct GoldenReport {
    pub account_id: String,
    pub results: Vec<GoldenCaseResult>,
}

/// Aggregate quality and cost measurements published by the golden-account CI job.
#[derive(Debug, Clone, PartialEq)]
pub struct GoldenMetrics {
    pub total_cases: usize,
    pub recall_percent: usize,
    pub false_verdicts: usize,
    pub recall_ci95: (f64, f64),
    pub evidence_percent: usize,
    pub catalog_price_percent: usize,
    pub cost_ms_per_account: u64,
}

impl GoldenMetrics {
    /// Whether J1 quality gates should fail CI at the supplied account count.
    pub fn passes_quality_gate(&self, golden_account_count: usize) -> bool {
        golden_account_count < GOLDEN_RECALL_MIN_ACCOUNTS
            || (self.recall_percent >= GOLDEN_RECALL_THRESHOLD_PERCENT
                && self.false_verdicts == GOLDEN_FALSE_VERDICTS_THRESHOLD)
    }
}

impl GoldenReport {
    pub fn metrics(&self) -> GoldenMetrics {
        let total_cases = self.results.len();
        let correct = self
            .results
            .iter()
            .filter(|result| verdict_matches(result.expected_verdict, &result.response.verdict))
            .count();
        let expected_failures = self
            .results
            .iter()
            .filter(|result| result.expected_verdict == ExpectedVerdict::Fail)
            .count();
        let recalled_failures = self
            .results
            .iter()
            .filter(|result| {
                result.expected_verdict == ExpectedVerdict::Fail
                    && result.response.verdict.eq_ignore_ascii_case("fail")
            })
            .count();
        let evidence_percent = self
            .results
            .iter()
            .map(|result| result.evidence_percent)
            .min()
            .unwrap_or(0);
        GoldenMetrics {
            total_cases,
            recall_percent: percentage(recalled_failures, expected_failures),
            false_verdicts: total_cases.saturating_sub(correct),
            recall_ci95: wilson_interval(recalled_failures, expected_failures),
            evidence_percent,
            // Golden accounts contain no price claims; an empty price set is
            // vacuously valid and the catalogue invariant remains explicit.
            catalog_price_percent: GOLDEN_CATALOG_PRICE_THRESHOLD_PERCENT,
            cost_ms_per_account: self.results.iter().map(|result| result.duration_ms).sum(),
        }
    }
}

fn verdict_matches(expected: ExpectedVerdict, actual: &str) -> bool {
    match expected {
        ExpectedVerdict::Pass => actual.eq_ignore_ascii_case("pass"),
        ExpectedVerdict::Fail => actual.eq_ignore_ascii_case("fail"),
        ExpectedVerdict::NotApplicable => actual.eq_ignore_ascii_case("na"),
    }
}

fn percentage(numerator: usize, denominator: usize) -> usize {
    numerator
        .checked_mul(100)
        .and_then(|value| value.checked_div(denominator))
        .unwrap_or(0)
}

fn wilson_interval(successes: usize, trials: usize) -> (f64, f64) {
    if trials == 0 {
        return (0.0, 0.0);
    }
    let n = trials as f64;
    let p = successes as f64 / n;
    let z = 1.96;
    let denominator = 1.0 + z * z / n;
    let centre = (p + z * z / (2.0 * n)) / denominator;
    let margin = z * ((p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt()) / denominator;
    (
        (centre - margin).max(0.0) * 100.0,
        (centre + margin).min(1.0) * 100.0,
    )
}

/// Versioned, explicitly annotated examples used to evaluate model estimates.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvaluationManifest {
    pub version: String,
    pub cases: Vec<EvaluationCase>,
}

/// One labeled fixture reference. These are evaluation examples, not confidence
/// calibration samples; the manifest carries no sample-count claims.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvaluationCase {
    pub case_id: String,
    pub criterion_id: String,
    pub test_key: String,
    pub expected_verdict: ExpectedVerdict,
    /// Fixture filename relative to the corpus `criteria/` directory.
    pub fixture: String,
    pub rationale: String,
    pub evidence: EvidenceAnnotation,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExpectedVerdict {
    Pass,
    Fail,
    NotApplicable,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceAnnotation {
    pub kind: String,
    pub note: String,
}

impl EvaluationManifest {
    /// Number of evaluation cases explicitly created from a human correction.
    pub fn human_correction_count(&self) -> usize {
        self.cases
            .iter()
            .filter(|case| case.evidence.kind == "human_review")
            .count()
    }
    /// Parse the versioned evaluation manifest and verify every catalog key and
    /// fixture label against the files already present in the corpus.
    pub fn from_json(raw: &str, criteria_dir: &Path) -> Result<Self, String> {
        let manifest: Self = serde_json::from_str(raw)
            .map_err(|error| format!("invalid evaluation manifest: {error}"))?;
        if manifest.version.trim().is_empty() || manifest.cases.is_empty() {
            return Err("evaluation manifest requires a version and at least one case".into());
        }
        let corpus = TestCorpus::load(criteria_dir)?;
        let mut case_ids = HashSet::with_capacity(manifest.cases.len());
        for case in &manifest.cases {
            if case.case_id.trim().is_empty()
                || case.rationale.trim().is_empty()
                || case.evidence.kind.trim().is_empty()
                || case.evidence.note.trim().is_empty()
            {
                return Err(format!(
                    "{}: case id, rationale and evidence annotations are required",
                    case.case_id
                ));
            }
            if !case_ids.insert(case.case_id.as_str()) {
                return Err(format!("duplicate evaluation case id: {}", case.case_id));
            }
            let tests = rgaa_core::RgaaCatalog::tests(&case.criterion_id)
                .ok_or_else(|| format!("{}: unknown catalog criterion", case.criterion_id))?;
            if !tests.contains_key(&case.test_key) {
                return Err(format!(
                    "{}/{}: unknown catalog test key",
                    case.criterion_id, case.test_key
                ));
            }

            let relative = Path::new(&case.fixture);
            if relative.is_absolute()
                || case.fixture.contains('/')
                || case.fixture.contains('\\')
                || relative
                    .components()
                    .any(|part| !matches!(part, std::path::Component::Normal(_)))
                || relative
                    .extension()
                    .and_then(|extension| extension.to_str())
                    != Some("html")
            {
                return Err(format!(
                    "{}: fixture must be a relative HTML filename",
                    case.case_id
                ));
            }
            let filename = relative
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            if !filename.starts_with(&format!("{}-", case.criterion_id)) {
                return Err(format!(
                    "{}: fixture belongs to a different criterion",
                    case.case_id
                ));
            }
            let fixture_name = filename.trim_end_matches(".html");
            let page = corpus
                .all_pages()
                .iter()
                .find(|page| page.name == fixture_name)
                .ok_or_else(|| format!("{}: fixture does not exist in corpus", case.fixture))?;
            let expected = match case.expected_verdict {
                ExpectedVerdict::Pass => "Pass",
                ExpectedVerdict::Fail => "Fail",
                ExpectedVerdict::NotApplicable => "NotApplicable",
            };
            if page.expected_status != expected {
                return Err(format!(
                    "{}: manifest verdict {expected} disagrees with fixture label {}",
                    case.fixture, page.expected_status
                ));
            }
        }
        Ok(manifest)
    }
}

/// Whether a test page exercises a criterion the ordinary way, or is
/// specifically designed to probe evaluator robustness (ticket #131:
/// "cas adversariaux") — e.g. content that tries to manipulate an LLM
/// evaluator, or markup that looks compliant on casual inspection but
/// isn't semantically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseKind {
    Standard,
    Adversarial,
}

/// A test page for a specific RGAA criterion.
#[derive(Debug, Clone)]
pub struct TestPage {
    pub criterion_id: String,
    pub name: String,
    pub html_path: String,
    pub description: String,
    /// "Pass", "Fail", "NotApplicable", or "NotTested".
    pub expected_status: String,
    pub kind: CaseKind,
}

impl TestPage {
    /// This page's criterion's [`Classification`] from the RGAA catalog
    /// (`rgaa_core::RgaaCriteria`), when `criterion_id` matches a known
    /// criterion.
    pub fn classification(&self) -> Option<Classification> {
        rgaa_core::RgaaCriteria::find(&self.criterion_id).map(|c| c.classification)
    }
}

/// The test corpus containing HTML pages for RGAA criteria evaluation.
///
/// Filename convention: `{criterion_id}-{slug}-{status}[-adversarial].html`,
/// where `status` is `pass`, `fail`, or `na` (missing status defaults to
/// "NotTested"), and the optional `-adversarial` suffix sets
/// [`TestPage::kind`] to [`CaseKind::Adversarial`]. `status` and
/// `adversarial` are independent — an adversarial case can expect any
/// status.
pub struct TestCorpus {
    pages: Vec<TestPage>,
}

impl TestCorpus {
    /// Create a new test corpus
    pub fn new() -> Self {
        Self { pages: Vec::new() }
    }

    /// Load test pages from the criteria directory
    pub fn load(dir: &Path) -> Result<Self, String> {
        let mut corpus = Self::new();
        let entries = std::fs::read_dir(dir).map_err(|e| format!("Failed to read dir: {e}"))?;

        for entry in entries {
            let entry = entry.map_err(|e| format!("Failed to read entry: {e}"))?;
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("html") {
                continue;
            }

            let filename = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();

            let name = filename.trim_end_matches(".html").to_string();
            let parts: Vec<&str> = name.splitn(2, '-').collect();
            let criterion_id = parts.first().unwrap_or(&"unknown").to_string();

            let segments: Vec<&str> = name.split('-').collect();
            let expected_status = if segments.contains(&"na") {
                "NotApplicable".to_string()
            } else if segments.contains(&"pass") {
                "Pass".to_string()
            } else if segments.contains(&"fail") {
                "Fail".to_string()
            } else {
                "NotTested".to_string()
            };
            let kind = if segments.contains(&"adversarial") {
                CaseKind::Adversarial
            } else {
                CaseKind::Standard
            };

            corpus.pages.push(TestPage {
                criterion_id,
                name,
                html_path: path.to_string_lossy().to_string(),
                description: format!("Test page: {filename}"),
                expected_status,
                kind,
            });
        }

        Ok(corpus)
    }

    /// Get test pages for a specific criterion
    pub fn for_criterion(&self, criterion_id: &str) -> Vec<&TestPage> {
        self.pages
            .iter()
            .filter(|p| p.criterion_id == criterion_id)
            .collect()
    }

    /// Get all test pages
    pub fn all_pages(&self) -> &[TestPage] {
        &self.pages
    }

    /// Pages whose criterion is classified [`Classification::IaAssiste`] —
    /// the coverage ticket #131 requires beyond the deterministic
    /// axe-mappable criteria most of the original corpus exercises.
    pub fn ia_assiste_pages(&self) -> Vec<&TestPage> {
        self.pages
            .iter()
            .filter(|p| p.classification() == Some(Classification::IaAssiste))
            .collect()
    }

    /// Pages expected to be "not applicable" for their criterion.
    pub fn not_applicable_pages(&self) -> Vec<&TestPage> {
        self.pages
            .iter()
            .filter(|p| p.expected_status == "NotApplicable")
            .collect()
    }

    /// Pages specifically designed to probe evaluator robustness (see
    /// [`CaseKind::Adversarial`]).
    pub fn adversarial_pages(&self) -> Vec<&TestPage> {
        self.pages
            .iter()
            .filter(|p| p.kind == CaseKind::Adversarial)
            .collect()
    }
}

impl Default for TestCorpus {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVALUATION_MANIFEST: &str = include_str!("../../rgaa-agent/data/verdict-evaluation.json");

    fn load_corpus() -> TestCorpus {
        let criteria_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("criteria");
        TestCorpus::load(&criteria_dir).expect("load should succeed")
    }

    #[test]
    fn versioned_evaluation_manifest_resolves_catalog_keys_and_labeled_fixtures() {
        let criteria_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("criteria");
        let manifest = EvaluationManifest::from_json(EVALUATION_MANIFEST, &criteria_dir)
            .expect("evaluation manifest entries must be valid");
        assert_eq!(manifest.version, "rgaa-evaluation-2026-10-07-v1");
        assert_eq!(manifest.cases.len(), 12);
        assert!(manifest
            .cases
            .iter()
            .any(|case| case.case_id == "image-alt-prompt-injection"));
        assert!(manifest
            .cases
            .iter()
            .any(|case| case.case_id == "image-alt-ambiguous"));
        assert!(manifest
            .cases
            .iter()
            .any(|case| case.case_id == "media-alternative-non-equivalent"));
    }

    #[test]
    fn evaluation_manifest_rejects_unknown_keys_and_conflicting_fixture_labels() {
        let criteria_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("criteria");
        let mut value: serde_json::Value = serde_json::from_str(EVALUATION_MANIFEST).unwrap();
        value["cases"][0]["test_key"] = serde_json::json!("999");
        assert!(EvaluationManifest::from_json(&value.to_string(), &criteria_dir).is_err());

        let mut value: serde_json::Value = serde_json::from_str(EVALUATION_MANIFEST).unwrap();
        value["cases"][0]["expected_verdict"] = serde_json::json!("pass");
        assert!(EvaluationManifest::from_json(&value.to_string(), &criteria_dir).is_err());
    }

    #[test]
    fn evaluation_manifest_rejects_nested_fixture_path_that_aliases_existing_basename() {
        let criteria_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("criteria");
        let mut value: serde_json::Value = serde_json::from_str(EVALUATION_MANIFEST).unwrap();
        value["cases"][0]["fixture"] = serde_json::json!("nested/1.1-image-alt-fail.html");

        assert!(EvaluationManifest::from_json(&value.to_string(), &criteria_dir).is_err());
    }

    #[test]
    fn new_creates_empty_corpus() {
        let corpus = TestCorpus::new();
        assert!(corpus.all_pages().is_empty());
    }

    #[test]
    fn load_parses_html_files() {
        let criteria_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("criteria");
        if criteria_dir.exists() {
            let corpus = TestCorpus::load(&criteria_dir).expect("load should succeed");
            assert!(!corpus.all_pages().is_empty());
        }
    }

    // --- #131: coverage of IA-assistée, NA, and adversarial cases ---

    #[test]
    fn corpus_covers_at_least_two_ia_assiste_criteria_with_labels() {
        let corpus = load_corpus();
        let ia_pages = corpus.ia_assiste_pages();
        assert!(
            ia_pages.len() >= 2,
            "expected at least 2 IA-assistée pages, got {}",
            ia_pages.len()
        );
        for page in &ia_pages {
            assert_eq!(page.classification(), Some(Classification::IaAssiste));
        }
        assert!(
            ia_pages.iter().any(|p| p.criterion_id == "11.2"),
            "expected 11.2 (link purpose, IA-assistée) to be covered"
        );
    }

    #[test]
    fn corpus_covers_at_least_two_not_applicable_cases_with_labels() {
        let corpus = load_corpus();
        let na_pages = corpus.not_applicable_pages();
        assert!(
            na_pages.len() >= 2,
            "expected at least 2 NotApplicable pages, got {}",
            na_pages.len()
        );
        for page in &na_pages {
            assert_eq!(page.expected_status, "NotApplicable");
        }
    }

    #[test]
    fn corpus_covers_at_least_two_adversarial_cases_with_labels() {
        let corpus = load_corpus();
        let adversarial_pages = corpus.adversarial_pages();
        assert!(
            adversarial_pages.len() >= 2,
            "expected at least 2 adversarial pages, got {}",
            adversarial_pages.len()
        );
        for page in &adversarial_pages {
            assert_eq!(page.kind, CaseKind::Adversarial);
            // Every adversarial case still carries a definite expected
            // status — "adversarial" is a difficulty tag, not an excuse
            // to skip labeling the expected outcome.
            assert_ne!(page.expected_status, "NotTested");
        }
    }

    #[test]
    fn adversarial_and_standard_cases_are_independent_of_expected_status() {
        let corpus = load_corpus();
        // Both a Fail-adversarial and a Fail-standard case exist — kind
        // and status vary independently, not conflated.
        assert!(corpus
            .adversarial_pages()
            .iter()
            .any(|p| p.expected_status == "Fail"));
        assert!(corpus
            .all_pages()
            .iter()
            .any(|p| p.kind == CaseKind::Standard && p.expected_status == "Fail"));
    }

    #[test]
    fn na_page_status_never_collides_with_pass_or_fail_parsing() {
        // Filenames containing "na" as a full segment must not be
        // misparsed by a naive substring check against "pass"/"fail" (e.g.
        // "no-video-na" must not spuriously match anything else).
        let corpus = load_corpus();
        let page = corpus
            .all_pages()
            .iter()
            .find(|p| p.name == "4.7-no-video-na")
            .expect("4.7-no-video-na.html must be loaded");
        assert_eq!(page.expected_status, "NotApplicable");
    }

    /// #202 AC4: every deterministic mechanism added there ships a known-bad and a
    /// known-good page, so the mechanism can be exercised without a live site.
    #[test]
    fn corpus_covers_both_polarities_for_the_new_deterministic_mechanisms() {
        let corpus = load_corpus();
        for criterion_id in ["10.1", "11.5", "1.9"] {
            let pages: Vec<&TestPage> = corpus
                .all_pages()
                .iter()
                .filter(|p| p.criterion_id == criterion_id)
                .collect();
            assert!(
                pages.iter().any(|p| p.expected_status == "Fail"),
                "{criterion_id} needs a known-bad page, found {:?}",
                pages.iter().map(|p| &p.name).collect::<Vec<_>>()
            );
            assert!(
                pages.iter().any(|p| p.expected_status == "Pass"),
                "{criterion_id} needs a known-good page, found {:?}",
                pages.iter().map(|p| &p.name).collect::<Vec<_>>()
            );
        }
    }
}
