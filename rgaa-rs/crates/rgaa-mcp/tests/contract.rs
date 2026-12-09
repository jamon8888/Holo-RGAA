use rgaa_mcp::server::{
    AnalyzeService, GuidedService, NoOpStorageService, OrchestrationService, RemediationService,
    RemediationServiceImpl,
};
use rgaa_mcp::{
    AnalyzeConfigInput, AnalyzeRequest, ApprovalStateDto, CookieInput, GuidedTestRequest,
    LazyObscuraBridge, McpFailure, ObscuraAnalyzeService, RemediationRequest, RemediationResponse,
    ToolServer,
};
use rgaa_remediation::{RemediationIssue, RemediationOutcome, SourceLocation};
use rmcp::handler::server::wrapper::Parameters;
use schemars::schema_for;
use std::sync::Arc;

struct OnlyA11y;
impl rgaa_mcp::groups::GroupGate for OnlyA11y {
    fn enabled(&self, group: &str) -> bool {
        group == "a11y"
    }
}

#[test]
fn unlicensed_group_is_absent_from_discovery() {
    let server = ToolServer::new(
        Arc::new(PanickingAnalyze),
        Arc::new(RemediationServiceImpl::default()),
        Arc::new(PanickingGuided),
        Arc::new(OrchestrationService::new()),
        Arc::new(NoOpStorageService),
    )
    .with_group_gate(Arc::new(OnlyA11y));
    let names = server.available_tool_names();
    assert!(names.contains(&"a11y.analyze"));
    assert!(!names.contains(&"depot.source_map"));
    assert!(!names.contains(&"source_map"));
    assert!(!names.contains(&"compte_proposer_recherche"));
    assert!(!names.contains(&"compte_demander_validation"));
    // `tools/list` over HTTP and stdio shares this filter.
    let tools = server.available_tools();
    assert!(tools.iter().any(|t| t.name == "a11y.analyze"));
    assert!(!tools.iter().any(|t| t.name == "depot.source_map"));
    assert!(!tools.iter().any(|t| t.name == "source_map"));
}

/// The tool surface is a contract with every agent already wired to this
/// server, so growing it is a deliberate act.
#[test]
fn exposes_every_registered_agent_tool() {
    let names = ToolServer::tool_names();
    #[cfg_attr(not(feature = "dev-explore"), allow(unused_mut))]
    let mut expected: Vec<&str> = vec![
        "a11y.analyze",
        "a11y.remediate",
        "a11y.igt",
        "a11y.audit_url",
        "a11y.get_audit_result",
        "a11y.list_audits",
        "a11y.list_criteria",
        "a11y.lint_static",
        "depot.source_map",
        "a11y.verify_fix",
        "a11y.get_test_methodology",
        "a11y.list_analysis_plugins",
        "a11y.run_analysis_plugin",
        "compte.list_comptes_clients",
        "compte.get_compte_client",
        "compte.creer_compte_client",
        "compte.ajouter_actif",
        "compte.importer_comptes_clients",
        "compte.brief_de_compte",
        "compte.proposer_levier",
        "compte.cartographier_compte_client",
        "compte.auditer_compte_client",
        "compte.opportunites_compte_client",
        "compte.veille_ecarts",
        "analyze",
        "remediate",
        "igt",
        "audit_url",
        "get_audit_result",
        "list_audits",
        "list_criteria",
        "lint_static",
        "source_map",
        "verify_fix",
        "get_test_methodology",
        "list_analysis_plugins",
        "run_analysis_plugin",
        "compte_list",
        "compte_get",
        "compte_create",
        "compte_add_asset",
        "compte_import",
        "compte_brief",
        "compte_proposer_levier",
        "compte_proposer_recherche",
        "compte_demander_validation",
        "compte_proposer_recherche",
    ];
    #[cfg(feature = "dev-explore")]
    expected.insert(0, "explore");
    assert_eq!(names.to_vec(), expected);
}

