//! Provider-agnostic [`LlmBackend`] over the shared chat transport.
//!
//! [`HoloClient`](crate::HoloClient) and [`OllamaClient`](crate::OllamaClient)
//! remain as the two named, directly-constructible clients; this is the one
//! every `RGAA_LLM_PROVIDER` resolves to, built from an
//! [`LlmSettings`] rather than from a hardcoded endpoint.

use crate::backend::LlmBackend;
use crate::transport::{ChatTransport, HoloResponse};
use async_trait::async_trait;
use rgaa_core::{LlmProvenance, LlmSettings, RgaaError};

/// A backend bound to one resolved provider route.
#[derive(Debug, Clone)]
pub struct ChatBackend {
    transport: ChatTransport,
    /// `false` in `off` mode (Souverain): no request may be sent, not even to
    /// a client-hosted endpoint (ticket #440).
    model_calls_allowed: bool,
}

impl ChatBackend {
    /// Builds a backend for `settings`, on the tier-agnostic
    /// [`LlmSettings::model`].
    ///
    /// # Errors
    /// Returns [`RgaaError::Llm`] if the HTTP client cannot be built.
    pub fn new(settings: &LlmSettings) -> Result<Self, RgaaError> {
        Self::with_model(settings, settings.model.clone())
    }

    /// As [`Self::new`], on an explicit model — the caller picks it from
    /// [`LlmSettings::model_tactical`] or
    /// [`LlmSettings::model_reasoning`] when it runs tiered.
    ///
    /// # Errors
    /// Returns [`RgaaError::Llm`] if the HTTP client cannot be built.
    pub fn with_model(settings: &LlmSettings, model: String) -> Result<Self, RgaaError> {
        // The provider table is `&'static`, so its name can serve as the
        // transport's static label without leaking a `String`.
        let transport = ChatTransport::new(
            settings.provider.name,
            settings.chat_completions_url(),
            model,
            settings.api_key_opt(),
            settings.timeout,
            settings.params,
        )?;
        Ok(Self {
            transport,
            model_calls_allowed: settings.mode.allows_model_calls(),
        })
    }

    /// Refuses a call in `off` mode before any HTTP client can send one.
    fn guard(&self) -> Result<(), RgaaError> {
        if self.model_calls_allowed {
            Ok(())
        } else {
            Err(RgaaError::Llm {
                message: "RGAA_LLM_MODE=off : aucun appel modèle n'est autorisé (Souverain)".into(),
                code: Some("LLM_MODE_OFF".to_string()),
            })
        }
    }

    /// The parameters a call through this backend runs with — the same
    /// [`LlmSettings::params`] the `rig` agent reads, recorded as sent.
    #[must_use]
    pub fn provenance(&self) -> LlmProvenance {
        self.transport.provenance()
    }

    /// Full chat-completions URL this backend posts to.
    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.transport.endpoint
    }

    /// Override the endpoint. Primarily used by tests against a mock server.
    #[must_use]
    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.transport.endpoint = endpoint.into();
        self
    }

    /// Opt in to returning accessible Mistral thinking blocks separately
    /// from the verdict through [`Self::evaluate_with_diagnostics`].
    #[must_use]
    pub fn with_thinking_diagnostics(mut self) -> Self {
        self.transport.capture_thinking = true;
        self
    }

    /// Evaluates a prompt and returns optional thinking as a separate
    /// diagnostic artifact. The verdict always comes from final `text`.
    ///
    /// # Errors
    /// Returns [`RgaaError`] when model calls are disabled or the transport
    /// cannot complete or parse the response.
    #[must_use]
    pub async fn evaluate_with_diagnostics(
        &self,
        prompt: &str,
    ) -> Result<(HoloResponse, Option<String>), RgaaError> {
        self.guard()?;
        self.transport
            .complete_with_diagnostics(ChatTransport::text_messages(prompt))
            .await
    }
}

