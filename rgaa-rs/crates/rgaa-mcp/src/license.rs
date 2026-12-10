//! Per-tool licence check (#87).
//!
//! Every tool method of [`crate::ToolServer`] starts with the same check, so
//! one decision covers both transports: stdio (the `#[tool_router]` dispatch
//! calls the methods) and HTTP (`rgaa-mcp-http` calls the same methods from
//! its hand-written dispatch). A refusal becomes a JSON-RPC error carrying
//! [`Denial::jsonrpc_error`]'s code and data, never a generic execution error.
//!
//! The HTTP transport also needs the refusal's status and headers, which a
//! JSON-RPC error cannot carry. Instead of checking a second time (and
//! metering twice), it wraps the call in [`capture_license_outcome`] and reads
//! back what the tool's own check decided.

use std::cell::RefCell;
use std::future::Future;

use rgaa_license::{Admission, Denial, Feature};
use rmcp::model::ErrorCode;
use rmcp::ErrorData;

/// Upgrade link put in tier refusals (`upgrade_url` in the error data).
pub const UPGRADE_URL_ENV: &str = "RGAA_UPGRADE_URL";

/// `RGAA_UPGRADE_URL`, ignored when blank.
pub fn upgrade_url_from_env() -> Option<String> {
    std::env::var(UPGRADE_URL_ENV)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// What a tool costs under the licence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolLicense {
    /// No check at all (catalogue reads).
    Exempt,
    /// The feature must be in the tier; nothing is metered.
    Access(Feature),
    /// The feature must be in the tier, and `units` are consumed.
    Metered(Feature, u32),
}

/// The licence class of each tool `ToolServer` registers. `None` for a name
/// it does not know: the caller refuses rather than guessing.
pub fn tool_license(tool: &str) -> Option<ToolLicense> {
    use ToolLicense::*;
    Some(match tool {
        // Dev-only exploration is unlicensed by design: it produces no verdict
        // or evidence and is compiled out of the default build.
        #[cfg(feature = "dev-explore")]
        "explore" => Exempt,
        "a11y.lint_static" | "lint_static" => Metered(Feature::StaticLint, 1),
        "a11y.analyze" | "a11y.audit_url" | "analyze" | "audit_url" => Metered(Feature::FullAudit, 1),
        "a11y.igt" | "igt" => Metered(Feature::Igt, 1),
        "a11y.remediate" | "a11y.verify_fix" | "remediate" | "verify_fix" => Metered(Feature::Remediation, 1),
        "depot.source_map" | "source_map" => Metered(Feature::Remediation, 1),
        "a11y.get_audit_result" | "a11y.list_audits" | "get_audit_result" | "list_audits" => Access(Feature::FullAudit),
        // Auto Research (D16) : the only Compte tool with a dedicated Feature.
        "compte_proposer_recherche" => Metered(Feature::Research, 1),
        // MCP protocol discovery is always available. These names are not
        // ToolServer methods, but keeping them classified documents the
        // transport policy and prevents future dispatch code from metering
        // the handshake or tool catalogue.
        "a11y.list_criteria"
        | "a11y.get_test_methodology"
        | "a11y.list_analysis_plugins"
        | "a11y.run_analysis_plugin"
        | "list_criteria"
        | "get_test_methodology"
        | "list_analysis_plugins"
        // shortcut: Compte has no licence Feature yet; add it when F-DIST-4 lands.
        | "compte.list_comptes_clients"
        | "compte.get_compte_client"
        | "compte.creer_compte_client"
        | "compte.ajouter_actif"
        | "compte.importer_comptes_clients"
        | "compte.brief_de_compte"
        | "compte.proposer_levier"
        | "compte_list"
        | "compte_get"
        | "compte_create"
        | "compte_add_asset"
        | "compte_import"
        | "compte_brief"
        | "compte_proposer_levier"
        | "compte.cartographier_compte_client"
        | "compte.auditer_compte_client"
        | "compte.opportunites_compte_client"
        | "compte.veille_ecarts"
        | "compte_demander_validation"
        | "initialize"
        | "tools/list" => Exempt,
        // shortcut: unmetered today (its handler never calls `admit`); decide whether it
        // should be Metered(FullAudit) before analysis plugins ship as a paid feature.
        "run_analysis_plugin" => Exempt,
        _ => return None,
    })
}

/// What the licence check decided for one tool call.
#[derive(Debug, Clone)]
pub enum LicenseOutcome {
    Exempt,
    Admitted(Admission),
    Denied(Box<Denial>),
}

/// The JSON-RPC error for a refusal: the same `code`, `message` and `data`
/// as [`Denial::jsonrpc_error`].
pub fn denial_error_data(denial: &Denial) -> ErrorData {
    ErrorData::new(
        ErrorCode(denial.jsonrpc_code()),
        denial.error.to_string(),
        Some(denial.body()),
    )
}

/// A refusal error that identifies the MCP tool that was denied.
pub fn denial_error_data_for_tool(tool: &str, denial: &Denial) -> ErrorData {
    ErrorData::new(
        ErrorCode(denial.jsonrpc_code()),
        format!("tool `{tool}`: {}", denial.error),
        Some(denial.body()),
    )
}

tokio::task_local! {
    static OUTCOME: RefCell<Option<LicenseOutcome>>;
}

/// Runs `fut` and returns, with its output, the licence decision taken by the
/// tool call inside it (`None` when no tool check ran, e.g. the arguments
/// failed to parse first).
pub async fn capture_license_outcome<F: Future>(fut: F) -> (F::Output, Option<LicenseOutcome>) {
    OUTCOME
        .scope(RefCell::new(None), async move {
            let output = fut.await;
            let outcome = OUTCOME
                .try_with(|cell| cell.borrow_mut().take())
                .ok()
                .flatten();
            (output, outcome)
        })
        .await
}

/// Records `outcome` for an enclosing [`capture_license_outcome`]; a no-op
/// outside one (stdio).
pub(crate) fn record(outcome: LicenseOutcome) {
    let _ = OUTCOME.try_with(|cell| *cell.borrow_mut() = Some(outcome));
}