#[test]
fn tools_list_exposes_no_review_decision_writer() {
    let tools = ToolServer::tool_router().list_all();
    let tools = serde_json::to_value(tools).expect("serialize tools/list");
    let wire = tools.to_string().to_lowercase();

    for tool in tools.as_array().expect("tools/list array") {
        let name = tool
            .get("name")
            .and_then(serde_json::Value::as_str)
            .expect("tool name");
        assert!(
            !name.to_lowercase().contains("review") && !name.to_lowercase().contains("decision"),
            "tools/list must not expose a review-decision writer: {name}"
        );
    }

    for forbidden in [
        "review decision",
        "review event",
        "review_decision",
        "review_event",
        "reviewdecision",
        "reviewevent",
        "reviewed_at",
        "review_target",
        "evidence_digest",
        "control_version",
        "carried_from",
        "decision de revue",
        "décision de revue",
    ] {
        assert!(
            !wire.contains(forbidden),
            "tools/list must not expose a review-decision writer ({forbidden}): {wire}"
        );
    }
}

/// The dev exploration tool must be registered only when compiled in.
#[test]
fn explore_is_advertised_only_with_the_dev_feature() {
    let names: Vec<String> = ToolServer::tool_router()
        .list_all()
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    #[cfg(feature = "dev-explore")]
    assert!(names.iter().any(|name| name == "explore"));
    #[cfg(not(feature = "dev-explore"))]
    assert!(!names.iter().any(|name| name == "explore"));
}

/// P-00 acceptance criterion 4: the DTO and the registered tool schema must
/// not offer `status` or `verdict` to a caller.
#[test]
fn run_analysis_plugin_schema_has_no_status_or_verdict() {
    for schema in [
        serde_json::to_value(schemars::schema_for!(rgaa_mcp::RunAnalysisPluginInput))
            .expect("input schema"),
        serde_json::to_value(schemars::schema_for!(rgaa_mcp::RunAnalysisPluginResponse))
            .expect("output schema"),
    ] {
        let text = schema.to_string();
        assert!(!text.contains("\"status\""), "{text}");
        assert!(!text.contains("\"verdict\""), "{text}");
    }
    let tool = ToolServer::tool_router()
        .list_all()
        .into_iter()
        .find(|tool| tool.name == "run_analysis_plugin")
        .expect("registered tool");
    let text = serde_json::Value::Object((*tool.input_schema).clone()).to_string();
    assert!(!text.contains("\"status\""), "{text}");
    assert!(!text.contains("\"verdict\""), "{text}");
}

/// The skills call `run_analysis_plugin` without `options`. `serde_json::Value`'s
/// default is `null`, which `PluginOptions` rejects: omitted (and explicit null)
/// options must arrive at the runner as `{}` instead.
#[test]
fn run_analysis_plugin_defaults_omitted_options_to_an_empty_object() {
    let input: rgaa_mcp::RunAnalysisPluginInput = serde_json::from_value(serde_json::json!({
        "url": "https://example.test",
        "plugin": "echo"
    }))
    .expect("omitted options are valid");
    assert_eq!(input.options, serde_json::json!({}));

    let input: rgaa_mcp::RunAnalysisPluginInput = serde_json::from_value(serde_json::json!({
        "url": "https://example.test",
        "plugin": "echo",
        "options": null
    }))
    .expect("explicit null options are valid");
    assert_eq!(input.options, serde_json::json!({}));

    serde_json::from_value::<rgaa_analysis::PluginOptions>(input.options)
        .expect("{} is a valid PluginOptions for the runner");
}