#[async_trait]
impl LlmBackend for ChatBackend {
    fn name(&self) -> &'static str {
        self.transport.label
    }

    fn model(&self) -> &str {
        &self.transport.model
    }

    async fn evaluate(&self, prompt: &str) -> Result<HoloResponse, RgaaError> {
        self.guard()?;
        self.transport
            .complete(ChatTransport::text_messages(prompt))
            .await
    }

    async fn evaluate_multimodal(
        &self,
        prompt: &str,
        image_base64: Option<&str>,
    ) -> Result<HoloResponse, RgaaError> {
        self.guard()?;
        let messages = ChatTransport::multimodal_messages(prompt, image_base64)?;
        self.transport.complete(messages).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::spawn_mock_server;

    fn settings(pairs: &[(&str, &str)]) -> LlmSettings {
        let owned: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        LlmSettings::from_env_with(move |k| {
            owned
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
        })
        .unwrap()
    }

    #[test]
    fn name_and_model_come_from_the_resolved_route() {
        let b = ChatBackend::new(&settings(&[
            ("RGAA_LLM_PROVIDER", "groq"),
            ("RGAA_LLM_API_KEY", "k"),
            ("RGAA_LLM_MODEL", "llama-3.3-70b-versatile"),
        ]))
        .unwrap();
        assert_eq!(b.name(), "groq");
        assert_eq!(b.model(), "llama-3.3-70b-versatile");
        assert_eq!(
            b.endpoint(),
            "https://api.groq.com/openai/v1/chat/completions"
        );
    }

    #[test]
    fn a_tier_model_overrides_the_default_one() {
        let s = settings(&[
            ("RGAA_LLM_PROVIDER", "ollama"),
            ("RGAA_LLM_MODEL", "base"),
            ("RGAA_LLM_MODEL_REASONING", "big"),
        ]);
        let b = ChatBackend::with_model(&s, s.model_reasoning.clone()).unwrap();
        assert_eq!(b.model(), "big");
    }

    #[test]
    fn debug_redacts_the_api_key() {
        let b = ChatBackend::new(&settings(&[
            ("RGAA_LLM_PROVIDER", "openai"),
            ("RGAA_LLM_MODE", "managed"),
            ("RGAA_LLM_BASE_URL", "https://api.openai.com/v1"),
            ("RGAA_LLM_API_KEY", "sk-super-secret"),
            ("RGAA_LLM_MODEL", "gpt-4o-mini"),
        ]))
        .unwrap();
        let dbg = format!("{b:?}");
        assert!(!dbg.contains("sk-super-secret"), "{dbg}");
        assert!(dbg.contains("[redacted]"), "{dbg}");
    }

    #[tokio::test]
    async fn evaluate_sends_the_key_and_model_and_parses_the_verdict() {
        let server =
            spawn_mock_server(r#"{"verdict":"fail","confidence":0.8,"justification":"x"}"#);
        let backend = ChatBackend::new(&settings(&[
            ("RGAA_LLM_PROVIDER", "openai"),
            ("RGAA_LLM_MODE", "managed"),
            ("RGAA_LLM_BASE_URL", "https://api.openai.com/v1"),
            ("RGAA_LLM_API_KEY", "test-key"),
            ("RGAA_LLM_MODEL", "gpt-4o-mini"),
        ]))
        .unwrap()
        .with_endpoint(server.url());

        let r = backend.evaluate("prompt").await.unwrap();
        assert_eq!(r.verdict, "fail");
        let req = server.last_request();
        assert!(
            req.to_ascii_lowercase()
                .contains("authorization: bearer test-key"),
            "{req}"
        );
        assert!(req.contains("gpt-4o-mini"), "{req}");
    }

    #[tokio::test]
    async fn configured_diagnostics_are_returned_separately_only_after_opt_in() {
        let fixture = include_str!("../tests/fixtures/mistral-thinking.json");
        let disabled_server = spawn_mock_server(fixture);
        let settings = settings(&[
            ("RGAA_LLM_PROVIDER", "ollama"),
            ("RGAA_LLM_MODEL", "fake-model"),
        ]);
        let disabled = ChatBackend::new(&settings)
            .unwrap()
            .with_endpoint(disabled_server.url());
        let (response, diagnostic) = disabled
            .evaluate_with_diagnostics("offline fixture")
            .await
            .unwrap();
        assert_eq!(response.verdict, "fail");
        assert!(diagnostic.is_none());

        let enabled_server = spawn_mock_server(fixture);
        let enabled = ChatBackend::new(&settings)
            .unwrap()
            .with_endpoint(enabled_server.url())
            .with_thinking_diagnostics();
        let (response, diagnostic) = enabled
            .evaluate_with_diagnostics("offline fixture")
            .await
            .unwrap();
        assert_eq!(response.verdict, "fail");
        assert_eq!(
            diagnostic.as_deref(),
            Some("Brouillon : {\"verdict\":\"pass\",\"confidence\":0.2,\"justification\":\"diagnostic seulement\"}")
        );
    }

    /// The body of the recorded request, as JSON.
    fn body_of(raw: &str) -> serde_json::Value {
        let body = raw
            .split_once("\r\n\r\n")
            .map(|(_, b)| b)
            .unwrap_or_default();
        serde_json::from_str(body).unwrap_or_else(|e| panic!("body not JSON ({e}): {body}"))
    }

    const OK_BODY: &str = r#"{"verdict":"pass","confidence":1.0,"justification":"ok"}"#;

    #[tokio::test]
    async fn a_hosted_route_sends_only_the_four_classic_keys() {
        // A hosted API rejects body keys it does not know, so nothing beyond
        // the defaults may appear unless it was configured.
        let server = spawn_mock_server(OK_BODY);
        let backend = ChatBackend::new(&settings(&[
            ("RGAA_LLM_PROVIDER", "openai"),
            ("RGAA_LLM_MODE", "managed"),
            ("RGAA_LLM_BASE_URL", "https://api.openai.com/v1"),
            ("RGAA_LLM_API_KEY", "k"),
            ("RGAA_LLM_MODEL", "gpt-4o-mini"),
        ]))
        .unwrap()
        .with_endpoint(server.url());
        backend.evaluate("p").await.unwrap();

        let body = body_of(&server.last_request());
        let mut keys: Vec<&str> = body
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["max_tokens", "messages", "model", "temperature"]);
        assert_eq!(body["temperature"], rgaa_core::DEFAULT_TEMPERATURE);
        assert_eq!(body["max_tokens"], rgaa_core::DEFAULT_MAX_TOKENS);
    }

    #[tokio::test]
    async fn a_self_hosted_route_switches_thinking_off() {
        // The bug this fixes: thinking tokens are billed against max_tokens,
        // so the verdict JSON was truncated and every call failed to parse.
        let server = spawn_mock_server(OK_BODY);
        let backend = ChatBackend::new(&settings(&[
            ("RGAA_LLM_PROVIDER", "vllm"),
            ("RGAA_LLM_BASE_URL", "http://gpu-box:8000/v1"),
            ("RGAA_LLM_MODEL", "qwen3-8b"),
        ]))
        .unwrap()
        .with_endpoint(server.url());
        backend.evaluate("p").await.unwrap();

        let body = body_of(&server.last_request());
        assert_eq!(body["chat_template_kwargs"]["enable_thinking"], false);
        assert_eq!(body["think"], false);
        assert_eq!(body["enable_thinking"], false);
        assert!(body.get("response_format").is_none());
    }

    #[tokio::test]
    async fn response_format_is_sent_when_a_schema_is_asked_for() {
        let server = spawn_mock_server(OK_BODY);
        let backend = ChatBackend::new(&settings(&[
            ("RGAA_LLM_PROVIDER", "vllm"),
            ("RGAA_LLM_MODEL", "qwen3-8b"),
            ("RGAA_LLM_RESPONSE_FORMAT", "json_schema"),
        ]))
        .unwrap()
        .with_endpoint(server.url());
        backend.evaluate("p").await.unwrap();

        let rf = &body_of(&server.last_request())["response_format"];
        assert_eq!(rf["type"], "json_schema");
        assert_eq!(rf["json_schema"]["name"], "rgaa_verdict");
        assert_eq!(
            rf["json_schema"]["schema"]["required"],
            serde_json::json!(["verdict", "confidence", "justification"])
        );
    }

    #[tokio::test]
    async fn json_object_mode_is_sent_verbatim() {
        let server = spawn_mock_server(OK_BODY);
        let backend = ChatBackend::new(&settings(&[
            ("RGAA_LLM_PROVIDER", "ollama"),
            ("RGAA_LLM_MODEL", "qwen3:8b"),
            ("RGAA_LLM_RESPONSE_FORMAT", "json_object"),
        ]))
        .unwrap()
        .with_endpoint(server.url());
        backend.evaluate("p").await.unwrap();
        assert_eq!(
            body_of(&server.last_request())["response_format"],
            serde_json::json!({"type": "json_object"})
        );
    }

    #[tokio::test]
    async fn configured_sampling_parameters_reach_the_wire() {
        let server = spawn_mock_server(OK_BODY);
        let backend = ChatBackend::new(&settings(&[
            ("RGAA_LLM_PROVIDER", "vllm"),
            ("RGAA_LLM_MODEL", "m"),
            ("RGAA_LLM_TEMPERATURE", "0.0"),
            ("RGAA_LLM_MAX_TOKENS", "777"),
        ]))
        .unwrap()
        .with_endpoint(server.url());
        backend.evaluate("p").await.unwrap();

        let body = body_of(&server.last_request());
        assert_eq!(body["temperature"], 0.0);
        assert_eq!(body["max_tokens"], 777);

        // …and the same values are what provenance reports.
        let p = backend.provenance();
        assert_eq!(p.temperature, Some(0.0));
        assert_eq!(p.max_tokens, 777);
        assert_eq!(p.provider, "vllm");
        assert_eq!(p.model, "m");
        assert_eq!(p.enable_thinking, Some(false));
    }

    #[tokio::test]
    async fn a_keyless_provider_sends_no_authorization_header() {
        let server =
            spawn_mock_server(r#"{"verdict":"pass","confidence":1.0,"justification":"ok"}"#);
        let backend = ChatBackend::new(&settings(&[
            ("RGAA_LLM_PROVIDER", "ollama"),
            ("RGAA_LLM_MODEL", "qwen2.5:7b-instruct"),
        ]))
        .unwrap()
        .with_endpoint(server.url());

        assert_eq!(backend.evaluate("p").await.unwrap().verdict, "pass");
        assert!(
            !server
                .last_request()
                .to_ascii_lowercase()
                .contains("authorization:"),
            "{}",
            server.last_request()
        );
    }

    /// Ticket #440: in mode `off` (Souverain) no request may leave the box,
    /// not even towards a local mock server standing in for a model API.
    #[tokio::test]
    async fn off_mode_never_sends_a_request() {
        let server = spawn_mock_server(OK_BODY);
        let url = server.url();
        let backend = ChatBackend::new(&settings(&[
            ("RGAA_LLM_MODE", "off"),
            ("RGAA_LLM_PROVIDER", "custom"),
            ("RGAA_LLM_BASE_URL", url.as_str()),
            ("RGAA_LLM_MODEL", "m"),
        ]))
        .unwrap()
        .with_endpoint(server.url());

        let err = backend.evaluate("prompt").await.unwrap_err();
        assert!(format!("{err:?}").contains("LLM_MODE_OFF"), "{err:?}");
        assert!(
            server.last_request().is_empty(),
            "off mode sent a request: {}",
            server.last_request()
        );
    }
}
