use crate::config::AgentConfig;
use crate::criteria_defs::VISUAL_CRITERIA;
use crate::error::AgentError;
use crate::prompts::{page_discovery_preamble, PromptBuilder};
use crate::ratelimit::{ModelTier, Ratelimiter};
use crate::verify::{map_automatic_response, map_verdict, unresolved_automatic_results};
use rgaa_core::{
    Classification, Criterion, CriterionResult, CriterionStatus, LlmProvenance, ResponseFormat,
};
use rgaa_holo::{HoloClient, HoloResponse, PageContext};
use rgaa_spider::SpiderTool;
use rig_agent::agent::Agent;
use rig_agent::client::AgentClientExt;
use rig_core::providers::openai;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Consecutive LLM call failures (across the whole shared agent, not just
/// one audit) before the circuit breaker trips and further calls fail loud
/// instead of being attempted.
const CIRCUIT_BREAKER_THRESHOLD: u32 = 5;

/// How long the breaker stays open before letting a single trial call
/// through again (half-open). A transient blip (an API-side 404, a dropped
/// connection, a local backend hiccup) shouldn't permanently fail the rest
/// of a multi-hour audit — only a trial call that *also* fails re-opens it
/// for another cooldown window.
const CIRCUIT_BREAKER_COOLDOWN: Duration = Duration::from_secs(60);

/// Picks the model tier for `criterion_id`: criteria that need visual
/// understanding (see [`VISUAL_CRITERIA`]) route to the reasoning tier,
/// everything else to the cheaper tactical tier.
fn tier_for(criterion_id: &str) -> ModelTier {
    if VISUAL_CRITERIA.contains(&criterion_id) {
        ModelTier::Reasoning
    } else {
        ModelTier::Tactical
    }
}

/// Batch evaluation response from the LLM
#[derive(Deserialize, Debug, Clone)]
struct BatchEvaluationResponse {
    /// Echoed back by the model — the batch prompt asks for it explicitly.
    /// Results are matched on this, never on array position: a model that
    /// reorders or omits an element would otherwise have its verdict recorded
    /// against a different RGAA criterion.
    #[serde(default)]
    criterion_id: String,
    verdict: String,
    confidence: f64,
    justification: String,
}

/// Maps one batch reply onto exactly the requested criteria. Missing or
/// duplicated IDs are unresolved; they must never trigger another Holo call.
fn map_batch_responses(
    criteria: &[Criterion],
    responses: &[BatchEvaluationResponse],
) -> HashMap<String, CriterionResult> {
    let requested: std::collections::HashSet<&str> =
        criteria.iter().map(|criterion| criterion.id).collect();
    let mut by_id: HashMap<&str, &BatchEvaluationResponse> = HashMap::new();
    let mut duplicated = std::collections::HashSet::new();

    for response in responses {
        let id = response.criterion_id.trim();
        if !requested.contains(id) {
            continue;
        }
        if by_id.insert(id, response).is_some() {
            duplicated.insert(id);
        }
    }

    let mut results = HashMap::with_capacity(criteria.len());
    for criterion in criteria {
        let response = by_id
            .get(criterion.id)
            .copied()
            .filter(|_| !duplicated.contains(criterion.id));
        let result = if let Some(response) = response {
            let verdict = map_verdict(&HoloResponse {
                verdict: response.verdict.clone(),
                confidence: response.confidence,
                justification: response.justification.clone(),
            });
            CriterionResult {
                criterion_id: criterion.id.to_string(),
                title: criterion.title.to_string(),
                classification: criterion.classification,
                status: verdict,
                violations: vec![],
                confidence: None,
                raw_confidence: Some(response.confidence),
                justification: Some(response.justification.clone()),
                source: "agent-batch".to_string(),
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
        } else {
            CriterionResult {
                criterion_id: criterion.id.to_string(),
                title: criterion.title.to_string(),
                classification: criterion.classification,
                status: CriterionStatus::NeedsReview,
                violations: vec![],
                confidence: None,
                raw_confidence: None,
                justification: Some(
                    "Holo batch response has no unique answer for this criterion".to_string(),
                ),
                source: "agent-batch-incomplete".to_string(),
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
        };
        results.insert(criterion.id.to_string(), result);
    }
    results
}

fn unresolved_batch_results(
    criteria: &[Criterion],
    reason: &str,
) -> HashMap<String, CriterionResult> {
    criteria
        .iter()
        .map(|criterion| {
            (
                criterion.id.to_string(),
                CriterionResult {
                    criterion_id: criterion.id.to_string(),
                    title: criterion.title.to_string(),
                    classification: criterion.classification,
                    status: CriterionStatus::NotTested,
                    violations: vec![],
                    confidence: None,
                    raw_confidence: None,
                    justification: Some(reason.to_string()),
                    source: "agent-error".to_string(),
                    citations: vec![],
                    considered_sources: vec![],
                    tests: vec![],
                    automated_verdict: None,
                    verdict_basis: Vec::new(),
                    evidence: Vec::new(),
                    confidence_calibration_version: None,
                    review_required: true,
                    review_reason: Some("llm_unavailable".to_string()),
                    verified_status: None,
                    review_events: Vec::new(),
                },
            )
        })
        .collect()
}

/// Extracts the outermost JSON array from `text`.
///
/// Models routinely wrap the array in a ```json fence or a sentence of prose,
/// which makes a bare `serde_json::from_str` on the whole reply fail.
fn extract_json_array(text: &str) -> Option<&str> {
    let start = text.find('[')?;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, c) in text[start..].char_indices() {
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[start..=start + offset]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Number of criteria to evaluate per batch LLM call.
/// Default: 5 (balances prompt size vs. number of API calls).
const BATCH_SIZE: usize = 5;

/// RGAA agentic evaluator for IA-assistée criteria.
///
/// Holds one agent per [`ModelTier`] — the tactical tier for most criteria,
/// the reasoning tier for the visual/hard ones [`tier_for`] routes there —
/// each on the model its `RGAA_LLM_MODEL_TACTICAL` / `RGAA_LLM_MODEL_REASONING`
/// variable names, both against the provider resolved by
/// [`rgaa_core::LlmSettings`]. When neither tier is overridden the two
/// agents run the same model, which is the single-model setup this used to
/// hardcode. Token-bucket rate limiting is applied per tier. Conversation
/// memory and vector retrieval are available via [`LanceDbMemory`] and
/// [`LanceDbVectorStore`] but are not yet integrated into the evaluation path.
#[derive(Clone)]
pub struct RgaaAgent {
    /// Agent for [`ModelTier::Tactical`].
    tactical: Agent,
    /// Agent for [`ModelTier::Reasoning`]; the same model as `tactical`
    /// unless the operator set a reasoning-specific one.
    reasoning: Agent,
    /// One-shot agents for automatic estimates. The page context is already
    /// supplied in the prompt, so these agents must not start a second crawl.
    automatic_tactical: Agent,
    automatic_reasoning: Agent,
    /// What a tactical-tier call records as having run with. Captured at
    /// build time from the same [`AgentConfig::params`] the agents were
    /// built from, so it cannot drift from what is on the wire.
    provenance_tactical: LlmProvenance,
    /// As `provenance_tactical`, for the reasoning tier.
    provenance_reasoning: LlmProvenance,
    rate_limiter: Arc<Ratelimiter>,
    agent_concurrency: usize,
    /// Shared across every clone (and every concurrent task spawned from
    /// `run_ia_assiste`/`run_partially_automatable`) so a real outage trips
    /// the breaker for the whole audit, not just one task's local retries.
    consecutive_failures: Arc<AtomicU32>,
    /// When the breaker last tripped (or last re-tripped on a failed
    /// half-open trial); `None` while closed. Gates the half-open retry in
    /// [`Self::breaker_open`].
    tripped_at: Arc<Mutex<Option<Instant>>>,
}

impl RgaaAgent {
    /// Estimate every supplied criterion, including human routes, in bounded batches.
    ///
    /// Borrows the input and renders page context once. Transport failures and
    /// invalid responses return unresolved entries for every affected ID; model
    /// predictions remain separate from verified verdicts and raw confidence
    /// remains uncalibrated. Prior results provide context, never default verdicts.
    #[tracing::instrument(skip_all, fields(criteria_count = criteria.len()))]
    pub async fn run_automatic_estimates(
        &self,
        criteria: &[Criterion],
        page_context: &PageContext,
        prior_results: &[CriterionResult],
    ) -> HashMap<String, CriterionResult> {
        use futures::stream::{self, StreamExt};
        let rendered = Arc::new(PromptBuilder::render_context(page_context));
        let prior_results = Arc::new(prior_results.to_vec());
        let batches: Vec<Vec<Criterion>> = criteria
            .chunks(BATCH_SIZE)
            .map(<[Criterion]>::to_vec)
            .collect();
        stream::iter(batches)
            .map(|batch| {
                let rendered = Arc::clone(&rendered);
                let prior_results = Arc::clone(&prior_results);
                async move {
                    let ids = batch
                        .iter()
                        .map(|criterion| criterion.id)
                        .collect::<Vec<_>>()
                        .join(",");
                    let tier = if batch.iter().any(|criterion| matches!(tier_for(criterion.id), ModelTier::Reasoning)) {
                        ModelTier::Reasoning
                    } else {
                        ModelTier::Tactical
                    };
                    if self.breaker_open() {
                        return unresolved_automatic_results(&batch, "automatic estimate circuit breaker is open");
                    }
                    let prompt = PromptBuilder::build_automatic_from_rendered(&batch, &rendered, &prior_results);
                    self.rate_limiter.acquire(tier).await;
                    match self
                        .prompt_automatic_measured(tier, &prompt, &ids)
                        .await
                    {
                        Ok(response) => {
                            self.record_success();
                            // Same contract as the batch path below: models wrap
                            // the array in a ```json fence or a line of prose, so
                            // parse the extracted array first and fall back to the
                            // raw reply. Without this a fenced reply fails the
                            // whole batch on ordinary provider output, not only
                            // on an outage, and every criterion in it becomes
                            // agent-estimate-incomplete with no verdict.
                            let json = extract_json_array(&response).unwrap_or(&response);
                            map_automatic_response(&batch, json)
                        }
                        Err(error) => {
                            self.record_failure();
                            tracing::warn!(criteria = %ids, error = %error, "automatic estimate failed");
                            unresolved_automatic_results(&batch, "automatic estimate provider call failed")
                        }
                    }
                }
            })
            .buffer_unordered(self.agent_concurrency)
            .fold(HashMap::with_capacity(criteria.len()), |mut results, batch| async move {
                results.extend(batch);
                results
            })
            .await
    }

    /// Builds the agent and rate limiter.
    ///
    /// # Errors
    /// Returns [`AgentError`] if the OpenAI-compatible client or the rate
    /// limiter fails to initialize.
    #[tracing::instrument(skip_all)]
    pub async fn new(config: &AgentConfig) -> Result<Self, AgentError> {
        if config.agent_concurrency == 0 {
            return Err(AgentError::Config("agent_concurrency must be > 0".into()));
        }
        // 1. One OpenAI-compatible client for the configured provider —
        //    MyIA, OpenAI, Groq, a local Ollama, anything in
        //    `rgaa_core::PROVIDERS`. Both tiers share it: they differ by
        //    model, not by endpoint.
        let client = openai::Client::builder()
            .base_url(&config.base_url)
            .api_key(&config.api_key)
            // Without an explicit HTTP backend, rig builds a default
            // `reqwest::Client` with no timeout of its own, so the resolved
            // `RGAA_LLM_TIMEOUT_SECS` (and the 600s local default that slow
            // CPU inference needs) would never reach the wire.
            .http_client(config.http_client()?)
            .build()
            .map_err(|e| AgentError::RigAgent(e.to_string()))?
            .completions_api();

        // 2. Create rate limiter from config (tactical/reasoning RPM)
        let rate_limiter = Arc::new(Ratelimiter::new(config.tactical_rpm, config.reasoning_rpm));

        // 3. Build one agent per tier. When both tiers resolve to the same
        //    model this builds the same agent twice, which is cheap — no
        //    request is issued until `prompt`.
        //
        //    `response_format` is deliberately left out of the extra body
        //    here while `rgaa-holo`'s transport sends it: a rig agent carries
        //    one fixed body for every prompt it serves, and this one serves
        //    both `evaluate_batch` (an *array* of verdicts) and
        //    `evaluate_criterion` (a single verdict object). Constraining it
        //    to either schema makes the other prompt unanswerable. The
        //    thinking switches and the sampling parameters have no such
        //    conflict and are sent on both paths, identically.
        let params = config.params;
        let extra_body = params.extra_body_without_response_format();
        let build_agent = |model: &str| {
            let mut builder = client.agent(model);
            // Temperature and top_p are alternative sampling controls.
            if params.top_p.is_none() {
                builder = builder.temperature(params.temperature);
            }
            builder = builder.max_tokens(u64::from(params.max_tokens));
            if !extra_body.is_empty() {
                builder = builder.additional_params(serde_json::Value::Object(extra_body.clone()));
            }
            builder
                .preamble(
                    "You are an RGAA accessibility expert. Evaluate criteria and provide verdicts.",
                )
                .append_preamble(&page_discovery_preamble())
                .tool(SpiderTool::new())
                // Without this, rig-agent's implicit budget is a single model
                // call (see rig-agent's `default_max_turns` docs); a model that
                // reaches for `crawl_site` instead of answering directly then
                // has no turn left to read the tool result and produce a
                // verdict, and fails with MaxTurnsError. Use the configured
                // budget so models that need more than one tool round can still
                // return an evidence-based verdict.
                .default_max_turns(config.max_turns)
                .build()
        };
        let build_automatic_agent = |model: &str| {
            let mut builder = client.agent(model);
            if params.top_p.is_none() {
                builder = builder.temperature(params.temperature);
            }
            builder = builder.max_tokens(u64::from(params.max_tokens));
            if !extra_body.is_empty() {
                builder = builder.additional_params(serde_json::Value::Object(extra_body.clone()));
            }
            builder
                .preamble(
                    "You are an RGAA accessibility expert. Evaluate only the supplied page evidence and criteria. Do not browse or crawl; return the requested JSON verdicts.",
                )
                .default_max_turns(1)
                .build()
        };

        let agent_provenance = |model| {
            let mut provenance = config.provenance(model);
            // This agent serves both array and object prompts, so no fixed
            // response schema is sent on this path.
            provenance.response_format = ResponseFormat::None.as_str().to_string();
            provenance
        };
        let provenance_tactical = agent_provenance(config.model_tactical());
        let provenance_reasoning = agent_provenance(config.model_reasoning());

        tracing::info!(
            provider = %config.provider,
            base_url = %config.base_url,
            model_tactical = %config.model_tactical(),
            model_reasoning = %config.model_reasoning(),
            temperature = ?params.top_p.is_none().then_some(params.temperature),
            max_tokens = params.max_tokens,
            enable_thinking = ?params.enable_thinking,
            tactical_rpm = config.tactical_rpm,
            reasoning_rpm = config.reasoning_rpm,
            agent_concurrency = config.agent_concurrency,
            "LLM route configured"
        );
        if params.response_format != ResponseFormat::None {
            tracing::info!(
                response_format = params.response_format.as_str(),
                "response_format applies to the rgaa-holo transport only; \
                 the agent path sends none (its batch prompt answers with an array)"
            );
        }

        Ok(Self {
            tactical: build_agent(config.model_tactical()),
            reasoning: build_agent(config.model_reasoning()),
            automatic_tactical: build_automatic_agent(config.model_tactical()),
            automatic_reasoning: build_automatic_agent(config.model_reasoning()),
            provenance_tactical,
            provenance_reasoning,
            rate_limiter,
            // Floored at 1 independently of `AgentConfig::from_env`, which
            // already drops a zero: the field is public, so a hand-built
            // config could still carry one, and `buffer_unordered(0)` never
            // polls its source stream — the audit would hang rather than fail.
            agent_concurrency: config.agent_concurrency.max(1),
            consecutive_failures: Arc::new(AtomicU32::new(0)),
            tripped_at: Arc::new(Mutex::new(None)),
        })
    }

    /// What a call on `tier` runs with: effective model, temperature, token
    /// budget, thinking flag and output constraint.
    ///
    /// A bake-off run records this next to its verdicts; without it, a
    /// comparison between two models cannot be re-read later for *which*
    /// parameters produced it.
    #[must_use]
    pub fn provenance(&self, tier: ModelTier) -> &LlmProvenance {
        match tier {
            ModelTier::Tactical => &self.provenance_tactical,
            ModelTier::Reasoning => &self.provenance_reasoning,
        }
    }

    /// Runs one prompt on `tier`'s agent and emits its cost event (#122).
    /// `criteria` names what the call evaluated, comma-separated; a batch
    /// call is recorded once for the whole batch, not split per criterion.
    async fn prompt_measured(
        &self,
        tier: ModelTier,
        prompt: &str,
        criteria: &str,
    ) -> Result<String, rig_agent::completion::PromptError> {
        let tier_name = match tier {
            ModelTier::Tactical => "tactical",
            ModelTier::Reasoning => "reasoning",
        };
        crate::metrics::measured_prompt(self.agent_for(tier), tier_name, prompt, criteria).await
    }

    /// Runs an automatic estimate on the one-shot agent that cannot launch a
    /// redundant site crawl, while recording the same per-batch cost event.
    async fn prompt_automatic_measured(
        &self,
        tier: ModelTier,
        prompt: &str,
        criteria: &str,
    ) -> Result<String, rig_agent::completion::PromptError> {
        let tier_name = match tier {
            ModelTier::Tactical => "tactical",
            ModelTier::Reasoning => "reasoning",
        };
        crate::metrics::measured_prompt(self.automatic_agent_for(tier), tier_name, prompt, criteria)
            .await
    }

    /// The agent bound to `tier`'s model.
    fn agent_for(&self, tier: ModelTier) -> &Agent {
        match tier {
            ModelTier::Tactical => &self.tactical,
            ModelTier::Reasoning => &self.reasoning,
        }
    }

    fn automatic_agent_for(&self, tier: ModelTier) -> &Agent {
        match tier {
            ModelTier::Tactical => &self.automatic_tactical,
            ModelTier::Reasoning => &self.automatic_reasoning,
        }
    }

    /// True when the shared circuit breaker is open — repeated provider failures have
    /// already been observed, so further calls fail loud instead of piling
    /// more failed requests (and NeedsReview filler) onto a dead upstream.
    ///
    /// The breaker is half-open once [`CIRCUIT_BREAKER_COOLDOWN`] has
    /// elapsed since it tripped: this returns `false` for a single trial
    /// call (racing concurrent callers may each see `false` and each spend
    /// a call, which is acceptable — `buffer_unordered` callers run at
    /// concurrency 1), and [`Self::record_failure`] re-arms the cooldown if
    /// that trial also fails.
    fn breaker_open(&self) -> bool {
        if self.consecutive_failures.load(Ordering::Acquire) < CIRCUIT_BREAKER_THRESHOLD {
            return false;
        }
        let tripped_at = *self.tripped_at.lock().expect("tripped_at mutex poisoned");
        match tripped_at {
            Some(t) => t.elapsed() < CIRCUIT_BREAKER_COOLDOWN,
            None => false,
        }
    }

    fn record_success(&self) {
        self.consecutive_failures.store(0, Ordering::Release);
        *self.tripped_at.lock().expect("tripped_at mutex poisoned") = None;
    }

    /// Records a failure and returns the new consecutive-failure count.
    fn record_failure(&self) -> u32 {
        let failures = self.consecutive_failures.fetch_add(1, Ordering::AcqRel) + 1;
        if failures >= CIRCUIT_BREAKER_THRESHOLD {
            *self.tripped_at.lock().expect("tripped_at mutex poisoned") = Some(Instant::now());
        }
        failures
    }

    /// Evaluates a single IA-assistée criterion against the given page context.
    ///
    /// Renders `page_context` and builds the evaluator prompt with
    /// [`PromptBuilder`]; prefer [`Self::run_ia_assiste`] when evaluating
    /// several criteria against the same page, which renders the context
    /// once and reuses it. Queries the configured model on the tier [`tier_for`]
    /// picks for this criterion, and maps the structured [`HoloResponse`] to
    /// a [`CriterionStatus`] via [`map_verdict`]. On model failure the
    /// criterion is flagged [`CriterionStatus::NeedsReview`] with the error
    /// captured in the justification; if the shared circuit breaker is
    /// already open, no call is attempted and the criterion is flagged
    /// [`CriterionStatus::Error`] instead.
    #[tracing::instrument(skip_all)]
    pub async fn evaluate_criterion(
        &self,
        criterion: &Criterion,
        page_context: &PageContext,
    ) -> CriterionResult {
        let rendered_context = PromptBuilder::render_context(page_context);
        self.evaluate_criterion_rendered(criterion, &rendered_context)
            .await
    }

    /// As [`Self::evaluate_criterion`], but takes an already-rendered page
    /// context (see [`PromptBuilder::render_context`]) instead of rendering
    /// it fresh — the shape `run_ia_assiste` uses to render once per URL.
    async fn evaluate_criterion_rendered(
        &self,
        criterion: &Criterion,
        rendered_context: &str,
    ) -> CriterionResult {
        if self.breaker_open() {
            tracing::warn!(
                criterion = criterion.id,
                "circuit breaker open; skipping LLM call"
            );
            return CriterionResult {
                criterion_id: criterion.id.to_string(),
                title: criterion.title.to_string(),
                classification: Classification::IaAssiste,
                status: CriterionStatus::Error,
                violations: vec![],
                confidence: None,
                raw_confidence: None,
                justification: Some(
                    "llm_unavailable: circuit breaker open after consecutive failures".to_string(),
                ),
                source: "agent-circuit-breaker".to_string(),
                citations: vec![],
                considered_sources: vec![],
                tests: vec![],
                automated_verdict: None,
                verdict_basis: Vec::new(),
                evidence: Vec::new(),
                confidence_calibration_version: None,
                review_required: true,
                review_reason: Some("llm_unavailable".to_string()),
                verified_status: None,
                review_events: Vec::new(),
            };
        }

        let prompt = PromptBuilder::build_from_rendered(criterion.id, rendered_context);

        let tier = tier_for(criterion.id);
        self.rate_limiter.acquire(tier).await;

        match self
            .prompt_measured(tier, prompt.as_str(), criterion.id)
            .await
        {
            Ok(response) => {
                self.record_success();
                let parsed = HoloClient::extract_json(&response).unwrap_or_else(|| HoloResponse {
                    verdict: "na".to_string(),
                    confidence: 0.0,
                    justification: response.clone(),
                });
                let status = map_verdict(&parsed);
                CriterionResult {
                    criterion_id: criterion.id.to_string(),
                    title: criterion.title.to_string(),
                    classification: Classification::IaAssiste,
                    status,
                    violations: vec![],
                    confidence: None,
                    raw_confidence: Some(parsed.confidence),
                    justification: Some(parsed.justification),
                    source: "agent".to_string(),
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
            Err(e) => {
                let failures = self.record_failure();
                if failures >= CIRCUIT_BREAKER_THRESHOLD {
                    tracing::warn!(
                        consecutive_failures = failures,
                        "LLM circuit breaker tripped"
                    );
                }
                tracing::warn!(criterion = criterion.id, error = %e, "evaluation failed");
                CriterionResult {
                    criterion_id: criterion.id.to_string(),
                    title: criterion.title.to_string(),
                    classification: Classification::IaAssiste,
                    status: CriterionStatus::NeedsReview,
                    violations: vec![],
                    confidence: None,
                    raw_confidence: None,
                    justification: Some(format!("llm_unavailable: {e}")),
                    source: "agent-error".to_string(),
                    citations: vec![],
                    considered_sources: vec![],
                    tests: vec![],
                    automated_verdict: None,
                    verdict_basis: Vec::new(),
                    evidence: Vec::new(),
                    confidence_calibration_version: None,
                    review_required: true,
                    review_reason: Some("llm_unavailable".to_string()),
                    verified_status: None,
                    review_events: Vec::new(),
                }
            }
        }
    }

    /// Evaluates every criterion in `criteria`, returning a result map keyed by
    /// criterion id.
    ///
    /// Renders `page_context` once and reuses it across every criterion
    /// (rather than re-rendering per criterion) since all of them evaluate
    /// the same page. Uses bounded concurrency with the internal rate
    /// limiter, tiered per criterion by [`tier_for`], to avoid overwhelming
    /// the configured LLM provider while keeping evaluations parallel.
    ///
    /// Criteria are evaluated in batches of `BATCH_SIZE` to reduce the number
    /// of LLM API calls.
    pub async fn run_ia_assiste(
        self: std::sync::Arc<Self>,
        criteria: Vec<Criterion>,
        page_context: PageContext,
    ) -> HashMap<String, CriterionResult> {
        use futures::stream::{self, StreamExt};

        let rendered_context = Arc::new(PromptBuilder::render_context(&page_context));

        // Grouped by tier before chunking, so a batch never mixes tiers and
        // `tier_for`'s routing survives: forcing `Tactical` on every batch sent
        // the visual criteria to the cheap model and billed the wrong bucket.
        let mut tactical: Vec<Criterion> = Vec::new();
        let mut reasoning: Vec<Criterion> = Vec::new();
        for criterion in criteria {
            match tier_for(criterion.id) {
                ModelTier::Tactical => tactical.push(criterion),
                ModelTier::Reasoning => reasoning.push(criterion),
            }
        }

        let batches: Vec<(Vec<Criterion>, ModelTier)> = tactical
            .chunks(BATCH_SIZE)
            .map(|c| (c.to_vec(), ModelTier::Tactical))
            .chain(
                reasoning
                    .chunks(BATCH_SIZE)
                    .map(|c| (c.to_vec(), ModelTier::Reasoning)),
            )
            .collect();

        // Batches run concurrently up to `agent_concurrency` — awaiting them
        // one by one meant the configured concurrency was never used on this
        // path, which is the whole point of batching here.
        let concurrency = self.agent_concurrency;
        stream::iter(batches)
            .map(|(batch, tier)| {
                let self_ = self.clone();
                let rendered_context = rendered_context.clone();
                async move { self_.evaluate_batch(batch, rendered_context, tier).await }
            })
            .buffer_unordered(concurrency)
            .fold(HashMap::new(), |mut acc, batch_results| async move {
                acc.extend(batch_results);
                acc
            })
            .await
    }

    /// Evaluate a batch of criteria with a single LLM call
    async fn evaluate_batch(
        self: std::sync::Arc<Self>,
        criteria: Vec<Criterion>,
        rendered_context: Arc<String>,
        tier: ModelTier,
    ) -> HashMap<String, CriterionResult> {
        if criteria.is_empty() {
            return HashMap::new();
        }
        let criterion_ids: Vec<&str> = criteria.iter().map(|c| c.id).collect();

        // Build batch prompt
        let prompt = PromptBuilder::build_batch_from_rendered(&criterion_ids, &rendered_context);

        // The breaker gates the batch path too: without this, every batch of
        // a dead upstream spent a request and only the per-criterion fallback
        // ever tripped it, so other callers kept hammering it.
        if self.breaker_open() {
            tracing::warn!(criteria = ?criterion_ids, "circuit breaker open; skipping batch call");
            return unresolved_batch_results(&criteria, "Holo circuit breaker is open");
        }

        // Rate limit
        self.rate_limiter.acquire(tier).await;

        // Call LLM
        let response = match self
            .prompt_measured(tier, prompt.as_str(), &criterion_ids.join(","))
            .await
        {
            Ok(response) => {
                self.record_success();
                response
            }
            Err(e) => {
                let failures = self.record_failure();
                if failures >= CIRCUIT_BREAKER_THRESHOLD {
                    tracing::warn!(consecutive_failures = failures, "circuit breaker tripped");
                }
                tracing::warn!(criteria = ?criterion_ids, error = %e, "batch evaluation failed");
                return unresolved_batch_results(
                    &criteria,
                    &format!("Holo batch call failed: {e}"),
                );
            }
        };

        // Parse the batch response, keyed by the `criterion_id` the prompt
        // asks the model to echo. The array is extracted from the reply first
        // because models wrap it in a ```json fence or a line of prose.
        let batch_responses: Vec<BatchEvaluationResponse> = extract_json_array(&response)
            .and_then(|array| serde_json::from_str(array).ok())
            .or_else(|| serde_json::from_str(&response).ok())
            .unwrap_or_default();

        let results = map_batch_responses(&criteria, &batch_responses);
        let incomplete = results
            .values()
            .filter(|result| result.source == "agent-batch-incomplete")
            .count();
        if incomplete > 0 {
            tracing::warn!(
                missing_or_ambiguous = incomplete,
                of = criteria.len(),
                "Holo batch response was incomplete; unresolved criteria need review"
            );
        }
        results
    }

    /// Evaluates PartiallyAutomatable criteria that require human review.
    ///
    /// Unlike IA_ASSISTE criteria which may be fully machine-evaluated,
    /// PartiallyAutomatable criteria need human judgment on the portions
    /// not covered by automated checks. Results are marked [`CriterionStatus::NeedsReview`].
    pub async fn run_partially_automatable(
        self: std::sync::Arc<Self>,
        criteria: Vec<Criterion>,
        page_context: PageContext,
    ) -> HashMap<String, CriterionResult> {
        use futures::stream::{self, StreamExt};

        let rendered_context = Arc::new(PromptBuilder::render_context(&page_context));
        let concurrency = self.agent_concurrency;
        let results = stream::iter(criteria)
            .map(|criterion| {
                let self_ = self.clone();
                let rendered_context = rendered_context.clone();
                async move {
                    let result = self_
                        .evaluate_criterion_for_human_review(&criterion, &rendered_context)
                        .await;
                    (criterion.id.to_string(), result)
                }
            })
            .buffer_unordered(concurrency)
            .collect::<HashMap<_, _>>()
            .await;

        results
    }

    /// Evaluates a criterion where human review is required, from an
    /// already-rendered page context — see [`PromptBuilder::render_context`].
    async fn evaluate_criterion_for_human_review(
        &self,
        criterion: &Criterion,
        rendered_context: &str,
    ) -> CriterionResult {
        if self.breaker_open() {
            tracing::warn!(
                criterion = criterion.id,
                "circuit breaker open; skipping LLM call"
            );
            return CriterionResult {
                criterion_id: criterion.id.to_string(),
                title: criterion.title.to_string(),
                classification: criterion.classification,
                status: CriterionStatus::Error,
                violations: vec![],
                confidence: None,
                raw_confidence: None,
                justification: Some(
                    "llm_unavailable: circuit breaker open after consecutive failures".to_string(),
                ),
                source: "agent-circuit-breaker".to_string(),
                citations: vec![],
                considered_sources: vec![],
                tests: vec![],
                automated_verdict: None,
                verdict_basis: Vec::new(),
                evidence: Vec::new(),
                confidence_calibration_version: None,
                review_required: true,
                review_reason: Some("llm_unavailable".to_string()),
                verified_status: None,
                review_events: Vec::new(),
            };
        }

        let prompt = PromptBuilder::build_from_rendered(criterion.id, rendered_context);

        let tier = tier_for(criterion.id);
        self.rate_limiter.acquire(tier).await;

        match self
            .prompt_measured(tier, prompt.as_str(), criterion.id)
            .await
        {
            Ok(response) => {
                self.record_success();
                let parsed = HoloClient::extract_json(&response).unwrap_or_else(|| HoloResponse {
                    verdict: "na".to_string(),
                    confidence: 0.0,
                    justification: response.clone(),
                });
                let _ = map_verdict(&parsed);
                CriterionResult {
                    criterion_id: criterion.id.to_string(),
                    title: criterion.title.to_string(),
                    classification: criterion.classification,
                    status: CriterionStatus::NeedsReview,
                    violations: vec![],
                    confidence: None,
                    raw_confidence: Some(parsed.confidence),
                    justification: Some(parsed.justification),
                    source: "agent".to_string(),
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
            Err(e) => {
                let failures = self.record_failure();
                if failures >= CIRCUIT_BREAKER_THRESHOLD {
                    tracing::warn!(
                        consecutive_failures = failures,
                        "LLM circuit breaker tripped"
                    );
                }
                tracing::warn!(criterion = criterion.id, error = %e, "evaluation failed");
                CriterionResult {
                    criterion_id: criterion.id.to_string(),
                    title: criterion.title.to_string(),
                    classification: criterion.classification,
                    status: CriterionStatus::NeedsReview,
                    violations: vec![],
                    confidence: None,
                    raw_confidence: None,
                    justification: Some(format!("llm_unavailable: {e}")),
                    source: "agent-error".to_string(),
                    citations: vec![],
                    considered_sources: vec![],
                    tests: vec![],
                    automated_verdict: None,
                    verdict_basis: Vec::new(),
                    evidence: Vec::new(),
                    confidence_calibration_version: None,
                    review_required: true,
                    review_reason: Some("llm_unavailable".to_string()),
                    verified_status: None,
                    review_events: Vec::new(),
                }
            }
        }
    }
}

#[cfg(test)]
mod batch_tests {
    use super::*;

    fn parse(text: &str) -> Vec<BatchEvaluationResponse> {
        extract_json_array(text)
            .and_then(|a| serde_json::from_str(a).ok())
            .or_else(|| serde_json::from_str(text).ok())
            .unwrap_or_default()
    }

    #[test]
    fn extracts_the_array_from_a_fenced_reply() {
        // The usual shape of a model reply: prose, a ```json fence, more prose.
        let reply = "Voici mon analyse :\n```json\n[{\"criterion_id\":\"1.1\",\
                     \"verdict\":\"pass\",\"confidence\":0.9,\"justification\":\"ok\"}]\n```\nFin.";
        let parsed = parse(reply);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].criterion_id, "1.1");
        assert_eq!(parsed[0].verdict, "pass");
    }

    #[test]
    fn extracts_a_bare_array_too() {
        let reply =
            r#"[{"criterion_id":"3.1","verdict":"fail","confidence":0.5,"justification":"x"}]"#;
        assert_eq!(parse(reply)[0].criterion_id, "3.1");
    }

    #[test]
    fn a_bracket_inside_a_string_does_not_end_the_array() {
        let reply = r#"[{"criterion_id":"1.1","verdict":"fail","confidence":0.5,
                        "justification":"le texte ] et [ sont cités"}]"#;
        let parsed = parse(reply);
        assert_eq!(parsed.len(), 1);
        assert!(parsed[0].justification.contains(']'));
    }

    #[test]
    fn nothing_parsable_yields_no_responses_rather_than_a_wrong_one() {
        assert!(parse("Je n'ai pas pu évaluer ces critères.").is_empty());
        assert!(parse("").is_empty());
    }

    /// The mapping rule this whole rewrite exists for: a reordered or partial
    /// batch must never land a verdict on the wrong criterion.
    #[test]
    fn responses_are_matched_by_id_not_by_position() {
        let reply = r#"[
            {"criterion_id":"3.1","verdict":"fail","confidence":0.8,"justification":"contraste"},
            {"criterion_id":"1.1","verdict":"pass","confidence":0.9,"justification":"alt ok"}
        ]"#;
        let parsed = parse(reply);
        let by_id: HashMap<&str, &BatchEvaluationResponse> = parsed
            .iter()
            .map(|r| (r.criterion_id.as_str(), r))
            .collect();

        // Positional mapping would have given 1.1 the "fail" meant for 3.1.
        assert_eq!(by_id["1.1"].verdict, "pass");
        assert_eq!(by_id["3.1"].verdict, "fail");
    }

    #[test]
    fn a_criterion_absent_from_the_response_has_no_entry() {
        // It must fall through to individual evaluation, not be defaulted to
        // "na" — a verdict the model never gave.
        let reply =
            r#"[{"criterion_id":"1.1","verdict":"pass","confidence":0.9,"justification":"ok"}]"#;
        let parsed = parse(reply);
        let by_id: HashMap<&str, &BatchEvaluationResponse> = parsed
            .iter()
            .map(|r| (r.criterion_id.as_str(), r))
            .collect();
        assert!(by_id.contains_key("1.1"));
        assert!(!by_id.contains_key("3.1"));
    }

    #[test]
    fn criteria_split_into_batches_keep_their_tier() {
        // 1.1 is textual, 3.1 needs the visual model: grouping by tier first is
        // what stops a batch from being billed and answered on the wrong one.
        assert_eq!(tier_for("3.1"), ModelTier::Reasoning);
        assert_eq!(tier_for("1.1"), ModelTier::Tactical);
    }

    #[test]
    fn missing_batch_answers_become_review_results_without_individual_fallback() {
        let criteria = [
            rgaa_core::RgaaCriteria::find("1.1")
                .expect("1.1 is in the catalog")
                .clone(),
            rgaa_core::RgaaCriteria::find("3.1")
                .expect("3.1 is in the catalog")
                .clone(),
        ];
        let responses = parse(
            r#"[{"criterion_id":"1.1","verdict":"pass","confidence":0.9,"justification":"alt présent"}]"#,
        );

        let results = map_batch_responses(&criteria, &responses);

        assert_eq!(results.len(), 2);
        assert_eq!(results["1.1"].status, CriterionStatus::Pass);
        assert_eq!(results["3.1"].status, CriterionStatus::NeedsReview);
        assert_eq!(results["3.1"].source, "agent-batch-incomplete");
        assert!(results["3.1"]
            .justification
            .as_deref()
            .is_some_and(|reason| reason.contains("no unique answer")));
    }

    #[test]
    fn duplicate_batch_answers_are_unresolved_instead_of_retried_individually() {
        let criteria = [rgaa_core::RgaaCriteria::find("1.1")
            .expect("1.1 is in the catalog")
            .clone()];
        let responses = parse(
            r#"[
                {"criterion_id":"1.1","verdict":"pass","confidence":0.9,"justification":"first"},
                {"criterion_id":"1.1","verdict":"fail","confidence":0.9,"justification":"second"}
            ]"#,
        );

        let results = map_batch_responses(&criteria, &responses);

        assert_eq!(results["1.1"].status, CriterionStatus::NeedsReview);
        assert_eq!(results["1.1"].source, "agent-batch-incomplete");
    }
}