#[tokio::test]
async fn run_analysis_plugin_returns_only_proofs() {
    struct EchoAnalysis(rgaa_analysis::Registry);
    impl rgaa_mcp::AnalysisService for EchoAnalysis {
        fn list(&self) -> Vec<rgaa_analysis::PluginInfo> {
            self.0.list()
        }
        fn run(
            &self,
            url: &str,
            plugin: &str,
            options: &serde_json::Value,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<Output = Result<Vec<rgaa_analysis::Preuve>, McpFailure>>
                    + Send
                    + '_,
            >,
        > {
            let url = url.to_owned();
            let plugin_id = plugin.to_owned();
            let options = options.clone();
            Box::pin(async move {
                let plugin = self
                    .0
                    .get(&plugin_id)
                    .ok_or_else(|| McpFailure::invalid("plugin inconnu"))?;
                rgaa_analysis::run_plugin(plugin, &url, &options)
                    .await
                    .map_err(|error| McpFailure::execution(error.to_string()))
            })
        }
    }

    let server = ToolServer::new_with_analysis(
        Arc::new(PanickingAnalyze),
        Arc::new(RemediationServiceImpl::default()),
        Arc::new(PanickingGuided),
        Arc::new(OrchestrationService::new()),
        Arc::new(NoOpStorageService),
        Arc::new(EchoAnalysis(
            rgaa_analysis::Registry::builder()
                .with(rgaa_analysis::echo_plugin())
                .build()
                .expect("registry"),
        )),
    );
    let response = server
        .run_analysis_plugin(Parameters(rgaa_mcp::RunAnalysisPluginInput {
            url: "https://example.test".into(),
            plugin: "echo".into(),
            options: serde_json::json!({}),
        }))
        .await
        .expect("echo proof");
    let json = serde_json::to_value(response.0).expect("serialize");
    let text = json.to_string();
    assert_eq!(json["preuves"].as_array().map(Vec::len), Some(1));
    assert!(!text.contains("\"status\""), "{text}");
    assert!(!text.contains("\"verdict\""), "{text}");
}

#[test]
fn schemas_are_objects_with_required_fields() {
    let analyze = serde_json::to_value(schema_for!(AnalyzeRequest)).expect("schema");
    let remediate = serde_json::to_value(schema_for!(RemediationRequest)).expect("schema");
    let igt = serde_json::to_value(schema_for!(GuidedTestRequest)).expect("schema");
    assert_eq!(analyze["type"], "object");
    assert!(analyze["required"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "url"));
    assert!(remediate["required"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "issues"));
    assert!(igt["required"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "test"));
}

#[test]
fn output_schemas_are_typed_not_unconstrained_json() {
    let analyze = serde_json::to_value(schema_for!(rgaa_mcp::AnalyzeResponse)).unwrap();
    let remediate = serde_json::to_value(schema_for!(RemediationResponse)).unwrap();
    let igt = serde_json::to_value(schema_for!(rgaa_mcp::GuidedTestResponse)).unwrap();

    let findings = &analyze["properties"]["findings"]["items"];
    let outcomes = &remediate["properties"]["outcomes"]["items"];
    let evidence = &igt["properties"]["evidence"]["items"];

    for items in [findings, outcomes, evidence] {
        assert_ne!(
            *items,
            serde_json::json!({}),
            "output item schema must not be an unconstrained serde_json::Value"
        );
    }
}

#[test]
fn remediation_batch_bounds_are_enforced() {
    assert!(RemediationRequest::validate_issue_count(0).is_err());
    assert!(RemediationRequest::validate_issue_count(26).is_err());
    assert!(RemediationRequest::validate_issue_count(1).is_ok());
    assert!(RemediationRequest::validate_issue_count(25).is_ok());
}

#[test]
fn malformed_inputs_have_stable_codes() {
    let error = AnalyzeRequest::malformed("file:///etc/passwd").expect_err("must reject");
    assert_eq!(error.code(), "INVALID_INPUT");
}

#[test]
fn serialized_inputs_never_contain_cookie_values() {
    let request = AnalyzeRequest {
        url: "https://example.test".into(),
        config: AnalyzeConfigInput {
            cookies: vec![CookieInput {
                name: "session".into(),
                value: "super-secret-value".into(),
                domain: "example.test".into(),
                path: None,
                same_site: None,
                r#secure: None,
                http_only: None,
                expires: None,
            }],
            ..Default::default()
        },
        viewport_width: None,
        viewport_height: None,
    };
    let json = serde_json::to_string(&request).expect("serialize");
    assert!(!json.contains("super-secret"));
    assert!(!json.contains("secret-value"));
}

#[test]
fn remediation_keeps_one_outcome_per_issue() {
    let service = RemediationServiceImpl::default();
    let valid = valid_issue("valid", "image-alt");
    let invalid = RemediationIssue {
        id: "invalid".into(),
        rule: String::new(),
        ..valid.clone()
    };
    let outcomes = service.remediate(vec![valid, invalid]).expect("batch");
    assert_eq!(outcomes.len(), 2);
    assert!(
        matches!(&outcomes[0], RemediationOutcome::Ok(guidance) if guidance.issue_id == "valid")
    );
    assert!(
        matches!(&outcomes[1], RemediationOutcome::Error(error) if error.issue_id == "invalid")
    );
}

#[test]
fn approval_state_and_token_are_surfaced_in_response_dto() {
    let service = RemediationServiceImpl::default();
    let outcomes = service
        .remediate(vec![valid_issue("approval", "image-alt")])
        .expect("batch");
    let dto: rgaa_mcp::RemediationOutcomeDto =
        rgaa_mcp::RemediationOutcomeDto::from(outcomes.into_iter().next().unwrap());
    match dto {
        rgaa_mcp::RemediationOutcomeDto::Ok {
            proposal, issue_id, ..
        } => {
            assert_eq!(issue_id, "approval");
            assert_eq!(proposal.approval_state, ApprovalStateDto::Required);
            // An agent must not be handed what it would need to approve its own patch.
            let wire = serde_json::to_string(&proposal).expect("serialize proposal");
            assert!(
                !wire.contains("token"),
                "no approval token on the wire: {wire}"
            );
            assert!(!wire.contains("rgaa-approval-"));
        }
        rgaa_mcp::RemediationOutcomeDto::Error { .. } => panic!("expected an ok proposal"),
    }
}

#[tokio::test]
async fn analyze_handler_preserves_invalid_input_code() {
    let server = test_server();
    let result = server
        .analyze(Parameters(AnalyzeRequest {
            url: "file:///etc/passwd".into(),
            config: Default::default(),
            viewport_width: None,
            viewport_height: None,
        }))
        .await;
    let err = unwrap_err(result, "must reject non-http URL");
    assert_eq!(err.data.as_ref().unwrap()["code"], "INVALID_INPUT");
    assert!(err.message.contains("INVALID_INPUT"));
}

#[tokio::test]
async fn analyze_handler_rejects_loopback_before_calling_the_service() {
    let result = test_server()
        .analyze(Parameters(AnalyzeRequest {
            url: "http://127.0.0.1:8080/".into(),
            config: Default::default(),
            viewport_width: None,
            viewport_height: None,
        }))
        .await;
    let err = unwrap_err(result, "loopback must be refused");
    assert_eq!(err.data.as_ref().unwrap()["code"], "POLICY_DENIED");
}

#[tokio::test]
async fn analyze_handler_discards_results_from_a_private_final_url() {
    struct Redirected;
    impl AnalyzeService for Redirected {
        fn analyze(
            &self,
            request: rgaa_obscura::AnalyzeRequest,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<
                        Output = Result<rgaa_obscura::AnalyzePageResult, McpFailure>,
                    > + Send
                    + '_,
            >,
        > {
            Box::pin(async move {
                Ok(rgaa_obscura::AnalyzePageResult {
                    url: request.url,
                    final_url: Some("http://169.254.169.254/latest/meta-data/".into()),
                    findings: vec![rgaa_core::Finding::new("private-page")],
                    evidence: Vec::new(),
                    errors: Vec::new(),
                    completed: true,
                    duration_ms: 1,
                    igt: None,
                    obscura_version: None,
                    network: None,
                })
            })
        }
    }

    let server = ToolServer::new(
        Arc::new(Redirected),
        Arc::new(RemediationServiceImpl::default()),
        Arc::new(PanickingGuided),
        Arc::new(OrchestrationService::new()),
        Arc::new(NoOpStorageService),
    )
    .with_license(Arc::new(rgaa_license::LicenseGate::unrestricted()));
    let result = server
        .analyze(Parameters(AnalyzeRequest {
            url: "https://93.184.216.34/".into(),
            config: Default::default(),
            viewport_width: None,
            viewport_height: None,
        }))
        .await;

    let err = unwrap_err(result, "private final URL must be denied");
    assert_eq!(err.data.as_ref().unwrap()["code"], "POLICY_DENIED");
}

#[tokio::test]
async fn analyze_handler_distinguishes_execution_failure_and_redacts_secrets() {
    struct Failing;
    impl AnalyzeService for Failing {
        fn analyze(
            &self,
            _request: rgaa_obscura::AnalyzeRequest,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<
                        Output = Result<rgaa_obscura::AnalyzePageResult, McpFailure>,
                    > + Send
                    + '_,
            >,
        > {
            Box::pin(async { Err(McpFailure::execution("cookie=secret123")) })
        }
    }
    let server = ToolServer::new(
        Arc::new(Failing),
        Arc::new(RemediationServiceImpl::default()),
        Arc::new(PanickingGuided),
        Arc::new(OrchestrationService::new()),
        Arc::new(NoOpStorageService),
    )
    .with_license(Arc::new(rgaa_license::LicenseGate::unrestricted()));
    let result = server
        .analyze(Parameters(AnalyzeRequest {
            url: "https://93.184.216.34/".into(),
            config: Default::default(),
            viewport_width: None,
            viewport_height: None,
        }))
        .await;
    let err = unwrap_err(result, "service failed");
    assert_eq!(err.data.as_ref().unwrap()["code"], "EXECUTION_FAILED");
    assert!(!err.message.contains("secret123"));
    assert!(err.message.contains("[REDACTED]"));
}

#[test]
fn remediate_handler_rejects_mismatched_outcomes() {
    struct Mismatched;
    impl RemediationService for Mismatched {
        fn remediate(
            &self,
            _issues: Vec<RemediationIssue>,
        ) -> Result<Vec<RemediationOutcome>, McpFailure> {
            Ok(vec![])
        }
    }
    let server = ToolServer::new(
        Arc::new(PanickingAnalyze),
        Arc::new(Mismatched),
        Arc::new(PanickingGuided),
        Arc::new(OrchestrationService::new()),
        Arc::new(NoOpStorageService),
    )
    .with_license(Arc::new(rgaa_license::LicenseGate::unrestricted()));
    let result = server.remediate(Parameters(RemediationRequest {
        issues: vec![valid_issue_input("one")],
    }));
    let err = unwrap_err(result, "mismatched outcomes must be rejected");
    assert_eq!(err.data.as_ref().unwrap()["code"], "INCOMPLETE_RESULT");
}

#[test]
fn remediate_handler_rejects_empty_batch_with_invalid_input() {
    let server = test_server();
    let result = server.remediate(Parameters(RemediationRequest { issues: vec![] }));
    let err = unwrap_err(result, "empty batch must be rejected");
    assert_eq!(err.data.as_ref().unwrap()["code"], "INVALID_INPUT");
}

#[tokio::test]
async fn analyze_service_returns_typed_unavailable_error_without_browser() {
    let bridge = Arc::new(LazyObscuraBridge::new(
        rgaa_obscura::ObscuraBridge::with_binary_path("/nonexistent/obscura-binary".into()),
    ));
    let service = ObscuraAnalyzeService::new(bridge);
    let request = rgaa_obscura::AnalyzeRequest {
        url: "https://example.test".into(),
        config: rgaa_obscura::AnalyzeConfig::default(),
    };
    let error = service
        .analyze(request)
        .await
        .expect_err("no browser available");
    assert_eq!(error.code(), "UNSUPPORTED_CONFIGURATION");
}

/// The production wiring (`rgaa-mcp`, `rgaa-mcp-http`): a deferred ephemeral
/// port. Building the service allocates nothing, so it cannot fail at startup;
/// a browser tool that cannot start its server gets a typed error, not a panic.
#[tokio::test]
async fn analyze_service_on_deferred_ephemeral_port_fails_typed_not_at_startup() {
    let bridge = Arc::new(LazyObscuraBridge::new(
        rgaa_obscura::ObscuraBridge::with_binary_path("/nonexistent/obscura-binary".into())
            .with_deferred_ephemeral_port(),
    ));
    let service = ObscuraAnalyzeService::new(bridge);
    let request = rgaa_obscura::AnalyzeRequest {
        url: "https://example.test".into(),
        config: rgaa_obscura::AnalyzeConfig::default(),
    };
    let error = service
        .analyze(request)
        .await
        .expect_err("no browser available");
    assert_eq!(error.code(), "UNSUPPORTED_CONFIGURATION");
}

fn unwrap_err<T>(result: Result<T, rmcp::ErrorData>, message: &str) -> rmcp::ErrorData {
    match result {
        Err(err) => err,
        Ok(_) => panic!("{message}"),
    }
}

fn valid_issue(id: &str, rule: &str) -> RemediationIssue {
    RemediationIssue {
        id: id.into(),
        rule: rule.into(),
        element_html: "import React from \"react\"; <img src=\"hero.png\">".into(),
        page_url: "https://example.test".into(),
        source_locations: vec![SourceLocation {
            file: "src/App.tsx".into(),
            line: 1,
            column: None,
        }],
        summary: "missing alternative text".into(),
        remediation: "add alt".into(),
        criteria: vec!["RGAA-1.1".into()],
        framework: Some(rgaa_remediation::Framework::React),
    }
}

fn valid_issue_input(id: &str) -> rgaa_mcp::RemediationIssueInput {
    rgaa_mcp::RemediationIssueInput {
        id: id.into(),
        rule: "image-alt".into(),
        element_html: "import React from \"react\"; <img src=\"hero.png\">".into(),
        page_url: "https://example.test".into(),
        source_locations: vec![rgaa_mcp::SourceLocationInput {
            file: "src/App.tsx".into(),
            line: 1,
            column: None,
        }],
        summary: "missing alternative text".into(),
        remediation: "add alt".into(),
        criteria: vec!["RGAA-1.1".into()],
        framework: Some(rgaa_mcp::FrameworkInput::React),
    }
}

fn test_server() -> ToolServer {
    ToolServer::new(
        Arc::new(PanickingAnalyze),
        Arc::new(RemediationServiceImpl::default()),
        Arc::new(PanickingGuided),
        Arc::new(OrchestrationService::new()),
        Arc::new(NoOpStorageService),
    )
    .with_license(Arc::new(rgaa_license::LicenseGate::unrestricted()))
}

struct PanickingAnalyze;
impl AnalyzeService for PanickingAnalyze {
    fn analyze(
        &self,
        _request: rgaa_obscura::AnalyzeRequest,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<rgaa_obscura::AnalyzePageResult, McpFailure>>
                + Send
                + '_,
        >,
    > {
        Box::pin(async { Err(McpFailure::execution("unexpected analyze call")) })
    }
}

struct PanickingGuided;
impl GuidedService for PanickingGuided {
    fn run(
        &self,
        _test: rgaa_obscura::GuidedTest,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<rgaa_obscura::GuidedRunResult, McpFailure>>
                + Send
                + '_,
        >,
    > {
        Box::pin(async { Err(McpFailure::execution("unexpected guided call")) })
    }
}

/// Issue #32: the substrate version is recorded on `AnalyzePageResult` but
/// used to stop at the MCP boundary, so a client could not tell which
/// Obscura produced a finding. These tests pin that it now crosses, and that
/// it crosses *additively*.
mod substrate_version {
    use rgaa_mcp::AnalyzeResponse;
    use rgaa_obscura::{AnalyzePageResult, IgtResult, IgtResults};

    /// A bridge result with or without a substrate version, and with or
    /// without IGT data — the latter is what selects the nested response
    /// shape over the flat one.
    fn result(version: Option<&str>, igt: bool) -> AnalyzePageResult {
        AnalyzePageResult {
            url: "https://example.test".into(),
            final_url: None,
            findings: Vec::new(),
            evidence: Vec::new(),
            errors: Vec::new(),
            completed: true,
            duration_ms: 7,
            igt: igt.then(|| IgtResults {
                keyboard: IgtResult {
                    status: "complete".into(),
                    issues: Vec::new(),
                    igt_elements: Vec::new(),
                    terminated_reason: None,
                },
            }),
            obscura_version: version.map(ToOwned::to_owned),
            network: None,
        }
    }

    /// The serialized analyze response for that result, which is what a
    /// client actually receives and therefore what these tests assert on.
    fn json(version: Option<&str>, igt: bool) -> serde_json::Value {
        serde_json::to_value(AnalyzeResponse::from_result(result(version, igt))).expect("serialize")
    }

    #[test]
    fn legacy_conversion_remains_infallible_while_transport_conversion_is_strict() {
        assert!(AnalyzeResponse::try_from_result(result(None, true)).is_ok());

        let mut unknown = result(None, true);
        unknown.igt.as_mut().unwrap().keyboard.status = "future_status".into();
        let legacy = AnalyzeResponse::from_result(unknown.clone());
        assert_eq!(
            serde_json::to_value(legacy).expect("legacy response serializes")["data"]["igt"]
                ["keyboard"]["status"],
            "incomplete"
        );
        assert!(matches!(
            AnalyzeResponse::try_from_result(unknown),
            Err(rgaa_core::RgaaError::InvalidStatus(message))
                if message == "unknown IGT status: future_status"
        ));
    }

    #[test]
    fn the_flat_shape_carries_the_version_the_bridge_reported() {
        assert_eq!(
            json(Some("obscura 0.2.4"), false)["obscura_version"],
            "obscura 0.2.4"
        );
    }

    /// The nested shape is a different struct, so it needs its own proof —
    /// this is exactly the pair that drifted apart in the first place.
    #[test]
    fn the_nested_shape_carries_it_too() {
        let payload = json(Some("obscura 0.2.4"), true);
        assert!(payload.get("data").is_some(), "expected the nested shape");
        assert_eq!(payload["obscura_version"], "obscura 0.2.4");
    }

    /// Backward compatibility, and the reason the field is skipped rather
    /// than serialized as `null`: a bridge that reports no version must
    /// produce the payload clients already parse, key for key.
    #[test]
    fn an_absent_version_leaves_the_old_payload_untouched() {
        for igt in [false, true] {
            let payload = json(None, igt);
            assert!(
                payload.get("obscura_version").is_none(),
                "an absent version must not appear as a key (igt: {igt})"
            );
        }
    }

    /// The schema is what an MCP client generates its types from, so the
    /// field has to be registered there as well as serialized.
    #[test]
    fn the_output_schema_registers_the_field_as_optional() {
        let schema = serde_json::to_value(schemars::schema_for!(AnalyzeResponse)).expect("schema");
        let text = schema.to_string();
        assert!(
            text.contains("obscura_version"),
            "the analyze output schema must declare obscura_version: {text}"
        );
        // Optional: it must never be listed as required, or a client's
        // generated type turns an old payload into a parse error.
        assert!(
            !schema
                .pointer("/required")
                .and_then(|r| r.as_array())
                .is_some_and(|r| r.iter().any(|v| v == "obscura_version")),
            "obscura_version must stay optional"
        );
    }
}
