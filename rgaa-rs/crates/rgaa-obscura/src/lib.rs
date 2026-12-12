use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::time::{timeout, Instant};
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};
use tracing::{info, warn};

pub type ScreenshotWriter = dyn Fn(&str, &[u8]) -> Result<(), String> + Send + Sync;

pub mod cdp_pool;
pub mod config;
mod contrast;
pub mod evidence;
pub mod flash_probe;
pub mod guided;
pub mod listener_probe;
pub mod motion_probe;
pub mod orientation_probe;
pub mod popup_probe;
pub mod redirect_probe;
pub mod results;

use crate::cdp_pool::CdpSessionPool;

/// Browser data passed to one native analysis plugin.
#[derive(Debug, Clone)]
pub struct AnalysisPageCapture {
    pub dom_snapshot: rgaa_analysis::DomSnapshot,
    pub ax_tree: rgaa_analysis::AxTree,
    pub screenshot: rgaa_analysis::RgbaImage,
    pub dpr: f32,
    pub lang_declared: Option<String>,
    pub network: NetworkCapture,
}

fn public_capture_host(host: &str) -> bool {
    if std::env::var("OBSCURA_ALLOW_PRIVATE_NETWORK")
        .ok()
        .as_deref()
        == Some("1")
    {
        return true;
    }
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".localhost") {
        return false;
    }
    host.parse::<std::net::IpAddr>()
        .map_or(true, |ip| match ip {
            std::net::IpAddr::V4(ip) => {
                !ip.is_private() && !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified()
            }
            std::net::IpAddr::V6(ip) => {
                !ip.is_loopback() && !ip.is_unspecified() && !ip.is_unique_local()
            }
        })
}

/// One request observed through CDP Network events.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NetworkRequest {
    /// CDP `requestId`; an unfinished document may use the `Page.navigate` command ID if Obscura
    /// has not emitted its network event by the capture deadline.
    pub id: String,
    /// Request URL (final URL when a response was observed).
    pub url: String,
    /// HTTP status when a response was received.
    pub status: Option<u16>,
    /// CDP resource type, such as `Document`, `Image` or `Fetch`.
    pub resource_type: Option<String>,
    /// On-wire bytes transferred, unavailable from Obscura 0.2.4.
    pub transferred_bytes: Option<u64>,
    /// Decoded body bytes reported as `encodedDataLength` by `loadingFinished`.
    pub decoded_bytes: Option<u64>,
    /// Whether the URL host differs from the document host.
    pub third_party: bool,
    /// Selected response headers (`content-type`, `content-length`, `cache-control`, `server`).
    pub response_headers: HashMap<String, String>,
}

/// One cookie present after a page load. Values are deliberately never read.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CapturedCookie {
    pub name: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    /// Whether the cookie expires with the browser session.
    pub session: bool,
}

/// Requests and cookies of one page loaded in a fresh browser context.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NetworkCapture {
    pub requests: Vec<NetworkRequest>,
    /// `None` when the browser did not return its cookie jar.
    pub cookies: Option<Vec<CapturedCookie>>,
}

/// One page load observed before and after a single script-driven action.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ActionCapture {
    /// Everything seen before the action; the whole load when no action happened.
    pub avant: NetworkCapture,
    /// Last non-null value returned by the script.
    pub resultat: Option<serde_json::Value>,
    /// New requests, and the cookie jar, after a script value carrying `"fait": true`.
    pub apres: Option<NetworkCapture>,
}

/// How long a settled page is re-offered to the script (banners are often injected late).
const ACTION_WAIT: Duration = Duration::from_secs(5);
/// Minimum observation after the action, for requests it starts with a delay.
const AFTER_ACTION_QUIET: Duration = Duration::from_secs(2);

fn captured_cookies(result: &serde_json::Value) -> Option<Vec<CapturedCookie>> {
    let text = |cookie: &serde_json::Value, key: &str| cookie[key].as_str().map(str::to_owned);
    let mut cookies = result["cookies"]
        .as_array()?
        .iter()
        .map(|cookie| {
            Some(CapturedCookie {
                name: text(cookie, "name")?,
                domain: text(cookie, "domain")?,
                path: text(cookie, "path")?,
                secure: cookie["secure"].as_bool()?,
                http_only: cookie["httpOnly"].as_bool()?,
                session: cookie["session"].as_bool()?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    cookies.sort_by(|a, b| (&a.domain, &a.name, &a.path).cmp(&(&b.domain, &b.name, &b.path)));
    Some(cookies)
}

pub use config::{
    AdvancedRulePolicy, AnalyzeConfig, AnalyzeRequest, CookieReference, CookieSameSite,
    NeedsReviewPolicy, PreScanAction, ScreenshotConfig, ScreenshotFormat, ScreenshotPolicy,
    Viewport, WaitForState, MAX_WAITFOR_TIMEOUT_MS,
};
pub use evidence::{EvidenceArtifact, EvidenceRef, EvidenceStore};
pub use guided::{
    is_stable_accessibility_reference, GuidedAction, GuidedExecutor, GuidedObservation,
    GuidedRunResult, GuidedStep, GuidedTest, TerminationReason,
};
pub use results::{AnalyzePageResult, IgtElement, IgtIssue, IgtResult, IgtResults, ObscuraError};
use rgaa_core::{CriterionStatus, Finding, FindingFingerprint, QualifiedId};
use rgaa_rules::AxeMapper;
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// Obscura 0.2.4 keeps `!important` inside `style.getPropertyValue()` and answers `""` to
/// `getPropertyPriority()`, so axe's `avoid-inline-spacing` (10.12) could never fire.
/// A conforming engine never puts `!important` in the value, so there the shim is inert.
/// shortcut: patches the engine from the page, drop it once Obscura's CSSOM reports priority.
const CSSOM_PRIORITY_SHIM: &str = r#"(() => {
  const P = CSSStyleDeclaration.prototype, value = P.getPropertyValue, priority = P.getPropertyPriority;
  const IMP = /\s*!\s*important\s*$/i;
  P.getPropertyValue = function (n) { return String(value.call(this, n)).replace(IMP, ''); };
  P.getPropertyPriority = function (n) {
    return priority.call(this, n) || (IMP.test(String(value.call(this, n))) ? 'important' : '');
  };
})();"#;

/// Embedded axe-core 4.9.1 source (minified) for offline audits and reproducibility.
/// Previously fetched from CDN at runtime; now embedded at compile time.
const EMBEDDED_AXE_CORE: &str = include_str!("../assets/axe-core-4.9.1.min.js");

/// Pinned substrate version. Keep in sync with `OBSCURA_VERSION` in
/// `install.sh` / `install.ps1` and the e2e gate in `ci.yml`.
const OBSCURA_PINNED_VERSION: &str = "obscura 0.2.4";

/// Maximum axe selectors retained per crawled page for transverse matching.
pub const MAX_TRANSVERSE_TARGETS_PER_PAGE: usize = 32;
/// Maximum selector length accepted for transverse matching.
pub const MAX_TRANSVERSE_SELECTOR_LEN: usize = 256;
/// Maximum serialized target map passed to one Obscura evaluation script.
pub const MAX_TRANSVERSE_TARGETS_JSON_BYTES: usize = 1024 * 1024;

fn escape_js_string(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\'', "\\'")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn extract_current_url_from_cdp_response(
    response: &serde_json::Value,
) -> Result<&str, &'static str> {
    response
        .pointer("/result/value")
        .and_then(serde_json::Value::as_str)
        .filter(|url| !url.is_empty())
        .ok_or("CDP returned no current page URL")
}

/// Turn a criterion ID like `"11.4"` into a valid JS identifier fragment
/// (`"11_4"`): anything that isn't `[A-Za-z0-9_]` becomes `_`.
fn sanitize_js_identifier(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

#[derive(Debug, Deserialize)]
struct AxeViolationPayload {
    id: String,
    impact: Option<String>,
    description: String,
    help: Option<String>,
    nodes: Vec<AxeNodePayload>,
}

#[derive(Debug, Deserialize)]
struct AxeNodePayload {
    target: Vec<String>,
    html: String,
    #[serde(rename = "failureSummary")]
    failure_summary: Option<String>,
}

/// Accepte les deux formes transmises par la chaîne : le tableau de violations nu
/// (fixtures, chemin natif) et l'objet `{violations, incomplete}` émis depuis le
/// prérequis bloquant n° 1. Ne valide que `violations` : `incomplete` est contrôlé à
/// l'extraction.
fn validate_axe_payload(
    value: &serde_json::Value,
) -> Result<Vec<AxeViolationPayload>, ObscuraError> {
    match value.get("violations") {
        Some(violations) => validate_axe_violation_array(violations),
        None => validate_axe_violation_array(value),
    }
}

pub(crate) fn validate_axe_violation_array(
    value: &serde_json::Value,
) -> Result<Vec<AxeViolationPayload>, ObscuraError> {
    validate_axe_entries(value, true)
}

/// Like [`validate_axe_violation_array`], for the `incomplete` array — with one difference.
///
/// A violation is a proven failure: it must name the nodes it was proven on. An
/// `incomplete` entry is axe saying « I could not decide », and axe-core also files there
/// a rule that **threw an exception**, with `nodes: []` and a description saying so. That
/// entry carries no node, yet it is exactly the kind of « I don't know » this pipeline must
/// not lose: dropping it would let a criterion pass on the silence of a rule that never ran
/// — the defect #364 exists to close. Rejecting it instead failed the whole page, so one
/// rule that cannot run in this DOM took every other axe result with it.
///
/// So `nodes` may be empty here, but the entry must still name the rule and say what
/// happened: an entry with no `id` or no `description` is malformed, not undecided.
pub(crate) fn validate_axe_incomplete_array(
    value: &serde_json::Value,
) -> Result<Vec<AxeViolationPayload>, ObscuraError> {
    validate_axe_entries(value, false)
}

fn validate_axe_entries(
    value: &serde_json::Value,
    require_nodes: bool,
) -> Result<Vec<AxeViolationPayload>, ObscuraError> {
    let array = value
        .as_array()
        .ok_or_else(|| ObscuraError::Json("axe violations must be an array".into()))?;
    let mut payload = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let violation =
            serde_json::from_value::<AxeViolationPayload>(item.clone()).map_err(|error| {
                ObscuraError::Json(format!("invalid axe violation at index {index}: {error}"))
            })?;
        // Name the rule and the empty field: « required fields are empty » alone sent a
        // CI run chasing which of the three it was, on an entry it could not identify.
        let mut empty = Vec::new();
        if violation.id.trim().is_empty() {
            empty.push("id");
        }
        if violation.description.trim().is_empty() {
            empty.push("description");
        }
        if require_nodes && violation.nodes.is_empty() {
            empty.push("nodes");
        }
        if !empty.is_empty() {
            return Err(ObscuraError::Json(format!(
                "invalid axe violation at index {index} (rule '{}'): required fields are empty: {}",
                violation.id,
                empty.join(", ")
            )));
        }
        if let Some((node_index, node)) = violation
            .nodes
            .iter()
            .enumerate()
            .find(|(_, node)| node.target.is_empty() || node.html.trim().is_empty())
        {
            return Err(ObscuraError::Json(format!(
                "invalid axe violation at index {index} (rule '{}'): malformed node at index \
                 {node_index} (target empty: {}, html blank: {})",
                violation.id,
                node.target.is_empty(),
                node.html.trim().is_empty()
            )));
        }
        payload.push(violation);
    }
    Ok(payload)
}

fn findings_from_axe(
    url: &str,
    value: &serde_json::Value,
    evidence: &[rgaa_core::EvidenceRef],
) -> Result<Vec<Finding>, ObscuraError> {
    let payload = validate_axe_payload(value)?;
    let normalized =
        serde_json::to_string(value).map_err(|error| ObscuraError::Json(error.to_string()))?;
    let mapped =
        AxeMapper::map(&normalized).map_err(|error| ObscuraError::Evaluation(error.to_string()))?;
    let mut findings = Vec::new();
    for violation in payload {
        let mut criteria = mapped
            .iter()
            .filter(|(_, criterion)| {
                criterion
                    .violations
                    .iter()
                    .any(|item| item.rule_id == violation.id)
            })
            .map(|(criterion_id, _)| criterion_id.clone())
            .collect::<Vec<_>>();
        criteria.sort();
        if criteria.is_empty() {
            criteria.push("unmapped".into());
        }
        for (node_index, node) in violation.nodes.iter().enumerate() {
            for criterion_id in &criteria {
                let target = node.target.join(" | ");
                let mut finding =
                    Finding::new(format!("rgaa-{criterion_id}-{}-{node_index}", violation.id));
                finding.rule = violation.id.clone();
                finding.criterion_id = if criterion_id == "unmapped" {
                    None
                } else {
                    Some(parse_mapped_criterion_id(criterion_id)?)
                };
                finding.url = url.into();
                finding.target = target;
                finding.html = Some(node.html.clone());
                finding.details = node
                    .failure_summary
                    .clone()
                    .or_else(|| Some(violation.description.clone()));
                finding.status = CriterionStatus::Fail;
                finding.severity = violation.impact.clone().or_else(|| Some("unknown".into()));
                finding.description = Some(violation.description.clone());
                finding.remediation = violation.help.clone();
                finding.evidence = evidence.to_vec();
                finding.source = "axe-core".into();
                findings.push(finding);
            }
        }
    }
    findings.sort_by_key(|finding| {
        (
            finding.id.clone(),
            FindingFingerprint::from_finding(finding),
        )
    });
    Ok(findings)
}

fn parse_mapped_criterion_id(id: &str) -> Result<QualifiedId, ObscuraError> {
    id.parse().map_err(|error| {
        ObscuraError::Evaluation(format!("invalid mapped criterion ID `{id}`: {error}"))
    })
}

/// Per-request bound on the readiness probe, so one stalled connection cannot
/// outlast the 50-try startup deadline.
const READINESS_PROBE_TIMEOUT_MS: u64 = 500;

/// How long a freshly answered probe waits before confirming the child we spawned
/// is still alive. A child that lost the port bind exits well inside this.
const OWNERSHIP_SETTLE_MS: u64 = 150;
/// Wait at most 30 seconds for another bridge to stop and return its lease before failing startup.
const WORKER_BUDGET_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// How many ephemeral ports `start_server` tries before giving up. Each retry
/// follows a port lost to another process between allocation and `obscura
/// serve`'s own bind (the allocation cannot reserve it); losing that race three
/// times in a row means something else is wrong, and the last error says what.
const MAX_PORT_ATTEMPTS: usize = 3;

/// Obscura workers currently granted to running servers in this process.
///
/// Every bridge on its own ephemeral port starts its own `obscura serve`, and
/// each one used to ask for one worker per CPU: N overlapping batches meant
/// N × CPU workers. The budget below caps the total instead (see
/// [`WorkerLease`]).
static WORKERS_IN_USE: std::sync::Mutex<usize> = std::sync::Mutex::new(0);

/// A share of the process-wide worker budget, held for as long as the server it
/// was granted to runs, and given back on drop.
#[derive(Debug)]
struct WorkerLease<'a> {
    in_use: &'a std::sync::Mutex<usize>,
    workers: usize,
}

impl<'a> WorkerLease<'a> {
    fn acquire(in_use: &'a std::sync::Mutex<usize>, budget: usize) -> Option<Self> {
        let mut count = in_use
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Reserve at most half the process budget for a bridge so one long-lived
        // MCP bridge cannot starve the separate bridge used by audit_url.
        let workers = budget.saturating_sub(*count).min(budget.div_ceil(2));
        if workers == 0 {
            return None;
        }
        *count += workers;
        Some(Self { in_use, workers })
    }
}

impl Drop for WorkerLease<'_> {
    fn drop(&mut self) {
        let mut count = self
            .in_use
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *count -= self.workers;
    }
}

/// Why one attempt at starting the server failed: only a lost port is worth a
/// retry on a fresh one.
enum StartFailure {
    /// The port went to someone else before (or while) our child bound it.
    PortConflict(String),
    /// Anything else: a retry on another port would fail the same way.
    Fatal(String),
}

impl StartFailure {
    fn into_message(self) -> String {
        match self {
            Self::PortConflict(message) | Self::Fatal(message) => message,
        }
    }
}

impl From<String> for StartFailure {
    fn from(message: String) -> Self {
        Self::Fatal(message)
    }
}

pub struct ObscuraBridge {
    binary_path: String,
    verified_version: Option<String>,
    server_port: u16,
    /// True when `server_port` was allocated by [`with_ephemeral_port`](Self::with_ephemeral_port):
    /// the port is then this bridge's alone, so any listener already on it is foreign.
    /// False for the default port and for [`with_port`](Self::with_port), whose
    /// behaviour is unchanged — see `start_server`.
    owns_port: bool,
    server_process: std::sync::Mutex<Option<Child>>,
    // Retained after `try_wait` reaps an externally killed parent so Drop can
    // still kill any workers left in its process group.
    server_process_group: Option<u32>,
    /// This server's share of the process-wide worker budget; `None` while no
    /// server runs, and always `None` on clones and handles.
    worker_lease: Option<WorkerLease<'static>>,
    cdp_pool: Option<Arc<CdpSessionPool>>,
}

impl ObscuraBridge {
    /// Capture a page's requests. A missing host predicate fails closed and returns no entries.
    /// Only URLs accepted by the injected predicate are included. This method does not wire the
    /// journal into normal audit results or navigation paths.
    pub async fn capture_network(
        &self,
        url: &str,
        host_is_public: Option<&(dyn Fn(&str) -> bool + Sync)>,
    ) -> Result<Vec<NetworkRequest>, String> {
        Ok(self
            .capture_network_with_cookies(url, host_is_public)
            .await?
            .requests)
    }

    /// Same as [`Self::capture_network`], plus the cookies present after the load. The page runs
    /// in its own browser context, so no earlier visit (or consent) leaks into the capture.
    pub async fn capture_network_with_cookies(
        &self,
        url: &str,
        host_is_public: Option<&(dyn Fn(&str) -> bool + Sync)>,
    ) -> Result<NetworkCapture, String> {
        Ok(self.capture_page(url, host_is_public, None).await?.avant)
    }

    /// Same capture, split around one action. Once the page is quiet, `script` is evaluated until
    /// it returns an object with `"fait": true` or [`ACTION_WAIT`] elapses.
    // shortcut: a page that never goes quiet within 30 s never gets the script; offer it on a
    // timer instead if real sites with heartbeat requests show up as "not acted".
    pub async fn capture_network_around_action(
        &self,
        url: &str,
        host_is_public: Option<&(dyn Fn(&str) -> bool + Sync)>,
        script: &str,
    ) -> Result<ActionCapture, String> {
        self.capture_page(url, host_is_public, Some(script)).await
    }

    async fn capture_page(
        &self,
        url: &str,
        host_is_public: Option<&(dyn Fn(&str) -> bool + Sync)>,
        script: Option<&str>,
    ) -> Result<ActionCapture, String> {
        let Some(host_is_public) = host_is_public else {
            return Ok(ActionCapture::default());
        };
        let Some(page_host) = reqwest::Url::parse(url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
        else {
            return Ok(ActionCapture::default());
        };
        if !host_is_public(&page_host) {
            return Ok(ActionCapture::default());
        }
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url).await.map_err(|e| e.to_string())?;
        let context_id = Self::cdp_send(
            &mut ws,
            "Target.createBrowserContext",
            serde_json::json!({}),
        )
        .await?
        .get("browserContextId")
        .and_then(|v| v.as_str())
        .ok_or("missing browser context id")?
        .to_owned();
        // Setup stays inside the outcome so the context is disposed even when it fails.
        let outcome = async {
            let target_id = Self::cdp_send(
                &mut ws,
                "Target.createTarget",
                serde_json::json!({"url":"about:blank","browserContextId":context_id}),
            )
            .await?
            .get("targetId")
            .and_then(|v| v.as_str())
            .ok_or("missing target id")?
            .to_owned();
            let session_id = Self::cdp_send(
                &mut ws,
                "Target.attachToTarget",
                serde_json::json!({"targetId":target_id,"flatten":true}),
            )
            .await?
            .get("sessionId")
            .and_then(|v| v.as_str())
            .ok_or("missing session id")?
            .to_owned();
            Self::cdp_send_session(&mut ws, &session_id, "Page.enable", serde_json::json!({}))
                .await?;
            Self::cdp_send_session(
                &mut ws,
                &session_id,
                "Network.enable",
                serde_json::json!({}),
            )
            .await?;
            let nav_id = Self::cdp_issue(
                &mut ws,
                "Page.navigate",
                serde_json::json!({"url":url}),
                Some(&session_id),
            )
            .await?;
            let mut navigation_loader_id = None;
            let mut requests = HashMap::<String, NetworkRequest>::new();
            let mut request_hosts = HashMap::<String, String>::new();
            let mut denied = std::collections::HashSet::new();
            let mut pending = std::collections::HashSet::new();
            let mut final_document_host = None;
            let mut deadline = Instant::now() + Duration::from_secs(30);
            let mut deadline_reached = false;
            let mut loaded = false;
            let mut quiet_until = None;
            // Pending (cookie jar, script) command ids, and the journal as it was when issued.
            let mut evaluation = None;
            let mut snapshot = (std::collections::HashSet::new(), None);
            let mut jar_before = None;
            let mut script_deadline = None;
            let mut resultat = None;
            let mut acted = false;
            loop {
                if Instant::now() >= deadline {
                    deadline_reached = true;
                    break;
                }
                if evaluation.is_none()
                    && loaded
                    && pending.is_empty()
                    && quiet_until.is_some_and(|until| Instant::now() >= until)
                {
                    let Some(script) = script.filter(|_| !acted) else {
                        break;
                    };
                    let now = Instant::now();
                    if now >= *script_deadline.get_or_insert(now + ACTION_WAIT) {
                        break;
                    }
                    // Both are issued without awaiting, so no network event is discarded.
                    let jar_id = Self::cdp_issue(
                        &mut ws,
                        "Network.getAllCookies",
                        serde_json::json!({}),
                        Some(&session_id),
                    )
                    .await?;
                    let script_id = Self::cdp_issue(
                        &mut ws,
                        "Runtime.evaluate",
                        serde_json::json!({"expression":script,"returnByValue":true}),
                        Some(&session_id),
                    )
                    .await?;
                    evaluation = Some((jar_id, script_id));
                    snapshot = (
                        requests.keys().cloned().collect(),
                        final_document_host.clone(),
                    );
                }
                let wait = quiet_until
                    .map(|until| {
                        until
                            .saturating_duration_since(Instant::now())
                            .min(Duration::from_millis(500))
                    })
                    .unwrap_or(Duration::from_secs(1));
                let message = match tokio::time::timeout(wait, ws.next()).await {
                    Err(_) => continue,
                    Ok(Some(Ok(Message::Text(text)))) => {
                        serde_json::from_str::<serde_json::Value>(&text).ok()
                    }
                    Ok(Some(Ok(_))) => continue,
                    Ok(Some(Err(error))) => return Err(error.to_string()),
                    Ok(None) => return Err("CDP WebSocket closed during network capture".into()),
                };
                let Some(message) = message else { continue };
                if message.get("id").and_then(|v| v.as_u64()) == Some(nav_id) {
                    navigation_loader_id = message
                        .pointer("/result/loaderId")
                        .and_then(|value| value.as_str())
                        .map(str::to_owned);
                    continue;
                }
                if let Some((jar_id, script_id)) = evaluation {
                    let id = message.get("id").and_then(|v| v.as_u64());
                    if id == Some(jar_id) {
                        jar_before = captured_cookies(&message["result"]);
                        continue;
                    }
                    if id == Some(script_id) {
                        evaluation = None;
                        let value = &message["result"]["result"]["value"];
                        if !value.is_null() {
                            resultat = Some(value.clone());
                        }
                        acted = value["fait"] == serde_json::json!(true);
                        let wait = if acted {
                            deadline = Instant::now() + Duration::from_secs(30);
                            AFTER_ACTION_QUIET
                        } else {
                            Duration::from_millis(500)
                        };
                        quiet_until = Some(Instant::now() + wait);
                        continue;
                    }
                }
                let method = message
                    .get("method")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let params = &message["params"];
                if method == "Page.loadEventFired" {
                    loaded = true;
                    quiet_until =
                        quiet_until.max(Some(Instant::now() + Duration::from_millis(500)));
                    continue;
                }
                let Some(id) = params.get("requestId").and_then(|v| v.as_str()) else {
                    continue;
                };
                match method {
                    "Network.requestWillBeSent" => {
                        let Some(request_url) =
                            params.pointer("/request/url").and_then(|v| v.as_str())
                        else {
                            continue;
                        };
                        let Some(host) = reqwest::Url::parse(request_url)
                            .ok()
                            .and_then(|parsed| parsed.host_str().map(str::to_owned))
                        else {
                            denied.insert(id.to_owned());
                            requests.remove(id);
                            pending.remove(id);
                            continue;
                        };
                        if !host_is_public(&host) {
                            denied.insert(id.to_owned());
                            requests.remove(id);
                            request_hosts.remove(id);
                            pending.remove(id);
                            continue;
                        }
                        let resource_type = params.get("type").and_then(|v| v.as_str());
                        if resource_type == Some("Document") {
                            final_document_host = Some(host.clone());
                        }
                        request_hosts.insert(id.to_owned(), host);
                        requests
                            .entry(id.to_owned())
                            .and_modify(|r| r.url = request_url.to_owned())
                            .or_insert(NetworkRequest {
                                id: id.to_owned(),
                                url: request_url.to_owned(),
                                status: None,
                                resource_type: resource_type.map(str::to_owned),
                                transferred_bytes: None,
                                decoded_bytes: None,
                                third_party: false,
                                response_headers: HashMap::new(),
                            });
                        pending.insert(id.to_owned());
                        quiet_until =
                            quiet_until.max(Some(Instant::now() + Duration::from_millis(500)));
                    }
                    "Network.responseReceived" if !denied.contains(id) => {
                        let Some(response) = params.get("response") else {
                            continue;
                        };
                        let response_url = response
                            .get("url")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default();
                        let Some(response_host) = reqwest::Url::parse(response_url)
                            .ok()
                            .and_then(|parsed| parsed.host_str().map(str::to_owned))
                        else {
                            denied.insert(id.to_owned());
                            requests.remove(id);
                            request_hosts.remove(id);
                            pending.remove(id);
                            continue;
                        };
                        if !host_is_public(&response_host) {
                            denied.insert(id.to_owned());
                            requests.remove(id);
                            request_hosts.remove(id);
                            pending.remove(id);
                            continue;
                        }
                        request_hosts.insert(id.to_owned(), response_host.clone());
                        let Some(request) = requests.get_mut(id) else {
                            continue;
                        };
                        request.url = response_url.to_owned();
                        request.status = response
                            .get("status")
                            .and_then(|v| v.as_u64())
                            .map(|n| n as u16);
                        request.resource_type = params
                            .get("type")
                            .and_then(|v| v.as_str())
                            .map(str::to_owned);
                        if request.resource_type.as_deref() == Some("Document") {
                            final_document_host = Some(response_host);
                        }
                        if let Some(headers) = response.get("headers").and_then(|v| v.as_object()) {
                            for key in ["content-type", "content-length", "cache-control", "server"]
                            {
                                if let Some((_, value)) = headers
                                    .iter()
                                    .find(|(name, _)| name.eq_ignore_ascii_case(key))
                                {
                                    request.response_headers.insert(
                                        key.into(),
                                        value
                                            .as_str()
                                            .map(str::to_owned)
                                            .unwrap_or_else(|| value.to_string()),
                                    );
                                }
                            }
                        }
                        quiet_until =
                            quiet_until.max(Some(Instant::now() + Duration::from_millis(500)));
                    }
                    "Network.loadingFinished" if !denied.contains(id) => {
                        if let Some(request) = requests.get_mut(id) {
                            request.decoded_bytes =
                                params.get("encodedDataLength").and_then(|v| v.as_u64());
                        }
                        pending.remove(id);
                        quiet_until =
                            quiet_until.max(Some(Instant::now() + Duration::from_millis(500)));
                    }
                    "Network.loadingFailed" if !denied.contains(id) => {
                        pending.remove(id);
                        quiet_until =
                            quiet_until.max(Some(Instant::now() + Duration::from_millis(500)))
                    }
                    _ => {}
                }
            }
            if deadline_reached
                && !requests
                    .values()
                    .any(|request| request.resource_type.as_deref() == Some("Document"))
            {
                let id = navigation_loader_id.unwrap_or_else(|| format!("navigation-{nav_id}"));
                let host = reqwest::Url::parse(url)
                    .ok()
                    .and_then(|parsed| parsed.host_str().map(str::to_owned));
                if let Some(host) = host.filter(|host| host_is_public(host)) {
                    request_hosts.insert(id.clone(), host.clone());
                    final_document_host.get_or_insert(host);
                    requests.insert(
                        id.clone(),
                        NetworkRequest {
                            id,
                            url: url.to_owned(),
                            status: None,
                            resource_type: Some("Document".into()),
                            transferred_bytes: None,
                            decoded_bytes: None,
                            third_party: false,
                            response_headers: HashMap::new(),
                        },
                    );
                }
            }
            let (ids_before, host_before) = snapshot;
            for (id, request) in requests.iter_mut() {
                // A click may navigate elsewhere: earlier requests keep the earlier document.
                let host = if acted && ids_before.contains(id) {
                    &host_before
                } else {
                    &final_document_host
                };
                let document_host = host.as_deref().unwrap_or(&page_host);
                request.third_party =
                    request_hosts.get(&request.id).map(String::as_str) != Some(document_host);
            }
            let mut requests = requests.into_values().collect::<Vec<_>>();
            requests.sort_by(|left, right| left.url.cmp(&right.url));
            // A browser still busy with an unfinished navigation may not answer: the
            // request journal stays usable, cookies are reported as unavailable.
            let cookies = Self::cdp_send_session(
                &mut ws,
                &session_id,
                "Network.getAllCookies",
                serde_json::json!({}),
            )
            .await
            .ok()
            .and_then(|result| captured_cookies(&result));
            let (avant, apres) = if acted {
                let (before, after) = requests
                    .into_iter()
                    .partition(|request| ids_before.contains(&request.id));
                (
                    NetworkCapture {
                        requests: before,
                        cookies: jar_before,
                    },
                    Some(NetworkCapture {
                        requests: after,
                        cookies,
                    }),
                )
            } else {
                (NetworkCapture { requests, cookies }, None)
            };
            Ok::<_, String>(ActionCapture {
                avant,
                resultat,
                apres,
            })
        }
        .await;
        // Disposing the context closes its page and drops its cookie jar.
        let dispose = Self::cdp_send(
            &mut ws,
            "Target.disposeBrowserContext",
            serde_json::json!({"browserContextId": context_id}),
        )
        .await
        .map(|_| ());
        let socket = ws.close(None).await.map_err(|error| error.to_string());
        let cleanup = dispose.and(socket);
        match (outcome, cleanup) {
            (Ok(result), Ok(())) => Ok(result),
            (Ok(_), Err(e)) => Err(e),
            (Err(e), _) => Err(e),
        }
    }

    /// Returns the binary path used for the obscura substrate.
    #[must_use]
    pub fn binary_path(&self) -> &str {
        &self.binary_path
    }

    /// Returns the exact version checked before this bridge started its server.
    #[must_use]
    pub fn verified_version(&self) -> Option<&str> {
        self.verified_version.as_deref()
    }
}

impl Clone for ObscuraBridge {
    fn clone(&self) -> Self {
        Self {
            binary_path: self.binary_path.clone(),
            verified_version: self.verified_version.clone(),
            server_port: self.server_port,
            owns_port: self.owns_port,
            server_process: std::sync::Mutex::new(None), // Don't clone the child process
            server_process_group: None,
            worker_lease: None,
            cdp_pool: self.cdp_pool.clone(),
        }
    }
}

impl Default for ObscuraBridge {
    fn default() -> Self {
        Self::new()
    }
}

/// Resolves the `--workers` count for `obscura serve`: `env_val` parsed as a
/// positive integer if present, else one worker per CPU (minimum two so a
/// single-CPU process can run both its MCP and audit bridges).
fn resolve_workers(env_val: Option<&str>, cpu_count: usize) -> usize {
    env_val
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|w| *w > 0)
        .unwrap_or(cpu_count.max(2))
}

/// True when `OBSCURA_VERBOSE=1` was requested — drops `--quiet` and stops
/// nulling the child's stdio.
fn is_verbose_requested(env_val: Option<&str>) -> bool {
    env_val == Some("1")
}

impl ObscuraBridge {
    pub fn new() -> Self {
        Self {
            binary_path: "obscura".to_string(),
            verified_version: None,
            server_port: 9222,
            owns_port: false,
            server_process: std::sync::Mutex::new(None),
            server_process_group: None,
            worker_lease: None,
            cdp_pool: None,
        }
    }

    pub fn with_binary_path(path: String) -> Self {
        Self {
            binary_path: path,
            verified_version: None,
            server_port: 9222,
            owns_port: false,
            server_process: std::sync::Mutex::new(None),
            server_process_group: None,
            worker_lease: None,
            cdp_pool: None,
        }
    }

    /// Create a bridge using the `RGAA_OBSCURA_BIN` env var if set,
    /// otherwise falling back to `"obscura"` in PATH.
    pub fn from_env() -> Self {
        match std::env::var("RGAA_OBSCURA_BIN") {
            Ok(path) if !path.is_empty() => Self::with_binary_path(path),
            _ => Self::new(),
        }
    }

    /// Returns a lightweight handle to the same running server: shares
    /// `binary_path`/`server_port`, but owns no server process itself, so
    /// dropping it never stops the server. Use this to give each
    /// concurrently running audit its own `ObscuraBridge` (and thus its own
    /// `BrowserSession`, not a mutex shared across every in-flight audit)
    /// while the original bridge — which does own the process — stays alive
    /// for as long as the batch needs the server up.
    #[must_use]
    pub fn handle(&self) -> Self {
        Self {
            binary_path: self.binary_path.clone(),
            verified_version: self.verified_version.clone(),
            server_port: self.server_port,
            owns_port: self.owns_port,
            server_process: std::sync::Mutex::new(None),
            server_process_group: None,
            worker_lease: None,
            cdp_pool: self.cdp_pool.clone(),
        }
    }

    /// Report the substrate binary's self-declared version (`<binary> --version`).
    ///
    /// # Errors
    ///
    /// Returns [`ObscuraError::ProcessStartup`] when the binary cannot be
    /// executed or reports failure.
    pub async fn binary_version(&self) -> Result<String, ObscuraError> {
        let output = Command::new(&self.binary_path)
            .arg("--version")
            .output()
            .await
            .map_err(|error| {
                ObscuraError::ProcessStartup(format!("failed to query obscura version: {error}"))
            })?;
        if !output.status.success() {
            return Err(ObscuraError::ProcessStartup(format!(
                "obscura --version exited with {}",
                output.status
            )));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    /// Pin the CDP server to a fixed port.
    ///
    /// Prefer [`with_ephemeral_port`](Self::with_ephemeral_port) for anything
    /// that may run more than once at a time (tests above all): a fixed port is
    /// shared state between processes. A bridge on a fixed port keeps the
    /// historical behaviour of [`start_server`](Self::start_server) — it does
    /// **not** refuse a port that is already served, so that overlapping
    /// production audits on the default port still work. That sharing is fragile
    /// (the bridge that owns the server stops it when it drops), which is why
    /// tests must not use it.
    #[must_use]
    pub fn with_port(mut self, port: u16) -> Self {
        self.server_port = port;
        self.owns_port = false;
        self
    }

    /// Pin the CDP server to a port the OS reports free at call time, instead
    /// of a fixed one.
    ///
    /// Two concurrent runs on a fixed port used to steal each other's server:
    /// `start_server`'s readiness probe accepted *any* successful
    /// `/json/version` on that port, so the second run attached to the first
    /// run's server and lost its CDP connection the moment that run exited. A
    /// per-invocation port removes the shared state entirely.
    ///
    /// The port is allocated by binding `127.0.0.1:0` and reading back the
    /// assigned port, so there is a small window between the allocation and
    /// `obscura serve`'s own bind in which another process could take it. The
    /// bridge then treats the port as exclusively its own: `start_server`
    /// never attaches to a port that is already taken, and accepts readiness
    /// only while the child it spawned is still alive — a child that lost the
    /// bind exits within milliseconds, so a foreign server's `/json/version`
    /// answer is no longer mistaken for ours. A port lost that way is abandoned
    /// for a fresh one, a bounded number of times ([`MAX_PORT_ATTEMPTS`]), so
    /// the race costs a retry rather than the audit.
    ///
    /// # Errors
    ///
    /// Returns an error when no loopback port can be allocated. Deliberately
    /// fallible rather than falling back to the default port: a silent fallback
    /// to shared state is the failure this method exists to prevent.
    #[must_use = "the builder returns the configured bridge; discarding the Result drops it"]
    pub fn with_ephemeral_port(mut self) -> Result<Self, String> {
        self.server_port = Self::allocate_ephemeral_port()?;
        self.owns_port = true;
        Ok(self)
    }

    /// Like [`with_ephemeral_port`](Self::with_ephemeral_port), but the port is
    /// allocated only when [`start_server`](Self::start_server) runs — and an
    /// allocation failure is returned from there.
    ///
    /// For long-lived processes that may never need a browser (the MCP
    /// servers): allocating at construction made a failed allocation kill the
    /// whole server at startup, browser-free tools included. Until the server
    /// starts, [`server_port`](Self::server_port) reports `0`.
    #[must_use]
    pub fn with_deferred_ephemeral_port(mut self) -> Self {
        self.server_port = 0;
        self.owns_port = true;
        self
    }

    /// Ask the OS for a free loopback port by binding port 0 and reading back
    /// what it assigned.
    fn allocate_ephemeral_port() -> Result<u16, String> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")
            .map_err(|error| format!("failed to allocate an ephemeral CDP port: {error}"))?;
        listener
            .local_addr()
            .map(|addr| addr.port())
            .map_err(|error| format!("failed to read back the allocated CDP port: {error}"))
    }

    /// True when `127.0.0.1:port` cannot be bound, i.e. something already
    /// holds it.
    fn port_is_taken(port: u16) -> bool {
        std::net::TcpListener::bind(("127.0.0.1", port)).is_err()
    }

    /// The port this bridge's CDP server listens on.
    #[must_use]
    pub fn server_port(&self) -> u16 {
        self.server_port
    }

    /// Analyze one page using the structured audit contract.
    ///
    /// Request validation failures are returned as [`ObscuraError`]. Browser
    /// failures are returned in the page envelope so callers cannot mistake a
    /// failed page for a clean page. The returned page carries the substrate
    /// [`binary_version`](Self::binary_version) when it can be determined.
    pub async fn analyze(
        &self,
        request: &AnalyzeRequest,
    ) -> Result<AnalyzePageResult, ObscuraError> {
        self.analyze_with_screenshot_writer(request, None).await
    }

    pub async fn analyze_with_screenshot_writer(
        &self,
        request: &AnalyzeRequest,
        screenshot_writer: Option<&ScreenshotWriter>,
    ) -> Result<AnalyzePageResult, ObscuraError> {
        let mut result = self.analyze_inner(request, screenshot_writer).await?;
        // Best-effort: a missing version must not fail the audit itself.
        result.obscura_version = self.binary_version().await.ok();
        Ok(result)
    }

    async fn analyze_inner(
        &self,
        request: &AnalyzeRequest,
        screenshot_writer: Option<&ScreenshotWriter>,
    ) -> Result<AnalyzePageResult, ObscuraError> {
        request.validate_supported()?;
        let started = Instant::now();
        let axe_source = self.fetch_axe_source();
        let mut attempt = 0;
        let (raw, evidence, igt, final_url) = loop {
            let result = timeout(
                Duration::from_millis(request.config.timeout_ms),
                self.run_configured_axe(request, &axe_source, screenshot_writer),
            )
            .await;
            match result {
                Ok(Ok(result)) => break result,
                Ok(Err(_error)) if attempt < usize::from(request.config.retry_limit) => {
                    attempt += 1;
                    continue;
                }
                Ok(Err(error)) => {
                    return Ok(AnalyzePageResult::failed(
                        &request.url,
                        error,
                        started.elapsed().as_millis() as u64,
                    ))
                }
                Err(_) if attempt < usize::from(request.config.retry_limit) => {
                    attempt += 1;
                    continue;
                }
                Err(_) => {
                    return Ok(AnalyzePageResult::failed(
                        &request.url,
                        ObscuraError::Timeout(format!(
                            "analysis timed out after {} ms",
                            request.config.timeout_ms
                        )),
                        started.elapsed().as_millis() as u64,
                    ))
                }
            }
        };
        let violations = match serde_json::from_str::<serde_json::Value>(&raw) {
            Ok(violations) => violations,
            Err(error) => {
                return Ok(AnalyzePageResult::failed(
                    &request.url,
                    ObscuraError::Json(error.to_string()),
                    started.elapsed().as_millis() as u64,
                ))
            }
        };
        let findings = match findings_from_axe(&request.url, &violations, &evidence) {
            Ok(findings) => findings,
            Err(error) => {
                return Ok(AnalyzePageResult::failed(
                    &request.url,
                    error,
                    started.elapsed().as_millis() as u64,
                ))
            }
        };
        let network = match self
            .capture_network_with_cookies(&final_url, Some(&public_capture_host))
            .await
        {
            Ok(capture) => Some(capture),
            Err(error) => {
                return Ok(AnalyzePageResult::failed(
                    &request.url,
                    ObscuraError::Evidence(format!("network capture failed: {error}")),
                    started.elapsed().as_millis() as u64,
                ))
            }
        };

        if request.config.needs_review_policy == NeedsReviewPolicy::Fail
            && findings
                .iter()
                .any(|f| f.status == rgaa_core::CriterionStatus::Fail)
        {
            return Ok(AnalyzePageResult::failed(
                &request.url,
                ObscuraError::PolicyDenied(
                    "analysis returned findings that require manual review".into(),
                ),
                started.elapsed().as_millis() as u64,
            ));
        }

        let completed = !evidence.is_empty();
        Ok(AnalyzePageResult {
            url: request.url.clone(),
            final_url: Some(final_url),
            findings,
            evidence,
            errors: Vec::new(),
            completed,
            duration_ms: started.elapsed().as_millis() as u64,
            igt,
            obscura_version: None,
            network,
        })
    }

    /// Execute a versioned guided test through the Obscura browser adapter.
    pub async fn run_guided_test(
        &self,
        test: &GuidedTest,
    ) -> Result<GuidedRunResult, ObscuraError> {
        let mut executor = guided::ObscuraGuidedExecutor::connect(self).await?;
        let root = std::env::temp_dir()
            .join("rgaa-guided-evidence")
            .join(&test.id);
        let store = EvidenceStore::new(root);
        let result = test.run(&mut executor, Some(&store)).await;
        let cleanup = executor.close().await;
        match (result, cleanup) {
            (Ok(result), Ok(())) => Ok(result),
            (Ok(_), Err(error)) => Err(error),
            (Err(error), _) => Err(error),
        }
    }

    fn classify_error(error: String) -> ObscuraError {
        let lower = error.to_ascii_lowercase();
        if lower.contains("timed out") || lower.contains("timeout") {
            ObscuraError::Timeout(error)
        } else if lower.contains("navigation") || lower.contains("load") {
            ObscuraError::Navigation(error)
        } else if lower.contains("websocket") || lower.contains("cdp") {
            ObscuraError::CdpTransport(error)
        } else if lower.contains("json") || lower.contains("result") {
            ObscuraError::Json(error)
        } else if lower.contains("screenshot")
            || lower.contains("evidence")
            || lower.contains("dom evidence")
        {
            ObscuraError::Evidence(error)
        } else if lower.contains("missing secret") || lower.contains("policy") {
            ObscuraError::PolicyDenied(error)
        } else if lower.contains("unsupported") {
            ObscuraError::UnsupportedConfiguration(error)
        } else if lower.contains("failed to spawn") {
            ObscuraError::ProcessStartup(error)
        } else {
            ObscuraError::Evaluation(error)
        }
    }

    async fn run_configured_axe(
        &self,
        request: &AnalyzeRequest,
        axe_source: &str,
        screenshot_writer: Option<&ScreenshotWriter>,
    ) -> Result<
        (
            String,
            Vec<rgaa_core::EvidenceRef>,
            Option<IgtResults>,
            String,
        ),
        ObscuraError,
    > {
        let ws_url = self
            .get_browser_ws_url()
            .await
            .map_err(Self::classify_error)?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|error| ObscuraError::CdpTransport(error.to_string()))?;
        let target_id = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": "about:blank"}),
        )
        .await
        .map_err(Self::classify_error)?
        .get("targetId")
        .and_then(|value| value.as_str())
        .ok_or_else(|| ObscuraError::CdpTransport("missing target id".into()))?
        .to_owned();
        let session_id = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await
        .map_err(Self::classify_error)?
        .get("sessionId")
        .and_then(|value| value.as_str())
        .ok_or_else(|| ObscuraError::CdpTransport("missing session id".into()))?
        .to_owned();

        let outcome = self
            .run_axe_core_configured(&mut ws, &session_id, request, axe_source, screenshot_writer)
            .await;
        let cleanup = Self::cleanup_target(&mut ws, &session_id, &target_id).await;
        match (outcome.map_err(Self::classify_error), cleanup) {
            (Ok(value), Ok(())) => Ok(value),
            (Ok(_), Err(error)) => Err(Self::classify_error(error)),
            (Err(error), _) => Err(error),
        }
    }

    async fn run_axe_core_configured(
        &self,
        ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
        session_id: &str,
        request: &AnalyzeRequest,
        axe_source: &str,
        screenshot_writer: Option<&ScreenshotWriter>,
    ) -> Result<
        (
            String,
            Vec<rgaa_core::EvidenceRef>,
            Option<IgtResults>,
            String,
        ),
        String,
    > {
        Self::cdp_send_session(
            ws,
            session_id,
            "Page.navigate",
            serde_json::json!({"url": request.url}),
        )
        .await?;
        Self::wait_for_load(
            ws,
            session_id,
            Duration::from_millis(request.config.timeout_ms),
        )
        .await?;
        Self::cdp_send_session(
            ws,
            session_id,
            "Emulation.setDeviceMetricsOverride",
            serde_json::json!({
                "width": request.config.viewport.width,
                "height": request.config.viewport.height,
                "deviceScaleFactor": 1,
                "mobile": request.config.profile == "mobile"
            }),
        )
        .await?;
        self.apply_cookies(ws, session_id, request).await?;
        self.apply_pre_scan_actions(ws, session_id, request).await?;
        let inject = Self::cdp_send_session(
            ws,
            session_id,
            "Runtime.evaluate",
            serde_json::json!({"expression": format!("(function() {{ {} }})()", axe_source)}),
        )
        .await?;
        if inject.get("exceptionDetails").is_some() {
            return Err("axe-core injection threw an exception".into());
        }
        let axe_argument = request
            .config
            .selector
            .as_ref()
            .map(|selector| serde_json::to_string(selector).map_err(|error| error.to_string()))
            .transpose()?;
        let expression = match axe_argument {
            Some(selector) => format!("axe.run({selector})"),
            None => "axe.run()".into(),
        };
        let result = Self::cdp_send_session(
            ws,
            session_id,
            "Runtime.evaluate",
            serde_json::json!({"expression": expression, "awaitPromise": true, "returnByValue": true}),
        )
        .await?;
        let raw = Self::validate_axe_result(&result)?;
        let violations = serde_json::from_str::<serde_json::Value>(&raw)
            .map_err(|error| format!("invalid axe JSON: {error}"))?;
        let evidence = self
            .capture_evidence(ws, session_id, request, &violations, screenshot_writer)
            .await?;
        let igt = self.run_igt_keyboard(ws, session_id, request).await;
        let current_url = extract_current_url_from_cdp_response(
            &Self::cdp_send_session(
                ws,
                session_id,
                "Runtime.evaluate",
                serde_json::json!({"expression": "location.href", "returnByValue": true}),
            )
            .await?,
        )?
        .to_owned();
        Ok((raw, evidence, igt, current_url))
    }

    async fn apply_cookies(
        &self,
        ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
        session_id: &str,
        request: &AnalyzeRequest,
    ) -> Result<(), String> {
        if request.config.cookie_references.is_empty() {
            return Ok(());
        }
        Self::cdp_send_session(ws, session_id, "Network.enable", serde_json::json!({})).await?;
        for cookie in &request.config.cookie_references {
            let value = match cookie.value.clone() {
                Some(v) => v,
                None => {
                    let key = cookie
                        .name
                        .chars()
                        .map(|c| {
                            if c.is_ascii_alphanumeric() {
                                c.to_ascii_uppercase()
                            } else {
                                '_'
                            }
                        })
                        .collect::<String>();
                    std::env::var(format!("RGAA_COOKIE_{key}"))
                        .map_err(|_| format!("missing secret for cookie '{}'", cookie.name))?
                }
            };
            let mut params = serde_json::json!({
                "name": cookie.name,
                "value": value,
            });
            if let Some(domain) = &cookie.domain {
                params["domain"] = serde_json::Value::String(domain.clone());
            }
            if let Some(path) = &cookie.path {
                params["path"] = serde_json::Value::String(path.clone());
            }
            if let Some(same_site) = &cookie.same_site {
                params["sameSite"] = serde_json::Value::String(match same_site {
                    CookieSameSite::Strict => "Strict".to_string(),
                    CookieSameSite::Lax => "Lax".to_string(),
                    CookieSameSite::None => "None".to_string(),
                });
            }
            if let Some(secure) = cookie.r#secure {
                params["secure"] = serde_json::Value::Bool(secure);
            }
            if let Some(http_only) = cookie.http_only {
                params["httpOnly"] = serde_json::Value::Bool(http_only);
            }
            if let Some(expires) = cookie.expires {
                params["expires"] = serde_json::Value::Number(expires.into());
            }
            let result =
                Self::cdp_send_session(ws, session_id, "Network.setCookie", params).await?;
            if result.get("success").and_then(|v| v.as_bool()) == Some(false) {
                return Err(format!("browser rejected cookie '{}'", cookie.name));
            }
        }
        Ok(())
    }

    /// Build the pre-scan fill snippet: focus the element, assign through the
    /// native prototype setter so framework value trackers observe a real
    /// change, then fire trusted-shape input/change events. Both interpolated
    /// values are JSON string literals, so newlines and quotes survive intact.
    ///
    /// # Panics
    ///
    /// Panics if a selector or value fails JSON serialization, which cannot
    /// happen for `&str` and therefore signals a `serde_json` bug.
    fn fill_expression(selector: &str, value: &str) -> String {
        // Infallible in practice: any &str serializes as JSON. expect() marks
        // the invariant instead of silently injecting an empty string.
        let selector = serde_json::to_string(selector).expect("selector must serialize as JSON");
        let value = serde_json::to_string(value).expect("value must serialize as JSON");
        format!(
            "(() => {{ const el = document.querySelector({selector}); if (!el) throw new Error('pre-scan selector not found'); \
            if (typeof el.focus === 'function') el.focus(); \
            const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : (el instanceof HTMLInputElement ? HTMLInputElement.prototype : null); \
            const setter = proto ? Object.getOwnPropertyDescriptor(proto, 'value').set : null; \
            if (setter) {{ setter.call(el, {value}); }} else {{ el.value = {value}; }} \
            el.dispatchEvent(new InputEvent('input', {{bubbles: true}})); \
            el.dispatchEvent(new Event('change', {{bubbles: true}})); return true; }})()"
        )
    }

    async fn apply_pre_scan_actions(
        &self,
        ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
        session_id: &str,
        request: &AnalyzeRequest,
    ) -> Result<(), String> {
        for action in &request.config.pre_scan_actions {
            let expression = match action {
                PreScanAction::Click { selector } => {
                    let selector = serde_json::to_string(selector).map_err(|e| e.to_string())?;
                    format!(
                        "(() => {{ const el = document.querySelector({selector}); if (!el) throw new Error('pre-scan selector not found'); el.click(); return true; }})()"
                    )
                }
                PreScanAction::Fill { selector, value } => Self::fill_expression(selector, value),
                PreScanAction::WaitFor { selector, state } => {
                    let selector = serde_json::to_string(selector).map_err(|e| e.to_string())?;
                    let check = match state {
                        WaitForState::Visible => "el => el.offsetParent !== null && getComputedStyle(el).visibility !== 'hidden'",
                        WaitForState::Attached => "el => document.body.contains(el)",
                        WaitForState::Hidden => "el => !el.offsetParent && getComputedStyle(el).visibility === 'hidden'",
                        WaitForState::Detached => "el => !document.body.contains(el)",
                    };
                    let allow_missing = matches!(state, WaitForState::Detached);
                    format!(
                        "(async () => {{ const selector = {selector}; const checkFn = {check}; const deadline = Date.now() + {MAX_WAITFOR_TIMEOUT_MS}; while (Date.now() < deadline) {{ const el = document.querySelector(selector); if (el && checkFn(el)) return true; if ({allow_missing} && !el) return true; await new Promise(r => setTimeout(r, 50)); }} throw new Error('waitFor timed out'); }})()"
                    )
                }
            };
            let is_async = matches!(action, PreScanAction::WaitFor { .. });
            // Clicks can trigger navigations (submits, links): settle the page
            // before the next action runs, or axe would race the navigation.
            // Fill mutates in place and WaitFor already polls.
            let settles_navigation = matches!(action, PreScanAction::Click { .. });
            let result = Self::cdp_send_session(
                ws,
                session_id,
                "Runtime.evaluate",
                if is_async {
                    serde_json::json!({"expression": expression, "returnByValue": true, "awaitPromise": true})
                } else {
                    serde_json::json!({"expression": expression, "returnByValue": true})
                },
            )
            .await?;
            if result.get("exceptionDetails").is_some() {
                return Err("pre-scan action evaluation failed".into());
            }
            if settles_navigation {
                Self::wait_for_load(ws, session_id, Duration::from_secs(15)).await?;
            }
        }
        Ok(())
    }

    async fn capture_evidence(
        &self,
        ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
        session_id: &str,
        request: &AnalyzeRequest,
        violations: &serde_json::Value,
        screenshot_writer: Option<&ScreenshotWriter>,
    ) -> Result<Vec<rgaa_core::EvidenceRef>, String> {
        let dom = Self::cdp_send_session(
            ws,
            session_id,
            "Runtime.evaluate",
            serde_json::json!({
                "expression": "document.documentElement.outerHTML",
                "returnByValue": true
            }),
        )
        .await?;
        let dom = dom
            .get("result")
            .and_then(|value| value.get("value"))
            .and_then(|value| value.as_str())
            .ok_or_else(|| "DOM evidence was not returned by the browser".to_string())?;
        let mut evidence = vec![Self::evidence_ref("dom_snapshot", dom.as_bytes())];
        let should_screenshot = match request.config.screenshot.policy {
            ScreenshotPolicy::None => false,
            ScreenshotPolicy::Always => true,
            ScreenshotPolicy::OnFailure => {
                violations.as_array().is_some_and(|items| !items.is_empty())
            }
        };
        if should_screenshot {
            let format_str = match request.config.screenshot.format {
                ScreenshotFormat::Png => "png",
                ScreenshotFormat::Jpeg => "jpeg",
            };
            let screenshot = Self::cdp_send_session(
                ws,
                session_id,
                "Page.captureScreenshot",
                serde_json::json!({ "format": format_str }),
            )
            .await?;
            let data = screenshot
                .get("data")
                .and_then(|value| value.as_str())
                .ok_or_else(|| "screenshot evidence was not returned by the browser".to_string())?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|error| format!("invalid screenshot evidence: {error}"))?;

            if let Some(save_path) = &request.config.screenshot.save_to {
                if let Some(writer) = screenshot_writer {
                    writer(save_path, &bytes).map_err(|error| {
                        format!("failed to save screenshot to {}: {}", save_path, error)
                    })?;
                } else {
                    tokio::fs::write(save_path, &bytes).await.map_err(|e| {
                        format!("failed to save screenshot to {}: {}", save_path, e)
                    })?;
                }
            }

            if request.config.screenshot.inline.unwrap_or(true) {
                evidence.push(Self::evidence_ref("screenshot", &bytes));
            }
        }
        Ok(evidence)
    }

    fn evidence_ref(kind: &str, bytes: &[u8]) -> rgaa_core::EvidenceRef {
        let digest = Sha256::digest(bytes);
        rgaa_core::EvidenceRef::new(kind, format!("sha256:{digest:x}"))
    }

    /// Start the obscura CDP server as a background process.
    ///
    /// Verifies the substrate binary is the pinned version before spawning:
    /// a drifted or missing `RGAA_OBSCURA_BIN` should fail fast here with a
    /// clear error, not silently run against the wrong (or no) backend.
    ///
    /// On a port this bridge owns (`with_ephemeral_port`,
    /// `with_deferred_ephemeral_port`), a port lost to another process between
    /// allocation and `obscura serve`'s bind is retried on a fresh port, up to
    /// [`MAX_PORT_ATTEMPTS`] attempts in all. A fixed port is never retried.
    ///
    /// # Errors
    ///
    /// Returns an error if the worker budget is exhausted, port allocation
    /// fails, or the pinned Obscura server cannot start and become ready.
    pub async fn start_server(&mut self) -> Result<(), String> {
        self.start_server_with(Self::allocate_ephemeral_port).await
    }

    /// [`start_server`](Self::start_server) with the port allocator injected, so
    /// tests can hand out ports they already hold.
    async fn start_server_with(
        &mut self,
        allocate: impl Fn() -> Result<u16, String>,
    ) -> Result<(), String> {
        if self.owns_port && self.server_port == 0 {
            self.server_port = allocate()?;
        }
        let mut attempt = 1;
        loop {
            match self.start_server_once().await {
                Ok(()) => return Ok(()),
                Err(StartFailure::PortConflict(error))
                    if self.owns_port && attempt < MAX_PORT_ATTEMPTS =>
                {
                    warn!(
                        attempt,
                        max_attempts = MAX_PORT_ATTEMPTS,
                        port = self.server_port,
                        %error,
                        "CDP port lost before obscura serve bound it; retrying on a fresh port"
                    );
                    self.server_port = allocate()?;
                    attempt += 1;
                }
                Err(failure) => return Err(failure.into_message()),
            }
        }
    }

    /// One attempt at [`start_server`](Self::start_server) on the current port.
    async fn start_server_once(&mut self) -> Result<(), StartFailure> {
        self.verified_version = None;
        // A port this bridge allocated for itself (`with_ephemeral_port`) is its
        // alone, so anything already listening on it is foreign: refuse, before
        // spawning, rather than attach to a server we do not own.
        //
        // Deliberately NOT applied to the default or a `with_port` port: a fixed
        // port is shared by whoever names it, and refusing there would make a
        // second bridge on it fail outright. Production no longer uses one
        // (#383: every audit, the MCP servers and the CLI each own an ephemeral
        // port), so the shared semantics only remain for explicit callers.
        if self.owns_port && Self::port_is_taken(self.server_port) {
            return Err(StartFailure::PortConflict(format!(
                "port {} is already in use: refusing to attach to a CDP server this bridge \
                 does not own",
                self.server_port
            )));
        }

        let version = self.binary_version().await.map_err(|error| {
            format!(
                "obscura substrate unavailable at '{}': {error}",
                self.binary_path
            )
        })?;
        // Compare the `name`/`version` tokens exactly (not a substring match):
        // a binary reporting e.g. "obscura 0.2.40" must not pass as a match
        // for the pinned "obscura 0.2.4" just because it shares the prefix.
        let identity = version
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .join(" ");
        if identity != OBSCURA_PINNED_VERSION {
            return Err(StartFailure::Fatal(format!(
                "obscura version mismatch: got '{version}', want '{OBSCURA_PINNED_VERSION}' (binary: {})",
                self.binary_path
            )));
        }
        info!(%version, "obscura substrate verified");

        // One worker per CPU by default (docs.obscura.sh run-in-production-at-scale),
        // overridable for deploys that want to under/over-subscribe. That figure
        // is the budget for the whole process, not for each server: every
        // bridge on its own port starts its own server, and overlapping batches
        // must not multiply it. A server started while others run gets what is
        // left of it, with at most half reserved per bridge. If all shares are
        // occupied, wait briefly for a bridge to stop rather than failing at once.
        let cpu_count = std::thread::available_parallelism().map_or(1, |n| n.get());
        let budget = resolve_workers(std::env::var("OBSCURA_WORKERS").ok().as_deref(), cpu_count);
        let started_waiting = std::time::Instant::now();
        let lease = loop {
            if let Some(lease) = WorkerLease::acquire(&WORKERS_IN_USE, budget) {
                break lease;
            }
            if started_waiting.elapsed() >= WORKER_BUDGET_WAIT {
                return Err(StartFailure::Fatal(format!(
                    "obscura worker budget exhausted ({budget} workers) after waiting {} seconds",
                    WORKER_BUDGET_WAIT.as_secs()
                )));
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        };
        let workers = lease.workers;

        // Silenced by default (`--quiet` + null stdio) defeated RUST_LOG/verbose
        // entirely — OBSCURA_VERBOSE=1 opts into both actually being visible.
        let verbose = is_verbose_requested(std::env::var("OBSCURA_VERBOSE").ok().as_deref());

        info!(
            port = self.server_port,
            workers, verbose, "Starting Obscura CDP server"
        );

        let mut cmd = Command::new(&self.binary_path);
        cmd.arg("serve")
            .arg("--port")
            .arg(self.server_port.to_string())
            .arg("--workers")
            .arg(workers.to_string());

        if !verbose {
            cmd.arg("--quiet");
        }

        // Opt-in V8 heap sizing passthrough (e.g. "--max-old-space-size=4096"),
        // left unset by default rather than guessing a heap size for every
        // deploy's memory budget.
        if let Ok(v8_flags) = std::env::var("OBSCURA_V8_FLAGS") {
            if !v8_flags.trim().is_empty() {
                cmd.arg("--v8-flags").arg(v8_flags);
            }
        }

        cmd.stdout(if verbose {
            Stdio::inherit()
        } else {
            Stdio::null()
        })
        .stderr(if verbose {
            Stdio::inherit()
        } else {
            Stdio::null()
        });

        // `obscura serve --workers N` forks N worker processes. Put the whole
        // tree in its own process group so `Drop` can stop every worker; killing
        // only the parent (SIGKILL) leaves the workers running as orphans that
        // keep their ports bound.
        #[cfg(unix)]
        cmd.process_group(0);

        let child = cmd
            .spawn()
            .map_err(|e| format!("Failed to start obscura serve: {e}"))?;
        self.server_process_group = child.id();

        *self
            .server_process
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(child);
        self.worker_lease = Some(lease);

        // Every failure from here on leaves a spawned child behind. Stop it, so a
        // caller that retries on this bridge is not refused by its own leftover
        // server (the port is still held) and no orphan outlives the error.
        let ready = self.await_server_ready(&version, workers).await;
        if ready.is_err() {
            self.stop_server().await;
        } else {
            self.verified_version = Some(identity);
        }
        ready
    }

    /// Poll the spawned server until it answers, then open the CDP session pool
    /// sized to the `workers` the server was started with.
    async fn await_server_ready(
        &mut self,
        version: &str,
        workers: usize,
    ) -> Result<(), StartFailure> {
        // Bound every probe: a listener that accepts the connection but never
        // sends headers would otherwise stall `send()` forever, and the 50-try
        // deadline below would never be reached.
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(READINESS_PROBE_TIMEOUT_MS))
            .build()
            .map_err(|e| format!("failed to build the readiness client: {e}"))?;
        let url = format!("http://127.0.0.1:{}/json/version", self.server_port);

        // Wait for server to be ready
        for i in 0..50 {
            if self.owns_port {
                // The port is ours alone: a child that has already exited lost
                // the bind, so whatever answers there is not our server.
                if let Some(status) = self.child_exit_status()? {
                    return Err(StartFailure::PortConflict(
                        self.exited_during_startup(status),
                    ));
                }
            }
            if let Ok(resp) = client.get(&url).send().await {
                if resp.status().is_success() {
                    if self.owns_port {
                        // A child that lost the bind exits within milliseconds, but
                        // not before the first probe can land on the foreign server.
                        // Let it settle, then confirm it is still the one running.
                        tokio::time::sleep(Duration::from_millis(OWNERSHIP_SETTLE_MS)).await;
                        if let Some(status) = self.child_exit_status()? {
                            return Err(StartFailure::PortConflict(format!(
                                "a CDP server answered on port {} but {}: the answer came from a \
                                 server this bridge does not own",
                                self.server_port,
                                self.exited_during_startup(status)
                            )));
                        }
                    }
                    info!(attempt = i, %version, "Obscura CDP server ready");

                    // Initialize CDP session pool
                    let ws_url = self.get_browser_ws_url().await?;
                    let pool = Arc::new(CdpSessionPool::new(ws_url, workers).await?);
                    self.cdp_pool = Some(pool);

                    return Ok(());
                }
            }
            // A server that died on startup will never answer: report its exit
            // status now instead of spending the whole budget on a dead child
            // and then blaming a timeout.
            if let Some(status) = self.child_exit_status()? {
                return Err(StartFailure::Fatal(self.exited_during_startup(status)));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        Err(StartFailure::Fatal(format!(
            "Obscura CDP server failed to start within 5s (port {})",
            self.server_port
        )))
    }

    /// Exit status of the spawned child, when it has already exited. A failing
    /// `try_wait` is reported as such rather than read as « still running »,
    /// which would turn an OS-level error into a generic startup timeout.
    /// Scoped so the (!Send) mutex guard never crosses an await.
    fn child_exit_status(&self) -> Result<Option<std::process::ExitStatus>, String> {
        let mut guard = self.server_process.lock().unwrap();
        match guard.as_mut() {
            Some(child) => child.try_wait().map_err(|error| {
                format!(
                    "failed to poll obscura serve during startup (port {}): {error}",
                    self.server_port
                )
            }),
            None => Ok(None),
        }
    }

    /// Whether the server process owned by this bridge is still running.
    ///
    /// # Errors
    /// Returns an error if the operating system cannot report the child status.
    pub fn server_is_running(&self) -> Result<bool, String> {
        let mut guard = self
            .server_process
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match guard.as_mut() {
            Some(child) => child
                .try_wait()
                .map(|status| status.is_none())
                .map_err(|error| format!("failed to poll obscura serve: {error}")),
            None => Ok(false),
        }
    }

    fn exited_during_startup(&self, status: std::process::ExitStatus) -> String {
        format!(
            "obscura serve exited during startup with {status} (port {})",
            self.server_port
        )
    }

    /// Stop the background CDP server
    pub async fn stop_server(&mut self) {
        // Take the child out first so the mutex guard is dropped before the
        // await point — a `std::sync::MutexGuard` is !Send and cannot cross it.
        let child = self
            .server_process
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        #[cfg(unix)]
        if let Some(process_group) = self.server_process_group.take() {
            kill_process_group(process_group);
        }
        if let Some(mut child) = child {
            let _ = child.kill().await;
            info!("Obscura CDP server stopped");
        }
        // Its workers are gone: give their share of the budget back.
        self.worker_lease = None;
        self.cdp_pool = None;
    }

    /// Get the browser-level WebSocket URL from /json/version
    async fn get_browser_ws_url(&self) -> Result<String, String> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|e| format!("Failed to build the CDP version client: {e}"))?;
        let resp = client
            .get(format!(
                "http://127.0.0.1:{}/json/version",
                self.server_port
            ))
            .send()
            .await
            .map_err(|e| format!("Failed to get CDP version: {e}"))?;

        let version: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| format!("Failed to parse CDP version: {e}"))?;

        version["webSocketDebuggerUrl"]
            .as_str()
            .map(|s| s.to_string())
            .ok_or_else(|| "No webSocketDebuggerUrl in /json/version".to_string())
    }

    /// Return the embedded axe-core source (with CSSOM priority shim prepended).
    /// Embedded at compile time for offline audits and reproducibility.
    fn fetch_axe_source(&self) -> String {
        format!("{CSSOM_PRIORITY_SHIM}\n{EMBEDDED_AXE_CORE}")
    }

    /// Run axe-core against `url` using a pre-fetched axe-core source string.
    ///
    /// Uses the CDP session pool for connection reuse. The created CDP
    /// target is always detached/closed on every exit path (success or error).
    pub(crate) async fn run_axe_with_script(
        &self,
        url: &str,
        axe_source: &str,
    ) -> Result<String, String> {
        // Use CDP session pool if available, otherwise fall back to direct connection
        if let Some(pool) = &self.cdp_pool {
            let mut guard = pool.acquire().await?;

            // Use pooled session methods
            guard.navigate(url).await?;
            guard.wait_for_load(Duration::from_secs(30)).await?;
            let outcome = guard.run_axe_core(axe_source).await?;

            // Note: We don't clean up the target here - the session is returned to pool
            // The target will be reused for subsequent operations
            Ok(outcome)
        } else {
            // Fallback: direct connection (original behavior)
            // 1. Connect to browser-level WebSocket
            let ws_url = self.get_browser_ws_url().await?;
            let (mut ws, _) = connect_async(&ws_url)
                .await
                .map_err(|e| format!("Failed to connect to CDP WebSocket: {e}"))?;

            // 2. Create a new target and get its ID
            let target_id = {
                let resp = Self::cdp_send(
                    &mut ws,
                    "Target.createTarget",
                    serde_json::json!({
                        "url": url,
                    }),
                )
                .await?;
                resp.get("targetId")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "No targetId in createTarget response".to_string())?
                    .to_string()
            };

            // 3. Attach to the target and get session ID
            let session_id = {
                let resp = Self::cdp_send(
                    &mut ws,
                    "Target.attachToTarget",
                    serde_json::json!({
                        "targetId": target_id,
                        "flatten": true,
                    }),
                )
                .await?;
                resp.get("sessionId")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "No sessionId in attachToTarget response".to_string())?
                    .to_string()
            };

            // 4. Run the actual evaluation, then always clean up the target.
            let outcome = self.run_axe_core(&mut ws, &session_id, axe_source).await;

            let cleanup = Self::cleanup_target(&mut ws, &session_id, &target_id).await;
            match (outcome, cleanup) {
                (Ok(value), Ok(())) => Ok(value),
                (Ok(_), Err(error)) => Err(error),
                (Err(error), _) => Err(error),
            }
        }
    }

    /// Evaluate JavaScript in the page using CDP Runtime.evaluate
    pub async fn eval_js(&self, expression: &str) -> Result<serde_json::Value, String> {
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|e| format!("WebSocket connect failed: {e}"))?;

        // Create a target
        let target_resp = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": "about:blank"}),
        )
        .await?;
        let target_id = target_resp
            .get("targetId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No targetId in createTarget response".to_string())?
            .to_string();

        // Attach to the target
        let session_resp = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await?;
        let session_id = session_resp
            .get("sessionId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No sessionId in attachToTarget response".to_string())?
            .to_string();

        // Evaluate the expression
        let result = Self::cdp_send_session(
            &mut ws,
            &session_id,
            "Runtime.evaluate",
            serde_json::json!({"expression": expression, "returnByValue": true}),
        )
        .await?;

        // Cleanup
        let _ = Self::cleanup_target(&mut ws, &session_id, &target_id).await;

        Ok(result)
    }

    /// Load `url` with `init_script` installed *before* any page script, let the page
    /// run undisturbed for `observe`, then return the value of `read_expression`
    /// (evaluated by value) — the primitive behind probes that must watch what a page
    /// does on its own, such as scripted redirects (RGAA 13.1, spec
    /// `criteria-coverage-expansion` §7.1).
    ///
    /// Uses `Page.addScriptToEvaluateOnNewDocument`, verified on Obscura 0.2.4: the
    /// script runs before the page's own scripts. No interaction is sent, so whatever
    /// the page does within the window happened without user action.
    ///
    /// # Errors
    /// Returns an error when the CDP session cannot be set up, the page does not load
    /// within 15 s, or `read_expression` cannot be evaluated.
    pub async fn observe_with_init_script(
        &self,
        url: &str,
        init_script: &str,
        observe: Duration,
        read_expression: &str,
    ) -> Result<serde_json::Value, String> {
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|e| format!("WebSocket connect failed: {e}"))?;

        let target_resp = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": "about:blank"}),
        )
        .await?;
        let target_id = target_resp
            .get("targetId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No targetId in createTarget response".to_string())?
            .to_string();
        let session_resp = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await?;
        let session_id = session_resp
            .get("sessionId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No sessionId in attachToTarget response".to_string())?
            .to_string();

        let outcome = async {
            Self::cdp_send_session(&mut ws, &session_id, "Page.enable", serde_json::json!({}))
                .await?;
            Self::cdp_send_session(
                &mut ws,
                &session_id,
                "Page.addScriptToEvaluateOnNewDocument",
                serde_json::json!({"source": init_script}),
            )
            .await?;
            Self::cdp_send_session(
                &mut ws,
                &session_id,
                "Page.navigate",
                serde_json::json!({"url": url}),
            )
            .await?;
            Self::wait_for_load(&mut ws, &session_id, Duration::from_secs(15)).await?;
            tokio::time::sleep(observe).await;
            Self::cdp_send_session(
                &mut ws,
                &session_id,
                "Runtime.evaluate",
                serde_json::json!({"expression": read_expression, "returnByValue": true}),
            )
            .await
        }
        .await;

        if let Err(error) = Self::cleanup_target(&mut ws, &session_id, &target_id).await {
            warn!(%error, target_id, "CDP target cleanup failed");
        }
        outcome
    }

    /// Navigate to a URL using CDP Page.navigate
    pub async fn navigate(&self, url: &str) -> Result<(), String> {
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|e| format!("WebSocket connect failed: {e}"))?;

        // Create a target
        let target_resp = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": url}),
        )
        .await?;
        let target_id = target_resp
            .get("targetId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No targetId in createTarget response".to_string())?
            .to_string();

        // Attach to the target
        let session_resp = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await?;
        let session_id = session_resp
            .get("sessionId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No sessionId in attachToTarget response".to_string())?
            .to_string();

        // Wait for page load
        Self::wait_for_load(&mut ws, &session_id, Duration::from_secs(15)).await?;

        // Cleanup
        let cleanup = Self::cleanup_target(&mut ws, &session_id, &target_id).await;
        match cleanup {
            Ok(()) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Click an element using CDP Runtime.evaluate
    pub async fn click_element(&self, url: &str, selector: &str) -> Result<(), String> {
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|e| format!("WebSocket connect failed: {e}"))?;

        // Create a target with the URL
        let target_resp = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": url}),
        )
        .await?;
        let target_id = target_resp
            .get("targetId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No targetId in createTarget response".to_string())?
            .to_string();

        // Attach to the target
        let session_resp = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await?;
        let session_id = session_resp
            .get("sessionId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No sessionId in attachToTarget response".to_string())?
            .to_string();

        // Wait for page load
        Self::wait_for_load(&mut ws, &session_id, Duration::from_secs(15)).await?;

        // Click the element
        let click_script = format!(
            "document.querySelector('{}')?.click()",
            escape_js_string(selector)
        );
        let result = Self::cdp_send_session(
            &mut ws,
            &session_id,
            "Runtime.evaluate",
            serde_json::json!({"expression": click_script, "returnByValue": true}),
        )
        .await?;

        if result.get("exceptionDetails").is_some() {
            // Cleanup before returning error
            let _ = Self::cleanup_target(&mut ws, &session_id, &target_id).await;
            return Err(format!("click failed for selector '{selector}'"));
        }

        // Cleanup
        let _ = Self::cleanup_target(&mut ws, &session_id, &target_id).await;

        Ok(())
    }

    /// Take a screenshot of the given URL using CDP Page.captureScreenshot.
    pub async fn screenshot(&self, url: &str) -> Result<String, String> {
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|e| format!("WebSocket connect failed: {e}"))?;

        // Create a target with the specified URL
        let target_resp = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": url}),
        )
        .await?;
        let target_id = target_resp
            .get("targetId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No targetId in createTarget response".to_string())?
            .to_string();

        // Attach to the target
        let session_resp = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await?;
        let session_id = session_resp
            .get("sessionId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No sessionId in attachToTarget response".to_string())?
            .to_string();

        // Capture screenshot, then always clean up
        let outcome = Self::cdp_send_session(
            &mut ws,
            &session_id,
            "Page.captureScreenshot",
            serde_json::json!({"format": "png"}),
        )
        .await;

        let cleanup = Self::cleanup_target(&mut ws, &session_id, &target_id).await;
        match (outcome, cleanup) {
            (Ok(result), Ok(())) => result
                .get("data")
                .and_then(|d| d.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| "No screenshot data in response".to_string()),
            (Ok(_), Err(error)) => Err(error),
            (Err(error), _) => Err(error),
        }
    }

    /// Take a screenshot of the given URL with dimensions using CDP Page.captureScreenshot and Page.getLayoutMetrics.
    pub async fn screenshot_with_dimensions(
        &self,
        url: &str,
    ) -> Result<(String, u32, u32), String> {
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|e| format!("WebSocket connect failed: {e}"))?;

        // Create a target with the specified URL
        let target_resp = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": url}),
        )
        .await?;
        let target_id = target_resp
            .get("targetId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No targetId in createTarget response".to_string())?
            .to_string();

        // Attach to the target
        let session_resp = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await?;
        let session_id = session_resp
            .get("sessionId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No sessionId in attachToTarget response".to_string())?
            .to_string();

        // Get layout metrics for dimensions
        let metrics = Self::cdp_send_session(
            &mut ws,
            &session_id,
            "Page.getLayoutMetrics",
            serde_json::json!({}),
        )
        .await?;

        let width = metrics
            .get("layoutViewport")
            .and_then(|v| v.get("pageWidth"))
            .and_then(|v| v.as_f64())
            .map(|v| v as u32)
            .unwrap_or(1920);

        let height = metrics
            .get("layoutViewport")
            .and_then(|v| v.get("pageHeight"))
            .and_then(|v| v.as_f64())
            .map(|v| v as u32)
            .unwrap_or(1080);

        // Capture screenshot, then always clean up
        let outcome = Self::cdp_send_session(
            &mut ws,
            &session_id,
            "Page.captureScreenshot",
            serde_json::json!({"format": "png"}),
        )
        .await;

        let cleanup = Self::cleanup_target(&mut ws, &session_id, &target_id).await;
        match (outcome, cleanup) {
            (Ok(result), Ok(())) => {
                let data = result
                    .get("data")
                    .and_then(|d| d.as_str())
                    .map(|s| s.to_string())
                    .ok_or_else(|| "No screenshot data in response".to_string())?;
                Ok((data, width, height))
            }
            (Ok(_), Err(error)) => Err(error),
            (Err(error), _) => Err(error),
        }
    }

    /// Get the accessibility tree using CDP Accessibility API
    pub async fn get_accessibility_tree(&self, url: &str) -> Result<serde_json::Value, String> {
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|e| format!("WebSocket connect failed: {e}"))?;

        // Create a target with the URL
        let target_resp = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": url}),
        )
        .await?;
        let target_id = target_resp
            .get("targetId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No targetId in createTarget response".to_string())?
            .to_string();

        // Attach to the target
        let session_resp = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await?;
        let session_id = session_resp
            .get("sessionId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No sessionId in attachToTarget response".to_string())?
            .to_string();

        // Enable accessibility
        Self::cdp_send_session(
            &mut ws,
            &session_id,
            "Accessibility.enable",
            serde_json::json!({}),
        )
        .await?;

        // Wait for page load
        Self::wait_for_load(&mut ws, &session_id, Duration::from_secs(15)).await?;

        // Get full accessibility tree
        let tree = Self::cdp_send_session(
            &mut ws,
            &session_id,
            "Accessibility.getFullAXTree",
            serde_json::json!({}),
        )
        .await?;

        // Cleanup
        let _ = Self::cleanup_target(&mut ws, &session_id, &target_id).await;

        Ok(tree)
    }

    /// Inner axe-core evaluation: wait for navigation, inject axe, then run it.
    async fn run_axe_core(
        &self,
        ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
        session_id: &str,
        axe_source: &str,
    ) -> Result<String, String> {
        // Wait for the page to load (lifecycle event or readyState), bounded.
        Self::wait_for_load(ws, session_id, Duration::from_secs(15)).await?;

        // 5. Inject axe-core via script source
        let inject = Self::cdp_send_session(
            ws,
            session_id,
            "Runtime.evaluate",
            serde_json::json!({
                "expression": format!("(function() {{ {} }})()", axe_source),
            }),
        )
        .await?;

        if inject.get("exceptionDetails").is_some() {
            return Err("axe-core injection threw an exception".to_string());
        }

        // 6. Run axe.run() and capture the resolved value directly.
        let result = Self::cdp_send_session(
            ws,
            session_id,
            "Runtime.evaluate",
            serde_json::json!({
                "expression": "axe.run()",
                "awaitPromise": true,
                "returnByValue": true,
            }),
        )
        .await?;

        let axe_json = Self::validate_axe_result(&result)?;

        // #439 : même complément déterministe que dans le chemin groupé (cdp_pool) —
        // les deux chemins doivent produire exactement le même verdict.
        crate::contrast::augment_result(ws, session_id, axe_json).await
    }

    /// Validate the resolved axe.run() result and return its violations array. Any
    /// missing/exception/null/subtype result is treated as an error so a failure cannot
    /// masquerade as a clean run.
    ///
    /// `result` is the CDP `Runtime.evaluate` "result" object:
    /// `{ result: <RemoteObject>, exceptionDetails? }`.
    ///
    /// Delegates to [`crate::cdp_pool::extract_axe_violations`] rather than repeating the
    /// extraction: this path used to extract `value.violations` while the pooled path
    /// serialised the whole run object, so which one ran decided whether an audit worked
    /// at all.
    fn validate_axe_result(result: &serde_json::Value) -> Result<String, String> {
        crate::cdp_pool::extract_axe_violations(result)
    }

    /// Wait for navigation to finish by observing `Page.loadEventFired` /
    /// `Page.lifecycleEvent` (name == "load") OR polling `document.readyState`
    /// until "complete". Returns once either is observed, or Err on timeout.
    async fn wait_for_load(
        ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
        session_id: &str,
        timeout_dur: Duration,
    ) -> Result<(), String> {
        let deadline = Instant::now() + timeout_dur;
        let poll_interval = Duration::from_millis(300);
        let mut last_poll = Instant::now() - poll_interval - Duration::from_millis(1);
        let mut pending_readystate: Option<u64> = None;

        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(
                    "timed out waiting for page load (loadEventFired / readyState)".to_string(),
                );
            }

            // Issue a readyState poll when none is outstanding and the interval elapsed.
            if pending_readystate.is_none() && last_poll.elapsed() >= poll_interval {
                last_poll = Instant::now();
                let id = Self::cdp_issue(
                    ws,
                    "Runtime.evaluate",
                    serde_json::json!({
                        "expression": "document.readyState",
                        "returnByValue": true,
                    }),
                    Some(session_id),
                )
                .await?;
                pending_readystate = Some(id);
            }

            let wait = if pending_readystate.is_some() {
                remaining
            } else {
                poll_interval.min(remaining)
            };

            match tokio::time::timeout(wait, ws.next()).await {
                Ok(Some(Ok(Message::Text(text)))) => {
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                        if let Some(id) = value.get("id").and_then(|v| v.as_u64()) {
                            if pending_readystate == Some(id) {
                                pending_readystate = None;
                                let val = value
                                    .get("result")
                                    .and_then(|r| r.get("result"))
                                    .and_then(|v| v.get("value"))
                                    .and_then(|v| v.as_str());
                                if val == Some("complete") {
                                    return Ok(());
                                }
                            }
                        } else if let Some(method) = value.get("method").and_then(|m| m.as_str()) {
                            if method == "Page.loadEventFired" {
                                return Ok(());
                            }
                            if method == "Page.lifecycleEvent"
                                && value
                                    .get("params")
                                    .and_then(|p| p.get("name"))
                                    .and_then(|n| n.as_str())
                                    == Some("load")
                            {
                                return Ok(());
                            }
                        }
                    }
                }
                Ok(Some(Ok(Message::Close(_)))) => {
                    return Err("CDP WebSocket closed while waiting for page load".to_string());
                }
                Ok(Some(Err(e))) => {
                    return Err(format!(
                        "CDP WebSocket error while waiting for page load: {e}"
                    ));
                }
                Ok(None) => {
                    return Err(
                        "CDP WebSocket stream ended while waiting for page load".to_string()
                    );
                }
                Err(_) => {
                    // Timed out waiting for a message; re-check deadline and retry.
                }
                _ => {}
            }
        }
    }

    /// Run axe-core on multiple URLs concurrently using CDP workers.
    ///
    /// Uses the CDP session pool for connection reuse. Fetches axe-core once,
    /// then bounds concurrent evaluations with a semaphore.
    pub async fn run_axe_batch(
        self: std::sync::Arc<Self>,
        urls: Vec<String>,
        concurrency: usize,
    ) -> Result<HashMap<String, String>, String> {
        if urls.is_empty() {
            return Ok(HashMap::new());
        }

        let concurrency = std::cmp::max(1, concurrency);

        info!(
            urls = urls.len(),
            concurrency, "Running batch axe-core audit via CDP (pooled)"
        );

        // Fetch axe-core once for the whole batch (embedded, synchronous).
        let axe_source = self.fetch_axe_source();
        let url_count = urls.len();
        let mut audits = futures_util::stream::iter(urls.into_iter().map(|url| {
            let axe = axe_source.clone();
            let this = self.clone();
            async move {
                let result = this.run_axe_with_script(&url, &axe).await;
                (url, result)
            }
        }))
        .buffer_unordered(concurrency);

        let mut results = HashMap::with_capacity(url_count);
        while let Some((url, result)) = audits.next().await {
            match result {
                Ok(violations) => {
                    results.insert(url, violations);
                }
                Err(e) => {
                    warn!(url = %url, error = %e, "axe-core failed");
                }
            }
        }

        Ok(results)
    }

    /// Run gap-fix snippets on multiple URLs concurrently via the CLI `scrape` command.
    ///
    /// All URLs are passed to a single `obscura scrape` invocation (scrape accepts
    /// multiple positional URLs). The single JSON object returned is parsed into a
    /// per-URL map; a non-conforming payload is an error (entries are never dropped silently).
    pub async fn run_gap_fix_batch(
        binary_path: String,
        urls: Vec<String>,
        snippets: HashMap<String, String>,
        concurrency: usize,
    ) -> Result<HashMap<String, HashMap<String, serde_json::Value>>, String> {
        let script = Self::build_gap_fix_script(&snippets);

        info!(
            urls = urls.len(),
            snippets = snippets.len(),
            concurrency,
            "Running batch gap-fix via CLI"
        );

        let output = timeout(Duration::from_secs(300), async move {
            Command::new(&binary_path)
                .arg("scrape")
                .args(urls.iter())
                .arg("--eval")
                .arg(&script)
                .arg("--concurrency")
                .arg(concurrency.to_string())
                .arg("--format")
                .arg("json")
                .arg("--timeout")
                .arg("60")
                .arg("--quiet")
                .kill_on_drop(true)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .await
                .map_err(|e| format!("Failed to spawn obscura scrape: {e}"))
        })
        .await
        .map_err(|_| "obscura scrape timed out after 300s".to_string())??;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            warn!(stderr = %stderr, "obscura scrape gap-fix failed");
            return Err(format!("obscura scrape gap-fix failed: {stderr}"));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let parsed = Self::parse_scrape_results(&stdout)?;

        let mut all_results = HashMap::new();
        for (url, value) in parsed {
            let map = serde_json::from_value::<HashMap<String, serde_json::Value>>(value)
                .map_err(|e| format!("failed to parse gap-fix eval for {url}: {e}"))?;
            all_results.insert(url, map);
        }

        Ok(all_results)
    }

    /// Extract page context for multiple URLs concurrently using CLI scrape.
    ///
    /// All URLs are passed to a single `obscura scrape` invocation and the result
    /// is parsed into a per-URL map (entries are never dropped silently).
    pub async fn extract_page_context_batch(
        binary_path: String,
        urls: Vec<String>,
        concurrency: usize,
    ) -> Result<HashMap<String, serde_json::Value>, String> {
        Self::extract_page_context_batch_with_targets(
            binary_path,
            urls,
            concurrency,
            HashMap::new(),
        )
        .await
    }

    /// Extract page context and resolve axe targets against their transverse ancestors.
    pub async fn extract_page_context_batch_with_targets(
        binary_path: String,
        urls: Vec<String>,
        concurrency: usize,
        targets: HashMap<String, Vec<(String, String)>>,
    ) -> Result<HashMap<String, serde_json::Value>, String> {
        let script = if targets.is_empty() {
            Self::build_page_context_script().to_string()
        } else {
            Self::build_page_context_script_with_targets(&targets)?
        };

        info!(
            urls = urls.len(),
            concurrency, "Running batch page context extraction via CLI"
        );

        let output = timeout(Duration::from_secs(300), async move {
            Command::new(&binary_path)
                .arg("scrape")
                .args(urls.iter())
                .arg("--eval")
                .arg(script)
                .arg("--concurrency")
                .arg(concurrency.to_string())
                .arg("--format")
                .arg("json")
                .arg("--timeout")
                .arg("60")
                .arg("--quiet")
                .kill_on_drop(true)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .await
                .map_err(|e| format!("Failed to spawn obscura scrape: {e}"))
        })
        .await
        .map_err(|_| "obscura scrape timed out after 300s".to_string())??;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            warn!(stderr = %stderr, "obscura scrape page context failed");
            return Err(format!("obscura scrape page context failed: {stderr}"));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        Self::parse_scrape_results(&stdout)
    }

    /// Captures one live page for a P-00 analysis plugin in one browser target.
    pub async fn capture_analysis_page(
        &self,
        url: &str,
    ) -> Result<AnalysisPageCapture, ObscuraError> {
        AnalyzeRequest {
            url: url.to_owned(),
            config: AnalyzeConfig::default(),
        }
        .validate_supported()?;

        let ws_url = self
            .get_browser_ws_url()
            .await
            .map_err(ObscuraError::CdpTransport)?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|error| ObscuraError::CdpTransport(error.to_string()))?;
        let target = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": url}),
        )
        .await
        .map_err(ObscuraError::CdpTransport)?;
        let target_id = target
            .get("targetId")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| ObscuraError::CdpTransport("missing targetId".into()))?
            .to_owned();
        let session = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await
        .map_err(ObscuraError::CdpTransport)?;
        let session_id = session
            .get("sessionId")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| ObscuraError::CdpTransport("missing sessionId".into()))?
            .to_owned();

        let captured = async {
            Self::wait_for_load(&mut ws, &session_id, Duration::from_secs(15))
                .await
                .map_err(ObscuraError::Navigation)?;
            let cdp_snapshot = Self::cdp_send_session(
                &mut ws,
                &session_id,
                "DOMSnapshot.captureSnapshot",
                serde_json::json!({
                    "computedStyles": ["color", "backgroundColor", "fontSize", "fontWeight", "display", "visibility", "opacity", "position", "zIndex", "textDecoration", "cursor", "borderColor"],
                    "includeDOMRects": true,
                    "includePaintOrder": true
                }),
            )
            .await
            .map_err(ObscuraError::CdpTransport)?;
            let snapshot = Self::cdp_send_session(
                &mut ws,
                &session_id,
                "Runtime.evaluate",
                serde_json::json!({
                    "expression": Self::build_page_context_script(),
                    "returnByValue": true
                }),
            )
            .await
            .map_err(ObscuraError::CdpTransport)?;
            if let Some(error) = snapshot.get("exceptionDetails") {
                return Err(ObscuraError::Evaluation(error.to_string()));
            }
            let snapshot = snapshot
                .get("result")
                .and_then(|result| result.get("value"))
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| ObscuraError::Evaluation("DOM capture returned no value".into()))?;
            let snapshot: serde_json::Value = serde_json::from_str(snapshot)
                .map_err(|error| ObscuraError::Json(error.to_string()))?;
            let mut snapshot = snapshot;
            snapshot["cdp_snapshot"] = cdp_snapshot;

            Self::cdp_send_session(
                &mut ws,
                &session_id,
                "Accessibility.enable",
                serde_json::json!({}),
            )
            .await
            .map_err(ObscuraError::CdpTransport)?;
            let ax = Self::cdp_send_session(
                &mut ws,
                &session_id,
                "Accessibility.getFullAXTree",
                serde_json::json!({}),
            )
            .await
            .map_err(ObscuraError::CdpTransport)?;
            let nodes = ax
                .get("nodes")
                .and_then(serde_json::Value::as_array)
                .ok_or_else(|| ObscuraError::Json("AX tree has no nodes".into()))?;
            let ax_tree = rgaa_analysis::AxTree {
                nodes: nodes
                    .iter()
                    .map(|node| rgaa_analysis::AxNode {
                        role: node
                            .pointer("/role/value")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        name: node
                            .pointer("/name/value")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                    })
                    .collect(),
            };

            let metrics = Self::cdp_send_session(
                &mut ws,
                &session_id,
                "Page.getLayoutMetrics",
                serde_json::json!({}),
            )
            .await
            .map_err(ObscuraError::CdpTransport)?;
            let content = metrics
                .get("cssContentSize")
                .ok_or_else(|| ObscuraError::Evidence("page content bounds unavailable".into()))?;
            let width = content
                .get("width")
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0);
            let height = content
                .get("height")
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0);
            if width <= 0.0 || height <= 0.0 {
                return Err(ObscuraError::Evidence("page content has no area".into()));
            }
            let screenshot = Self::cdp_send_session(
                &mut ws,
                &session_id,
                "Page.captureScreenshot",
                serde_json::json!({
                    "format": "png",
                    "captureBeyondViewport": true,
                    "clip": {"x": 0, "y": 0, "width": width, "height": height, "scale": 1}
                }),
            )
            .await
            .map_err(ObscuraError::CdpTransport)?;
            let encoded = screenshot
                .get("data")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| ObscuraError::Evidence("screenshot data unavailable".into()))?;
            let png = base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .map_err(|error| {
                    ObscuraError::Evidence(format!("invalid screenshot data: {error}"))
                })?;
            let rgba = image::load_from_memory(&png)
                .map_err(|error| {
                    ObscuraError::Evidence(format!("invalid screenshot image: {error}"))
                })?
                .to_rgba8();
            let (width, height) = rgba.dimensions();
            let dpr = snapshot
                .get("dpr")
                .and_then(serde_json::Value::as_f64)
                .filter(|value| *value > 0.0)
                .unwrap_or(1.0) as f32;
            let network = self
                .capture_network_with_cookies(url, Some(&public_capture_host))
                .await
                .map_err(ObscuraError::Evidence)?;

            Ok(AnalysisPageCapture {
                dom_snapshot: rgaa_analysis::DomSnapshot::new(snapshot.to_string()),
                ax_tree,
                screenshot: rgaa_analysis::RgbaImage {
                    width,
                    height,
                    pixels: rgba.into_raw(),
                },
                dpr,
                lang_declared: snapshot
                    .get("lang")
                    .and_then(serde_json::Value::as_str)
                    .filter(|lang| !lang.is_empty())
                    .map(str::to_owned),
                network,
            })
        }
        .await;

        let cleanup = Self::cleanup_target(&mut ws, &session_id, &target_id).await;
        match (captured, cleanup) {
            (Ok(capture), Ok(())) => Ok(capture),
            (Ok(_), Err(error)) => Err(ObscuraError::CdpTransport(error)),
            (Err(error), _) => Err(error),
        }
    }

    /// Parse the real Obscura `scrape` output: a single JSON object containing a
    /// `results` array, where each element has a `url` and an `eval` (string) field.
    /// Returns an error if the payload is not in this shape.
    fn parse_scrape_results(stdout: &str) -> Result<HashMap<String, serde_json::Value>, String> {
        let value: serde_json::Value = serde_json::from_str(stdout)
            .map_err(|e| format!("failed to parse obscura scrape output: {e}"))?;

        let results = value
            .get("results")
            .and_then(|r| r.as_array())
            .ok_or_else(|| "obscura scrape output missing 'results' array".to_string())?;

        let mut map = HashMap::new();
        for entry in results {
            let url = entry
                .get("url")
                .and_then(|u| u.as_str())
                .ok_or_else(|| "scrape result entry missing 'url'".to_string())?;
            let eval = entry
                .get("eval")
                .and_then(|e| e.as_str())
                .ok_or_else(|| format!("scrape result entry for '{url}' missing 'eval'"))?;
            let parsed = serde_json::from_str::<serde_json::Value>(eval)
                .map_err(|e| format!("failed to parse eval for '{url}': {e}"))?;
            map.insert(url.to_string(), parsed);
        }

        Ok(map)
    }

    // --- Script builders (sync) ---

    /// One `--eval` script running every snippet and returning a JSON object
    /// keyed by snippet id.
    ///
    /// Each snippet is an expression (typically an IIFE) whose value is
    /// captured with `return`; a snippet that returns a JSON *string* — the
    /// gap-fix snippets all end in `JSON.stringify(...)` —
    /// is parsed back into an object so callers see `{pass, details, ...}`
    /// rather than a string. Without the `return`, every snippet evaluated
    /// to `undefined` and `JSON.stringify` dropped its key, so the batch
    /// silently came back empty.
    fn build_gap_fix_script(snippets: &HashMap<String, String>) -> String {
        let snippet_decls: String = snippets
            .iter()
            .map(|(id, snippet)| {
                let var = sanitize_js_identifier(id);
                format!(
                    r#"
    const snippet_{var} = (() => {{
      try {{
        const value = {snippet};
        if (typeof value === 'string') {{
          try {{ return JSON.parse(value); }} catch (_) {{ return value; }}
        }}
        return value;
      }} catch (e) {{
        return {{ success: false, error: e.message }};
      }}
    }})();
 "#
                )
            })
            .collect();

        let object_entries: String = snippets
            .keys()
            .map(|id| {
                let var = sanitize_js_identifier(id);
                let key = escape_js_string(id);
                format!("'{key}': snippet_{var}")
            })
            .collect::<Vec<_>>()
            .join(", ");

        format!(
            r#"
  {snippet_decls}
  JSON.stringify({{{object_entries}}});
 "#
        )
    }

    fn build_page_context_script() -> &'static str {
        r#"
  (() => {
    const title = document.title;
    const lang = document.documentElement.lang;
    const normalizeAeo = value => (value || '').normalize('NFC').replace(/\s+/gu, ' ').trim();
    const aeoMain = document.querySelector('main') || document.querySelector('article');
    const aeoText = root => {
      if (!root) return '';
      const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
      const parts = [];
      while (walker.nextNode()) {
        const node = walker.currentNode;
        if (node.parentElement?.closest('script,style,noscript,template')) continue;
        parts.push(node.nodeValue || '');
      }
      return normalizeAeo(parts.join(' '));
    };
    const seoContent = {
      title: normalizeAeo(title),
      headings: Array.from(document.querySelectorAll('h1,h2,h3,h4,h5,h6'))
        .map(h => ({ level: Number(h.tagName[1]), text: normalizeAeo(h.textContent) })),
      main_text: aeoText(aeoMain),
      jsonld: Array.from(document.querySelectorAll('script[type]'))
        .filter(s => s.getAttribute('type').trim().toLowerCase() === 'application/ld+json')
        .map(s => s.textContent || '')
    };
    const headings = Array.from(document.querySelectorAll('h1, h2, h3, h4, h5, h6'))
      .map(h => ({ level: parseInt(h.tagName[1]), text: h.textContent.trim() }));
    // `table` and `role=table` are part of the landmark capture: the na
    // detector must see an observed table before it may close 5.1–5.8 as NA.
    const landmarks = Array.from(document.querySelectorAll('header, nav, main, aside, footer, table, [role="table"], [role="banner"], [role="navigation"], [role="main"], [role="complementary"], [role="contentinfo"]'))
      .map(el => ({ tag: el.tagName.toLowerCase(), role: el.getAttribute('role'), label: el.getAttribute('aria-label') }));
    // #429 — normalized subtree descriptions for the three transverse
    // landmarks. Only tag, role, aria-label and direct text survive: volatile
    // ids, generated classes and interaction state are excluded, so the same
    // header/menu/footer yields the same signature on every page.
    const transverseKind = el => {
      const role = (el.getAttribute('role') || '').toLowerCase();
      if (role === 'banner' || role === 'navigation' || role === 'contentinfo') return role;
      const tag = el.tagName.toLowerCase();
      if (tag === 'header') return 'banner';
      if (tag === 'nav') return 'navigation';
      if (tag === 'footer') return 'contentinfo';
      return null;
    };
    const transverseNodesCache = new WeakMap();
    const transverseNodes = el => {
      const cached = transverseNodesCache.get(el);
      if (cached) return cached;
      const nodes = Array.from(el.querySelectorAll('*')).map(n => ({
        tag: n.tagName.toLowerCase(),
        role: n.getAttribute('role') || '',
        label: n.getAttribute('aria-label') || '',
        text: Array.from(n.childNodes)
          .filter(c => c.nodeType === 3)
          .map(c => c.textContent)
          .join(' ')
      }));
      transverseNodesCache.set(el, nodes);
      return nodes;
    };
    const normalizeTransverse = value => (value || '').split(/\s+/).filter(Boolean).join(' ').toLowerCase();
    const transverseHash = nodes => {
      const canonical = nodes.map(n => [n.tag, n.role, n.label, n.text].map(normalizeTransverse).join('\t')).join('\n');
      let hash = 0xcbf29ce484222325n;
      for (const byte of new TextEncoder().encode(canonical)) {
        hash = BigInt.asUintN(64, (hash ^ BigInt(byte)) * 0x100000001b3n);
      }
      return `fnv1a64:${hash.toString(16).padStart(16, '0')}`;
    };
    const transverse_landmarks = Array.from(document.querySelectorAll('header, nav, footer, [role="banner"], [role="navigation"], [role="contentinfo"]'))
      .map(el => {
        const kind = transverseKind(el);
        if (!kind) return null;
        const nodes = transverseNodes(el);
        return { kind, nodes };
      })
      .filter(Boolean);
    const targetEntry = Object.entries(globalThis.__rgaa_transverse_targets || {}).find(([url]) => {
      try { return new URL(url).href === location.href; } catch (_) { return false; }
    });
    const transverse_targets = (targetEntry?.[1] || []).map(([id, selector]) => {
      try {
        if (typeof selector !== 'string' || selector.length > 256) return { id, landmarks: [] };
        const matches = document.querySelectorAll(selector);
        if (matches.length !== 1) return { id, landmarks: [] };
        const landmarks = [];
        for (let el = matches[0]; el; el = el.parentElement) {
          const kind = transverseKind(el);
          if (!kind) continue;
          landmarks.push({ kind, hash: transverseHash(transverseNodes(el)) });
        }
        return { id, landmarks };
      } catch (_) {
        return { id, landmarks: [] };
      }
    });
    // Les sept porteurs d'alternative du critere RGAA 1.3 (tests 1.3.1 a 1.3.8).
    // On lit l'ATTRIBUT alt, jamais la propriete IDL `.alt` : elle n'est pas
    // implementee sous obscura 0.2.4 (`typeof img.alt === 'undefined'`, verifie sur
    // img, area et input[type=image]), et JSON.stringify supprime les champs
    // undefined — l'alternative disparaissait donc silencieusement du contexte.
    const altOf = (el) => {
      const tag = el.tagName.toLowerCase();
      if (tag === 'svg') {
        const parts = ['title', 'desc']
          .map(sel => { const n = el.querySelector(sel); return n ? n.textContent.trim() : ''; })
          .filter(Boolean);
        const v = parts.join(' — ');
        return { alt: v || null, has_alt: parts.length > 0 };
      }
      if (tag === 'object' || tag === 'canvas') {
        const aria = el.getAttribute('aria-label');
        const fallback = (el.textContent || '').trim();
        return { alt: aria || fallback || null, has_alt: aria !== null || fallback.length > 0 };
      }
      if (tag === 'embed') {
        const aria = el.getAttribute('aria-label');
        return { alt: aria, has_alt: aria !== null };
      }
      const a = el.getAttribute('alt');
      return { alt: a, has_alt: el.hasAttribute('alt') };
    };
    const images = Array.from(document.querySelectorAll(
        'img, area, input[type="image"], object[type^="image/"], embed[type^="image/"], svg, canvas'))
      .map(el => {
        const carrier = el.tagName.toLowerCase() === 'input' ? 'input[type=image]' : el.tagName.toLowerCase();
        const { alt, has_alt } = altOf(el);
        // `is_decorative` garde exactement sa semantique d'avant la correction
        // (aucune alternative declaree). Le cas `alt=""`, marqueur decoratif reel
        // du RGAA, reste classe comme avant : le changer deplacerait des verdicts
        // en aval et releve d'un autre lot.
        return { src: el.getAttribute('src') || el.getAttribute('data') || el.src || '', carrier, alt, has_alt, is_decorative: !has_alt };
      });
    const iframes = Array.from(document.querySelectorAll('iframe'))
      .map(iframe => ({ src: iframe.src || null, title: iframe.title || null, has_title: iframe.hasAttribute('title') }));
    const media = Array.from(document.querySelectorAll('video, audio'))
      .map(m => ({ media_type: m.tagName.toLowerCase(), has_captions: false, has_transcript: false, has_controls: m.hasAttribute('controls') }));
    const links = Array.from(document.querySelectorAll('a'))
      .map(a => ({ href: a.href, text: a.textContent.trim(), has_text: a.textContent.trim().length > 0, is_empty: a.textContent.trim().length === 0 }));
    const navigation = Array.from(document.querySelectorAll('nav'))
      .map(n => n.textContent.trim());
    const regionOf = el => {
      const r = el.getBoundingClientRect();
      const y = r.top + window.scrollY;
      const x = r.left + window.scrollX;
      const vertical = y < 160 ? 'top' : (y > document.documentElement.scrollHeight - r.height - 160 ? 'bottom' : 'middle');
      const horizontal = x < 80 ? 'left' : (x + r.width > document.documentElement.clientWidth - 80 ? 'right' : 'center');
      return `${vertical}:${horizontal}`;
    };
    const navigation_systems = [
      ...Array.from(document.querySelectorAll('nav, [role="navigation"]')).map((n, i) => `navigation:${i}:${regionOf(n)}`),
      ...(Array.from(document.querySelectorAll('a[href]')).some(a => /sitemap|plan[-_ ]?(du[-_ ]?)?site/i.test(`${a.href} ${a.textContent}`)) ? ['sitemap'] : []),
      ...(document.querySelector('input[type="search"], [role="search"], form[action*="search"], form[action*="recherche"]') ? ['search'] : [])
    ];
    const navigation_positions = Array.from(document.querySelectorAll('nav, [role="navigation"]')).map(regionOf);
    const sitemap_access = Array.from(document.querySelectorAll('a[href]'))
      .filter(a => /sitemap|plan[-_ ]?(du[-_ ]?)?site/i.test(`${a.href} ${a.textContent}`))
      .map(a => `${new URL(a.href, location.href).pathname}:${regionOf(a)}:${(a.textContent || '').trim().toLowerCase()}`);
    const sitemap_urls = Array.from(new Set(Array.from(document.querySelectorAll('a[href]'))
      .filter(a => /sitemap|plan[-_ ]?(du[-_ ]?)?site/i.test(`${a.href} ${a.textContent}`))
      .map(a => a.href))).slice(0, 500);
    const search_access = Array.from(document.querySelectorAll('input[type="search"], [role="search"], form[action*="search"], form[action*="recherche"]'))
      .map(el => {
        const form = el.closest('form');
        const action = form ? new URL(form.action || location.href, location.href).pathname : '';
        return `${action}:${regionOf(el)}:${(el.getAttribute('aria-label') || el.getAttribute('name') || el.getAttribute('placeholder') || 'search').trim().toLowerCase()}`;
      });
    const forms = Array.from(document.querySelectorAll('form'))
      .map(form => ({
        id: form.id || null,
        has_labels: Array.from(form.querySelectorAll('label')).length > 0,
        has_submit: form.querySelector('button[type="submit"], input[type="submit"]') !== null,
        inputs: Array.from(form.querySelectorAll('input, select, textarea')).map(el => ({
          input_type: el.type || el.tagName.toLowerCase(),
          has_label: el.id ? form.querySelector(`label[for="${el.id}"]`) !== null : false,
          aria_label: el.getAttribute('aria-label'),
          placeholder: el.placeholder || null
        }))
      }));
    const selectorOf = el => {
      const parts = [];
      while (el && el.tagName) {
        const tag = el.tagName.toLowerCase();
        if (el.id) { parts.unshift(tag + '#' + el.id); break; }
        let index = 1, sibling = el.previousElementSibling;
        while (sibling) { if (sibling.tagName === el.tagName) index++; sibling = sibling.previousElementSibling; }
        parts.unshift(tag + ':nth-of-type(' + index + ')');
        el = el.parentElement;
      }
      return parts.join(' > ');
    };
    const elements = Array.from(document.querySelectorAll('html, html *'));
    const ids = new Map(elements.map((el, i) => [el, String(i)]));
    const nodes = elements.map((el, i) => {
      const s = getComputedStyle(el), r = el.getBoundingClientRect();
      const parent = el.parentElement, ps = parent ? getComputedStyle(parent) : s;
      const attrs = Object.fromEntries(Array.from(el.attributes).map(a => [a.name, a.value]));
      const text = (el.innerText || el.textContent || '').trim().slice(0, 5000);
      return {
        id: String(i), tag: el.tagName.toLowerCase(), parent: ids.get(parent) || null,
        lang: el.getAttribute('lang'), text, alt: el.getAttribute('alt'), title: el.getAttribute('title'),
        selector: selectorOf(el), target: selectorOf(el), xpath: selectorOf(el), attrs,
        bbox: { x: r.x, y: r.y, width: r.width, height: r.height },
        fontSize: s.fontSize, fontWeight: s.fontWeight, backgroundColor: s.backgroundColor,
        color: s.color, display: s.display, position: s.position, visibility: s.visibility,
        cursor: s.cursor, order: Number.parseInt(s.order, 10) || 0, gridArea: s.gridArea,
        role: el.getAttribute('role'), ariaLabel: el.getAttribute('aria-label'),
        ariaLive: el.getAttribute('aria-live'), ariaExpanded: el.getAttribute('aria-expanded') === 'true',
        ariaPressed: el.getAttribute('aria-pressed') === 'true', ariaChecked: el.getAttribute('aria-checked') === 'true',
        ariaLevel: Number.parseInt(el.getAttribute('aria-level') || '', 10) || null,
        scope: el.getAttribute('scope'), focusable: el.tabIndex >= 0,
        handlers: ['click', 'keydown', 'keyup', 'change'].filter(name => typeof el['on' + name] === 'function'),
        styles: { color: s.color, backgroundColor: s.backgroundColor, fontSize: s.fontSize, fontWeight: s.fontWeight, textDecoration: s.textDecorationLine },
        parent_styles: { color: ps.color, backgroundColor: ps.backgroundColor, fontSize: ps.fontSize, fontWeight: ps.fontWeight },
        parent_text: parent ? (parent.innerText || '').trim().slice(0, 5000) : ''
      };
    });
    const cssTexts = elements.filter(el => el !== document.documentElement && el.children.length === 0 && (el.textContent || '').trim())
      .filter(el => getComputedStyle(el).display !== 'none' && getComputedStyle(el).visibility !== 'hidden')
      .map(el => {
        const s = getComputedStyle(el), r = el.getBoundingClientRect(), layers = [], issues = [];
        let p = el;
        while (p && p.nodeType === 1) {
          const ps = getComputedStyle(p), bg = ps.backgroundColor;
          if (ps.opacity !== '1') issues.push('opacity < 1');
          if (ps.backgroundImage && ps.backgroundImage !== 'none') issues.push('background-image');
          if (bg && bg !== 'transparent' && bg !== 'rgba(0, 0, 0, 0)' && bg !== 'rgba(0,0,0,0)') layers.push(bg);
          p = p.parentElement;
        }
        return { target: selectorOf(el), xpath: selectorOf(el), bbox: { x:r.x, y:r.y, width:r.width, height:r.height },
          color:s.color, layers, issues, fontSize:s.fontSize, fontWeight:s.fontWeight,
          disabled:!!el.disabled || el.getAttribute('aria-disabled') === 'true' };
      });
    const components = elements.filter(el => /^(INPUT|BUTTON|SELECT|TEXTAREA|SVG|IMG|CANVAS)$/.test(el.tagName) || ['button','checkbox','radio','switch'].includes(el.getAttribute('role')))
      .map(el => {
        const s = getComputedStyle(el), r = el.getBoundingClientRect();
        const icon = /^(SVG|IMG|CANVAS)$/.test(el.tagName);
        return { target:selectorOf(el), xpath:selectorOf(el), bbox:{x:r.x,y:r.y,width:r.width,height:r.height},
          color:s.borderColor || s.color, kind:icon ? 'icon' : 'border', present:true, issues:[] };
      });
    const imageNodes = elements.filter(el => /^(IMG|SVG|CANVAS|AREA|OBJECT|EMBED)$/.test(el.tagName) || (el.tagName === 'INPUT' && el.type === 'image'))
      .map(el => {
        const r = el.getBoundingClientRect(), tag = el.tagName.toLowerCase();
        return { type_noeud:tag === 'input' ? 'input-image' : tag, selecteur:selectorOf(el), xpath:selectorOf(el),
          bbox:{x:r.x,y:r.y,width:r.width,height:r.height}, src:el.getAttribute('src') || el.getAttribute('data'),
          alt:el.getAttribute('alt'), nom_accessible:el.getAttribute('aria-label') || el.getAttribute('alt'),
          dans_lien:!!el.closest('a'), dans_bouton:!!el.closest('button'), dans_figure:!!el.closest('figure'),
          texte_adjacent:(el.parentElement?.innerText || '').trim().slice(0,300),
          legende:el.closest('figure')?.querySelector('figcaption')?.innerText || null,
          texte_lien:el.closest('a')?.innerText || null, captcha:/captcha/i.test((el.className || '') + ' ' + (el.src || '')),
          classes:typeof el.className === 'string' ? el.className : '' };
      });
    // Theme 5: structure of every table, never its cell content. Native
    // `<table>` has no role and is not a landmark, so without this list the
    // NA detection declared 5.1-5.8 not applicable on every page.
    const tables = Array.from(document.querySelectorAll('table, [role="table"], [role="grid"]')).map(t => {
      const rows = Array.from(t.querySelectorAll('tr, [role="row"]'));
      const cols = Math.max(0, ...rows.map(r => r.querySelectorAll('th, td, [role="cell"], [role="gridcell"], [role="columnheader"], [role="rowheader"]').length));
      const headers = Array.from(t.querySelectorAll('th, [role="columnheader"], [role="rowheader"]'));
      const cap = t.querySelector('caption');
      const labelledby = t.getAttribute('aria-labelledby');
      const label = t.getAttribute('aria-label') || (labelledby ? (document.getElementById(labelledby)?.textContent || '') : '');
      return { caption: ((cap?.textContent || label || '').trim()) || null, role: t.getAttribute('role'),
        rows: rows.length, cols, header_cells: headers.length,
        scoped_headers: headers.filter(h => h.hasAttribute('scope')).length,
        headers_attr_cells: t.querySelectorAll('td[headers], th[headers]').length,
        described: t.hasAttribute('aria-describedby') || t.hasAttribute('summary') || !!(cap && cap.querySelector('details')) };
    });
    const colorElements = nodes.map(n => ({ ...n, tag:n.tag, selecteur:n.selector }));
    const main = document.querySelector('main, [role="main"]') || document.body;
    const page = { url:location.href, titre:title, h1:document.querySelector('h1')?.innerText || '',
      contenu_principal:(main?.innerText || '').slice(0,50000),
      liens:links.map((a,i) => ({ id:String(i), intitule:a.text, nom_accessible:'', description_accessible:'',
        titre_liste:'', titre_section:'', extrait:a.text, cible:a.href, titre_cible:null })),
      cadres:[], champs:[], boutons:[], tableaux:[], formulaires:[], alternatives:[], versions:[] };
    return JSON.stringify({ title, lang, dir:document.documentElement.dir || 'ltr', dpr:window.devicePixelRatio || 1,
      headings, landmarks, tables, transverse_landmarks, images, iframes, media, links, navigation, forms,
      navigation_systems, navigation_positions, sitemap_access, search_access, nodes, seo_content:seoContent,
      texts:cssTexts, components, images_for_plugins:imageNodes, elements:colorElements,
      documents:[{nodes:colorElements}], transverse_targets, page });
  })()
  "#
    }

    fn build_page_context_script_with_targets(
        targets: &HashMap<String, Vec<(String, String)>>,
    ) -> Result<String, String> {
        let mut estimated_json_bytes = 2usize;
        for (url, entries) in targets {
            if entries.len() > MAX_TRANSVERSE_TARGETS_PER_PAGE {
                return Err(format!(
                    "too many transverse targets for one page: {} > {}",
                    entries.len(),
                    MAX_TRANSVERSE_TARGETS_PER_PAGE
                ));
            }
            estimated_json_bytes = estimated_json_bytes
                .saturating_add(url.len().saturating_mul(6))
                .saturating_add(8);
            for (id, selector) in entries {
                if selector.len() > MAX_TRANSVERSE_SELECTOR_LEN {
                    return Err(format!(
                        "transverse target selector exceeds {} bytes",
                        MAX_TRANSVERSE_SELECTOR_LEN
                    ));
                }
                estimated_json_bytes = estimated_json_bytes
                    .saturating_add(id.len().saturating_add(selector.len()).saturating_mul(6))
                    .saturating_add(8);
            }
        }
        if estimated_json_bytes > MAX_TRANSVERSE_TARGETS_JSON_BYTES {
            return Err(format!(
                "serialized transverse targets exceed {} bytes",
                MAX_TRANSVERSE_TARGETS_JSON_BYTES
            ));
        }
        let json = serde_json::to_string(targets)
            .map_err(|error| format!("failed to serialize axe targets: {error}"))?;
        if json.len() > MAX_TRANSVERSE_TARGETS_JSON_BYTES {
            return Err(format!(
                "serialized transverse targets exceed {} bytes",
                MAX_TRANSVERSE_TARGETS_JSON_BYTES
            ));
        }
        Ok(format!(
            "globalThis.__rgaa_transverse_targets={json};\n{}",
            Self::build_page_context_script()
        ))
    }

    /// Send a CDP command (browser-level, no session) and get the result
    async fn cdp_send(
        ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let id = Self::cdp_issue(ws, method, params, None).await?;
        Self::cdp_wait_response(ws, id).await
    }

    /// Send a CDP command with session ID and get the result
    async fn cdp_send_session(
        ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
        session_id: &str,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let id = Self::cdp_issue(ws, method, params, Some(session_id)).await?;
        Self::cdp_wait_response(ws, id).await
    }

    async fn cleanup_target(
        ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
        session_id: &str,
        target_id: &str,
    ) -> Result<(), String> {
        let detach = Self::cdp_send(
            ws,
            "Target.detachFromTarget",
            serde_json::json!({"sessionId": session_id}),
        )
        .await
        .map(|_| ());
        let close = Self::cdp_send(
            ws,
            "Target.closeTarget",
            serde_json::json!({"targetId": target_id}),
        )
        .await
        .map(|_| ());
        let socket = ws.close(None).await.map_err(|error| error.to_string());

        detach.and(close).and(socket)
    }

    /// Build and send a CDP message, returning the generated request id.
    async fn cdp_issue(
        ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
        method: &str,
        params: serde_json::Value,
        session_id: Option<&str>,
    ) -> Result<u64, String> {
        let id = (SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
            % 1_000_000) as u64;

        let mut msg = serde_json::json!({
            "id": id,
            "method": method,
            "params": params,
        });
        if let Some(sid) = session_id {
            msg["sessionId"] = serde_json::Value::String(sid.to_string());
        }

        ws.send(Message::Text(msg.to_string()))
            .await
            .map_err(|e| format!("CDP send failed: {e}"))?;

        Ok(id)
    }

    /// Wait for a CDP response with a matching id, skipping events
    async fn cdp_wait_response(
        ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
        expected_id: u64,
    ) -> Result<serde_json::Value, String> {
        let deadline = Instant::now() + Duration::from_secs(30);

        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(format!(
                    "CDP timeout waiting for response id={}",
                    expected_id
                ));
            }

            match tokio::time::timeout(remaining, ws.next()).await {
                Ok(Some(Ok(Message::Text(text)))) => {
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                        // Check if this is a response to our command
                        if let Some(id) = value.get("id").and_then(|v| v.as_u64()) {
                            if id == expected_id {
                                if let Some(error) = value.get("error") {
                                    return Err(format!("CDP error: {}", error));
                                }
                                return Ok(value
                                    .get("result")
                                    .cloned()
                                    .unwrap_or(serde_json::Value::Null));
                            }
                        }
                        // Otherwise it's an event, skip it
                    }
                }
                Ok(Some(Ok(Message::Close(_)))) => return Err("CDP WebSocket closed".to_string()),
                Ok(Some(Err(e))) => return Err(format!("CDP WebSocket error: {e}")),
                Ok(None) => return Err("CDP WebSocket stream ended".to_string()),
                Err(_) => {
                    return Err(format!(
                        "CDP timeout waiting for response id={}",
                        expected_id
                    ))
                }
                _ => {}
            }
        }
    }

    /// Type text into an input element using CDP Runtime.evaluate
    pub async fn type_input(&self, url: &str, selector: &str, text: &str) -> Result<(), String> {
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|e| format!("WebSocket connect failed: {e}"))?;

        let target_resp = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": url}),
        )
        .await?;
        let target_id = target_resp
            .get("targetId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No targetId in createTarget response".to_string())?
            .to_string();

        let session_resp = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await?;
        let session_id = session_resp
            .get("sessionId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No sessionId in attachToTarget response".to_string())?
            .to_string();

        Self::wait_for_load(&mut ws, &session_id, Duration::from_secs(15)).await?;

        let script = format!(
            "(() => {{ const el = document.querySelector('{}'); if (!el) throw new Error('selector not found'); el.focus(); el.value = '{}'; el.dispatchEvent(new Event('input', {{bubbles:true}})); el.dispatchEvent(new Event('change', {{bubbles:true}})); return true; }})()",
            escape_js_string(selector),
            escape_js_string(text)
        );
        let result = Self::cdp_send_session(
            &mut ws,
            &session_id,
            "Runtime.evaluate",
            serde_json::json!({"expression": script, "returnByValue": true}),
        )
        .await?;

        let _ = Self::cleanup_target(&mut ws, &session_id, &target_id).await;

        if result.get("exceptionDetails").is_some() {
            return Err(format!("type failed for selector '{selector}'"));
        }
        Ok(())
    }

    /// Press a keyboard key using CDP Input.dispatchKeyEvent
    pub async fn press_key(&self, url: &str, key: &str) -> Result<(), String> {
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|e| format!("WebSocket connect failed: {e}"))?;

        let target_resp = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": url}),
        )
        .await?;
        let target_id = target_resp
            .get("targetId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No targetId in createTarget response".to_string())?
            .to_string();

        let session_resp = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await?;
        let session_id = session_resp
            .get("sessionId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No sessionId in attachToTarget response".to_string())?
            .to_string();

        Self::wait_for_load(&mut ws, &session_id, Duration::from_secs(15)).await?;

        Self::cdp_send_session(
            &mut ws,
            &session_id,
            "Input.dispatchKeyEvent",
            serde_json::json!({"type": "keyDown", "key": key}),
        )
        .await?;
        Self::cdp_send_session(
            &mut ws,
            &session_id,
            "Input.dispatchKeyEvent",
            serde_json::json!({"type": "keyUp", "key": key}),
        )
        .await?;

        let _ = Self::cleanup_target(&mut ws, &session_id, &target_id).await;
        Ok(())
    }

    /// Get tab order of focusable elements using CDP Runtime.evaluate
    pub async fn get_tab_order(&self, url: &str) -> Result<Vec<serde_json::Value>, String> {
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|e| format!("WebSocket connect failed: {e}"))?;

        let target_resp = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": url}),
        )
        .await?;
        let target_id = target_resp
            .get("targetId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No targetId in createTarget response".to_string())?
            .to_string();

        let session_resp = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await?;
        let session_id = session_resp
            .get("sessionId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No sessionId in attachToTarget response".to_string())?
            .to_string();

        Self::wait_for_load(&mut ws, &session_id, Duration::from_secs(15)).await?;

        let result = Self::cdp_send_session(
            &mut ws,
            &session_id,
            "Runtime.evaluate",
            serde_json::json!({
                "expression": "Array.from(document.querySelectorAll('a[href], button, input:not([type=hidden]), select, textarea, [tabindex]')).filter(el => el.tabIndex >= 0 && !el.disabled).sort((a, b) => a.tabIndex - b.tabIndex).map((el, i) => ({index: i, tag: el.tagName.toLowerCase(), role: el.getAttribute('aria-role') || el.tagName.toLowerCase(), name: (el.textContent || '').trim().substring(0, 100), tabindex: el.tabIndex}))",
                "returnByValue": true
            }),
        )
        .await?;

        let _ = Self::cleanup_target(&mut ws, &session_id, &target_id).await;

        result
            .get("result")
            .and_then(|r| r.get("value"))
            .and_then(|v| v.as_array())
            .cloned()
            .ok_or_else(|| "No tab order data returned".to_string())
    }

    /// Traverse the page with a bounded sequence of real CDP Tab key events.
    /// No Enter, Space, pointer click, or form submission is dispatched.
    ///
    /// # Errors
    /// Returns an error when the browser cannot create, navigate, inspect, or
    /// clean up the temporary page target.
    pub async fn observe_keyboard(&self, url: &str) -> Result<IgtResults, String> {
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|e| format!("WebSocket connect failed: {e}"))?;

        let target = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": url}),
        )
        .await?;
        let target_id = target
            .get("targetId")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "No targetId in keyboard-probe response".to_string())?
            .to_string();
        let session = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await;
        let outcome = match session {
            Ok(session) => {
                let Some(session_id) = session.get("sessionId").and_then(serde_json::Value::as_str)
                else {
                    let cleanup = Self::cdp_send(
                        &mut ws,
                        "Target.closeTarget",
                        serde_json::json!({"targetId": target_id}),
                    )
                    .await;
                    return cleanup
                        .map(|_| ())
                        .and_then(|_| Err("No sessionId in keyboard-probe response".to_string()));
                };
                let session_id = session_id.to_string();
                let outcome = async {
                    Self::wait_for_load(&mut ws, &session_id, Duration::from_secs(15)).await?;
                    let mut config = AnalyzeConfig::default();
                    config.igt_tools.push("keyboard".into());
                    let request = AnalyzeRequest {
                        url: url.to_string(),
                        config,
                    };
                    self.run_igt_keyboard(&mut ws, &session_id, &request)
                        .await
                        .ok_or_else(|| "keyboard probe returned no observation".to_string())
                }
                .await;
                let cleanup = Self::cleanup_target(&mut ws, &session_id, &target_id).await;
                match (outcome, cleanup) {
                    (Ok(result), Ok(())) => Ok(result),
                    (Ok(_), Err(error)) => Err(error),
                    (Err(error), _) => Err(error),
                }
            }
            Err(error) => {
                let _ = Self::cdp_send(
                    &mut ws,
                    "Target.closeTarget",
                    serde_json::json!({"targetId": target_id}),
                )
                .await;
                Err(error)
            }
        };
        outcome
    }

    /// Load `url` with `hook_js` installed **before any page script runs**
    /// (`Page.addScriptToEvaluateOnNewDocument`), evaluate `read_js` (which must return a
    /// JSON string) once the page has loaded, wait `observe` without any user interaction,
    /// and evaluate it again. Returns `{"at_load": ..., "after": ...}`.
    ///
    /// Two snapshots because a script navigation discards the hooked document: the state
    /// read at load time is the only trace of the call that later navigates away, and the
    /// comparison of the two tells whether the page moved on its own.
    ///
    /// Spec `criteria-coverage-expansion` §7.2: hook-based probes (13.1 redirects, 13.2
    /// popups, 13.8 motion, 12.10-13.12 listeners) need to see calls made during load, which
    /// a post-load `scrape --eval` cannot. Capability verified on Obscura 0.2.4: the hook
    /// runs before the page's own scripts and may replace `window.open`.
    pub async fn observe_with_hook(
        &self,
        url: &str,
        hook_js: &str,
        read_js: &str,
        observe: Duration,
    ) -> Result<serde_json::Value, String> {
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|e| format!("WebSocket connect failed: {e}"))?;
        let target = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": "about:blank"}),
        )
        .await?;
        let target_id = target
            .get("targetId")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "No targetId in hook-probe response".to_string())?
            .to_string();
        let attached = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await;
        let session_id = match attached
            .as_ref()
            .ok()
            .and_then(|a| a.get("sessionId"))
            .and_then(serde_json::Value::as_str)
        {
            Some(id) => id.to_string(),
            None => {
                let _ = Self::cdp_send(
                    &mut ws,
                    "Target.closeTarget",
                    serde_json::json!({"targetId": target_id}),
                )
                .await;
                return Err(attached
                    .err()
                    .unwrap_or_else(|| "No sessionId in hook-probe response".to_string()));
            }
        };
        let outcome = async {
            for method in ["Page.enable", "Runtime.enable"] {
                Self::cdp_send_session(&mut ws, &session_id, method, serde_json::json!({})).await?;
            }
            Self::cdp_send_session(
                &mut ws,
                &session_id,
                "Page.addScriptToEvaluateOnNewDocument",
                serde_json::json!({"source": hook_js}),
            )
            .await?;
            Self::cdp_send_session(
                &mut ws,
                &session_id,
                "Page.navigate",
                serde_json::json!({"url": url}),
            )
            .await?;
            Self::wait_for_load(&mut ws, &session_id, Duration::from_secs(15)).await?;
            let at_load = Self::read_hook_snapshot(&mut ws, &session_id, read_js).await?;
            tokio::time::sleep(observe).await;
            let after = Self::read_hook_snapshot(&mut ws, &session_id, read_js).await?;
            Ok(serde_json::json!({"at_load": at_load, "after": after}))
        }
        .await;
        let cleanup = Self::cleanup_target(&mut ws, &session_id, &target_id).await;
        match (outcome, cleanup) {
            (Ok(value), _) => Ok(value),
            (Err(error), _) => Err(error),
        }
    }

    /// Load `url` with `hook_js` installed before any page script, then for each
    /// `(width, height)` apply `Emulation.setDeviceMetricsOverride` (mobile), let the layout
    /// settle and evaluate `read_js` (a JSON string). Returns one snapshot per viewport, in
    /// order. Spec §7.2 (13.9): `matchMedia` and layout follow the override on Obscura 0.2.4.
    pub async fn observe_viewports(
        &self,
        url: &str,
        hook_js: &str,
        read_js: &str,
        viewports: &[(u32, u32)],
    ) -> Result<Vec<serde_json::Value>, String> {
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|e| format!("WebSocket connect failed: {e}"))?;
        let target = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": "about:blank"}),
        )
        .await?;
        let target_id = target
            .get("targetId")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "No targetId in viewport-probe response".to_string())?
            .to_string();
        let attached = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await;
        let session_id = match attached
            .as_ref()
            .ok()
            .and_then(|a| a.get("sessionId"))
            .and_then(serde_json::Value::as_str)
        {
            Some(id) => id.to_string(),
            None => {
                let _ = Self::cdp_send(
                    &mut ws,
                    "Target.closeTarget",
                    serde_json::json!({"targetId": target_id}),
                )
                .await;
                return Err(attached
                    .err()
                    .unwrap_or_else(|| "No sessionId in viewport-probe response".to_string()));
            }
        };
        let outcome = async {
            for method in ["Page.enable", "Runtime.enable"] {
                Self::cdp_send_session(&mut ws, &session_id, method, serde_json::json!({})).await?;
            }
            Self::cdp_send_session(
                &mut ws,
                &session_id,
                "Page.addScriptToEvaluateOnNewDocument",
                serde_json::json!({"source": hook_js}),
            )
            .await?;
            Self::cdp_send_session(
                &mut ws,
                &session_id,
                "Page.navigate",
                serde_json::json!({"url": url}),
            )
            .await?;
            Self::wait_for_load(&mut ws, &session_id, Duration::from_secs(15)).await?;
            let mut snapshots = Vec::with_capacity(viewports.len());
            for (width, height) in viewports {
                Self::cdp_send_session(
                    &mut ws,
                    &session_id,
                    "Emulation.setDeviceMetricsOverride",
                    serde_json::json!({
                        "width": width,
                        "height": height,
                        "deviceScaleFactor": 1,
                        "mobile": true,
                    }),
                )
                .await?;
                tokio::time::sleep(Duration::from_millis(500)).await;
                snapshots.push(Self::read_hook_snapshot(&mut ws, &session_id, read_js).await?);
            }
            Ok(snapshots)
        }
        .await;
        let _ = Self::cleanup_target(&mut ws, &session_id, &target_id).await;
        outcome
    }

    async fn read_hook_snapshot(
        ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
        session_id: &str,
        read_js: &str,
    ) -> Result<serde_json::Value, String> {
        let evaluated = Self::cdp_send_session(
            ws,
            session_id,
            "Runtime.evaluate",
            serde_json::json!({"expression": read_js, "returnByValue": true}),
        )
        .await?;
        let text = evaluated
            .pointer("/result/value")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "hook probe read script returned no string".to_string())?;
        serde_json::from_str::<serde_json::Value>(text)
            .map_err(|e| format!("hook probe returned invalid JSON: {e}"))
    }

    async fn run_igt_keyboard(
        &self,
        ws: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
        session_id: &str,
        request: &AnalyzeRequest,
    ) -> Option<IgtResults> {
        if !request.config.igt_tools.contains(&"keyboard".to_string()) {
            return None;
        }
        let max_tabs = 50;
        let mut issues = Vec::new();
        let mut igt_elements = Vec::new();
        let mut first_focused: Option<String> = None;
        let mut previous_focused: Option<String> = None;
        let mut terminated_reason: Option<TerminationReason> = None;
        let initial_focus_result = Self::cdp_send_session(
            ws,
            session_id,
            "Runtime.evaluate",
            serde_json::json!({
                "expression": "(function() { var el = document.activeElement; var unobservableFrame = false; while (el) { var nested = el.shadowRoot && el.shadowRoot.activeElement; if (!nested && el.tagName === 'IFRAME') { try { nested = el.contentDocument && el.contentDocument.activeElement; } catch (_) { unobservableFrame = true; } } if (!nested || nested === el || nested === el.ownerDocument.body) break; el = nested; } if (unobservableFrame) return { unobservable: true }; if (!el || el === el.ownerDocument.body) return null; var identities = window.__obscuraIgtFocusIdentities; if (!(identities instanceof WeakMap)) { identities = new WeakMap(); window.__obscuraIgtFocusIdentities = identities; } var nextIdentity = typeof window.__obscuraIgtNextFocusIdentity === 'number' ? window.__obscuraIgtNextFocusIdentity : 0; if (!identities.has(el)) { nextIdentity++; identities.set(el, nextIdentity); window.__obscuraIgtNextFocusIdentity = nextIdentity; } return String(identities.get(el)); })()",
                "returnByValue": true
            }),
        )
        .await;
        let initial_focus = match initial_focus_result {
            Ok(response)
                if response
                    .pointer("/result/value/unobservable")
                    .is_some_and(|flag| flag == &serde_json::Value::Bool(true)) =>
            {
                terminated_reason = Some(TerminationReason::ExecutionError);
                None
            }
            Ok(response)
                if response
                    .pointer("/result/subtype")
                    .and_then(serde_json::Value::as_str)
                    == Some("null") =>
            {
                None
            }
            Ok(response) => match response.pointer("/result/value") {
                Some(serde_json::Value::Null) => None,
                Some(serde_json::Value::String(identity)) => Some(identity.clone()),
                _ => {
                    terminated_reason = Some(TerminationReason::ExecutionError);
                    None
                }
            },
            Err(_) => {
                terminated_reason = Some(TerminationReason::ExecutionError);
                None
            }
        };
        if terminated_reason.is_some() {
            issues.push(IgtIssue {
                rule: "keyboard-focus-observation-failed".to_string(),
                element: "document".to_string(),
                description: "Obscura could not read the initially focused element".to_string(),
            });
        }
        let mut seen_identities = std::collections::HashSet::new();
        let mut trap_counter = 0;
        let mut completed_cycle = false;
        let mut focus_did_not_move = false;

        let interactive_roles = [
            "button",
            "link",
            "textbox",
            "checkbox",
            "radio",
            "menuitem",
            "tab",
            "menuitemcheckbox",
            "menuitemradio",
            "switch",
            "searchbox",
            "spinbutton",
            "combobox",
            "slider",
        ];

        for _ in 0..max_tabs {
            if terminated_reason.is_some() {
                break;
            }
            let tab_result = Self::cdp_send_session(
                ws,
                session_id,
                "Input.dispatchKeyEvent",
                serde_json::json!({"type": "keyDown", "key": "Tab"}),
            )
            .await;
            if tab_result.is_err() {
                issues.push(IgtIssue {
                    rule: "keyboard-tab-dispatch-failed".to_string(),
                    element: "document".to_string(),
                    description: "Obscura could not dispatch Tab through CDP".to_string(),
                });
                terminated_reason = Some(TerminationReason::ExecutionError);
                break;
            }
            let get_focused = Self::cdp_send_session(
                ws,
                session_id,
                "Runtime.evaluate",
                serde_json::json!({
                    "expression": "(function() { var el = document.activeElement; var unobservableFrame = false; while (el) { var nested = el.shadowRoot && el.shadowRoot.activeElement; if (!nested && el.tagName === 'IFRAME') { try { nested = el.contentDocument && el.contentDocument.activeElement; } catch (_) { unobservableFrame = true; } } if (!nested || nested === el || nested === el.ownerDocument.body) break; el = nested; } if (unobservableFrame) return { unobservable: true }; if (!el || el === el.ownerDocument.body) return null; var path = []; var current = el; while (current && current.nodeType === Node.ELEMENT_NODE) { var idx = 0; var sibling = current.previousElementSibling; while (sibling) { idx++; sibling = sibling.previousElementSibling; } path.unshift(current.tagName.toLowerCase() + '[' + idx + ']'); current = current.parentElement; } var identities = window.__obscuraIgtFocusIdentities; if (!(identities instanceof WeakMap)) { identities = new WeakMap(); window.__obscuraIgtFocusIdentities = identities; } var nextIdentity = typeof window.__obscuraIgtNextFocusIdentity === 'number' ? window.__obscuraIgtNextFocusIdentity : 0; if (!identities.has(el)) { nextIdentity++; identities.set(el, nextIdentity); window.__obscuraIgtNextFocusIdentity = nextIdentity; } return { tag: el.tagName.toLowerCase(), role: el.getAttribute('role') || el.tagName.toLowerCase(), name: (el.textContent || el.value || '').trim().substring(0, 100), id: el.id, identity: String(identities.get(el)), path: path.join('/') }; })()",
                    "returnByValue": true
                }),
            )
            .await;
            let focused = match get_focused {
                Ok(response) => match response
                    .get("result")
                    .and_then(|result| result.get("value"))
                {
                    Some(value) => Some(value.clone()).filter(|value| !value.is_null()),
                    None if response
                        .pointer("/result/subtype")
                        .and_then(serde_json::Value::as_str)
                        == Some("null") =>
                    {
                        None
                    }
                    None => {
                        terminated_reason = Some(TerminationReason::ExecutionError);
                        None
                    }
                },
                Err(_) => {
                    terminated_reason = Some(TerminationReason::ExecutionError);
                    None
                }
            };
            if focused.as_ref().is_some_and(|value| {
                value
                    .get("unobservable")
                    .is_some_and(|flag| flag == &serde_json::Value::Bool(true))
            }) {
                terminated_reason = Some(TerminationReason::ExecutionError);
            }
            let focus_observation_failed = terminated_reason.is_some();
            let (role, name, tag, identity) = if let Some(fv) = &focused {
                let role = fv.get("role").and_then(|r| r.as_str()).unwrap_or("unknown");
                let name = fv.get("name").and_then(|r| r.as_str()).unwrap_or("");
                let tag = fv.get("tag").and_then(|r| r.as_str()).unwrap_or("");
                let identity = fv
                    .get("identity")
                    .and_then(|r| r.as_str())
                    .or_else(|| fv.get("path").and_then(|r| r.as_str()))
                    .unwrap_or("");
                (
                    role.to_string(),
                    name.to_string(),
                    tag.to_string(),
                    identity.to_string(),
                )
            } else {
                (String::new(), String::new(), String::new(), String::new())
            };
            let focus_lost_after_movement = if focused.is_none() && !focus_observation_failed {
                if initial_focus.is_none() && first_focused.is_none() {
                    focus_did_not_move = true;
                    completed_cycle = true;
                    false
                } else {
                    issues.push(IgtIssue {
                        rule: "keyboard-focus-lost".to_string(),
                        element: "document".to_string(),
                        description: "Keyboard focus became unavailable during Tab traversal"
                            .to_string(),
                    });
                    true
                }
            } else {
                false
            };
            if focus_observation_failed {
                issues.push(IgtIssue {
                    rule: "keyboard-focus-observation-failed".to_string(),
                    element: "document".to_string(),
                    description:
                        "Obscura could not read the focused element during keyboard traversal"
                            .to_string(),
                });
            }

            if !tag.is_empty() {
                let initial_focus_unchanged =
                    first_focused.is_none() && initial_focus.as_deref() == Some(identity.as_str());
                if initial_focus_unchanged {
                    focus_did_not_move = true;
                    completed_cycle = true;
                }
                if !initial_focus_unchanged
                    && !seen_identities.contains(&identity)
                    && (interactive_roles.contains(&role.as_str())
                        || tag == "a"
                        || tag == "button"
                        || tag == "input"
                        || tag == "textarea"
                        || tag == "select")
                {
                    igt_elements.push(IgtElement {
                        role: role.clone(),
                        name: name.clone(),
                        value: None,
                        description: None,
                    });
                }

                if let Some(prev) = &previous_focused {
                    if prev == &identity {
                        trap_counter += 1;
                    } else {
                        trap_counter = 0;
                    }
                }

                if first_focused
                    .as_ref()
                    .is_some_and(|first| first == &identity && seen_identities.len() > 1)
                {
                    completed_cycle = true;
                }
                first_focused.get_or_insert_with(|| identity.clone());
                seen_identities.insert(identity.clone());

                if trap_counter >= 5 {
                    issues.push(IgtIssue {
                        rule: "keyboard-trap".to_string(),
                        element: format!("{}:{}", tag, name),
                        description: format!(
                            "Focus appeared trapped at '{}' ({}:{}) for {} consecutive tabs",
                            name, tag, role, trap_counter
                        ),
                    });
                    break;
                }

                previous_focused = Some(identity);
            }

            let key_up = Self::cdp_send_session(
                ws,
                session_id,
                "Input.dispatchKeyEvent",
                serde_json::json!({"type": "keyUp", "key": "Tab"}),
            )
            .await;
            if key_up.is_err() {
                terminated_reason = Some(TerminationReason::ExecutionError);
                break;
            }
            if focus_observation_failed || focus_lost_after_movement {
                break;
            }
            if completed_cycle {
                break;
            }
        }

        if !completed_cycle
            && terminated_reason.is_none()
            && !issues
                .iter()
                .any(|issue| matches!(issue.rule.as_str(), "keyboard-trap" | "keyboard-focus-lost"))
        {
            issues.push(IgtIssue {
                rule: "keyboard-observation-budget-reached".to_string(),
                element: "document".to_string(),
                description: format!(
                    "Keyboard traversal stopped at the {max_tabs}-Tab safety limit"
                ),
            });
            terminated_reason = Some(TerminationReason::Timeout);
        }

        if focus_did_not_move && terminated_reason.is_none() {
            issues.push(IgtIssue {
                rule: "keyboard-focus-did-not-move".to_string(),
                element: "document".to_string(),
                description: "Keyboard IGT is not executable under Obscura because focus did not move after Tab".to_string(),
            });
        } else if seen_identities.is_empty()
            && terminated_reason.is_none()
            && !issues
                .iter()
                .any(|issue| issue.rule == "keyboard-focus-lost")
        {
            issues.push(IgtIssue {
                rule: "no-interactive-elements".to_string(),
                element: "document".to_string(),
                description: "No interactive elements found via keyboard navigation".to_string(),
            });
        }

        Some(IgtResults {
            keyboard: IgtResult {
                status: if focus_did_not_move && terminated_reason.is_none() {
                    "not_executable".to_string()
                } else if terminated_reason.is_some()
                    || issues
                        .iter()
                        .any(|i| matches!(i.rule.as_str(), "keyboard-trap" | "keyboard-focus-lost"))
                {
                    "incomplete".to_string()
                } else {
                    "complete".to_string()
                },
                issues,
                igt_elements,
                terminated_reason,
            },
        })
    }

    /// Assert page state by evaluating a JavaScript predicate via CDP Runtime.evaluate
    pub async fn assert_state(&self, url: &str, script: &str) -> Result<serde_json::Value, String> {
        let ws_url = self.get_browser_ws_url().await?;
        let (mut ws, _) = connect_async(&ws_url)
            .await
            .map_err(|e| format!("WebSocket connect failed: {e}"))?;

        let target_resp = Self::cdp_send(
            &mut ws,
            "Target.createTarget",
            serde_json::json!({"url": url}),
        )
        .await?;
        let target_id = target_resp
            .get("targetId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No targetId in createTarget response".to_string())?
            .to_string();

        let session_resp = Self::cdp_send(
            &mut ws,
            "Target.attachToTarget",
            serde_json::json!({"targetId": target_id, "flatten": true}),
        )
        .await?;
        let session_id = session_resp
            .get("sessionId")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No sessionId in attachToTarget response".to_string())?
            .to_string();

        Self::wait_for_load(&mut ws, &session_id, Duration::from_secs(15)).await?;

        let result = Self::cdp_send_session(
            &mut ws,
            &session_id,
            "Runtime.evaluate",
            serde_json::json!({"expression": script, "returnByValue": true}),
        )
        .await?;

        let _ = Self::cleanup_target(&mut ws, &session_id, &target_id).await;

        if let Some(ex) = result.get("exceptionDetails") {
            return Err(format!("assert_state script error: {ex}"));
        }
        result
            .get("result")
            .and_then(|r| r.get("value"))
            .cloned()
            .ok_or_else(|| "No result from assert_state script".to_string())
    }
}

/// SIGKILLs the whole process group of `child` (the obscura parent and the
/// workers it forked). The server is spawned with `process_group(0)`, so the
/// group id equals the parent's pid.
#[cfg(unix)]
fn kill_process_group(process_group: u32) {
    if let Ok(pid) = i32::try_from(process_group) {
        // SAFETY: plain kill(2) on the group we created with process_group(0).
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
    }
}

impl Drop for ObscuraBridge {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(process_group) = self.server_process_group.take() {
            kill_process_group(process_group);
        }
        if let Some(mut child) = self
            .server_process
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            let _ = child.start_kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_capture_serializes_requests_and_cookie_metadata() {
        let capture = NetworkCapture {
            requests: Vec::new(),
            cookies: Some(vec![CapturedCookie {
                name: "sid".to_owned(),
                domain: "example.test".to_owned(),
                path: "/".to_owned(),
                secure: true,
                http_only: true,
                session: false,
            }]),
        };
        let json = serde_json::to_value(&capture).expect("capture sérialisable");
        assert_eq!(json["requests"], serde_json::json!([]));
        assert_eq!(json["cookies"][0]["name"], "sid");
    }

    #[test]
    fn extract_current_url_from_cdp_response_handles_valid_and_empty() {
        assert_eq!(
            extract_current_url_from_cdp_response(&serde_json::json!({
                "result": {"value": "https://example.test/"}
            })),
            Ok("https://example.test/")
        );
        assert!(extract_current_url_from_cdp_response(&serde_json::json!({
            "result": {"value": ""}
        }))
        .is_err());
    }

    /// A substrate path that cannot exist, so a start attempt stops at the
    /// version check instead of spawning a real server.
    const MISSING_BINARY: &str = "/nonexistent/rgaa-test/obscura";

    async fn run_keyboard_with_focuses(focuses: Vec<serde_json::Value>) -> IgtResult {
        run_keyboard_with_initial_focus(serde_json::Value::Null, focuses).await
    }

    async fn run_keyboard_with_focuses_and_read_count(
        focuses: Vec<serde_json::Value>,
    ) -> (IgtResult, usize) {
        run_keyboard_with_key_up_failure(serde_json::Value::Null, focuses, false).await
    }

    async fn run_keyboard_with_initial_focus(
        initial: serde_json::Value,
        focuses: Vec<serde_json::Value>,
    ) -> IgtResult {
        run_keyboard_with_key_up_failure(initial, focuses, false)
            .await
            .0
    }

    async fn run_keyboard_with_key_up_failure(
        initial: serde_json::Value,
        focuses: Vec<serde_json::Value>,
        fail_key_up: bool,
    ) -> (IgtResult, usize) {
        use futures_util::SinkExt;
        use tokio_tungstenite::tungstenite::Message;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (focus_reads_tx, focus_reads_rx) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            let mut focus_index = 0;
            let mut stage = 0;
            while let Some(Ok(Message::Text(text))) = ws.next().await {
                let command: serde_json::Value = serde_json::from_str(&text).unwrap();
                let result = match stage {
                    0 => {
                        assert_eq!(command["method"], "Runtime.evaluate");
                        let expression = command["params"]["expression"]
                            .as_str()
                            .expect("initial focus identity expression");
                        assert!(expression.contains("window.__obscuraIgtFocusIdentities"));
                        assert!(expression.contains("new WeakMap()"));
                        assert!(expression.contains("String(identities.get(el))"));
                        assert!(expression.contains("identities instanceof WeakMap"));
                        assert!(expression.contains("shadowRoot.activeElement"));
                        assert!(expression.contains("contentDocument.activeElement"));
                        stage = 1;
                        if initial == "__CDP_ERROR__" {
                            serde_json::json!({"error":{"message":"initial focus read failed"}})
                        } else if initial.is_null() {
                            serde_json::json!({"result": {"type": "object", "subtype": "null"}})
                        } else {
                            let identity = initial
                                .get("identity")
                                .cloned()
                                .unwrap_or_else(|| initial.clone());
                            serde_json::json!({"result": {"type": "string", "value": identity}})
                        }
                    }
                    1 => {
                        assert_eq!(command["method"], "Input.dispatchKeyEvent");
                        assert_eq!(command["params"]["type"], "keyDown");
                        assert_eq!(command["params"]["key"], "Tab");
                        stage = 2;
                        serde_json::json!({})
                    }
                    2 => {
                        assert_eq!(command["method"], "Runtime.evaluate");
                        let expression = command["params"]["expression"]
                            .as_str()
                            .expect("post-Tab focus identity expression");
                        assert!(expression.contains("window.__obscuraIgtFocusIdentities"));
                        assert!(expression.contains("new WeakMap()"));
                        assert!(expression.contains("identity: String(identities.get(el))"));
                        assert!(expression.contains("identities instanceof WeakMap"));
                        assert!(expression.contains("shadowRoot.activeElement"));
                        assert!(expression.contains("contentDocument.activeElement"));
                        stage = 3;
                        let focus = focuses
                            .get(focus_index)
                            .cloned()
                            .expect("focus mock must provide every requested observation");
                        focus_index += 1;
                        if focus == "__CDP_ERROR__" {
                            serde_json::json!({"error":{"message":"focus read failed"}})
                        } else if focus.is_null() {
                            serde_json::json!({"result": {"type": "object", "subtype": "null"}})
                        } else {
                            serde_json::json!({"result": {"type": "object", "value": focus}})
                        }
                    }
                    _ => {
                        assert_eq!(command["method"], "Input.dispatchKeyEvent");
                        assert_eq!(command["params"]["type"], "keyUp");
                        assert_eq!(command["params"]["key"], "Tab");
                        stage = 1;
                        if fail_key_up {
                            serde_json::json!({"error":{"message":"key-up dispatch failed"}})
                        } else {
                            serde_json::json!({})
                        }
                    }
                };
                let response = if let Some(error) = result.get("error") {
                    serde_json::json!({"id": command["id"], "error": error})
                } else {
                    serde_json::json!({"id": command["id"], "result": result})
                };
                ws.send(Message::Text(response.to_string())).await.unwrap();
            }
            let _ = focus_reads_tx.send(focus_index);
        });
        let (mut ws, _) = connect_async(format!("ws://{address}")).await.unwrap();
        let mut config = AnalyzeConfig::default();
        config.igt_tools.push("keyboard".into());
        let request = AnalyzeRequest {
            url: "https://fixture.test".into(),
            config,
        };
        let result = ObscuraBridge::new()
            .run_igt_keyboard(&mut ws, "fixture", &request)
            .await
            .unwrap()
            .keyboard;
        drop(ws);
        server.await.unwrap();
        let focus_reads = focus_reads_rx.await.expect("focus mock reports reads");
        (result, focus_reads)
    }

    #[tokio::test]
    async fn keyboard_igt_reports_three_links_when_focus_moves() {
        let focuses = ["A", "B", "C", "A"].map(|name| serde_json::json!({"tag":"a","role":"link","name":name,"id":name,"path":name})).into();
        let (result, focus_reads) = run_keyboard_with_focuses_and_read_count(focuses).await;
        assert_eq!(result.status, "complete");
        assert_eq!(result.igt_elements.len(), 3);
        assert_eq!(focus_reads, 4);
        assert!(!result
            .issues
            .iter()
            .any(|issue| issue.rule == "no-interactive-elements"));
    }

    #[tokio::test]
    async fn keyboard_igt_reports_an_inaccessible_frame_as_incomplete() {
        let result =
            run_keyboard_with_focuses(vec![serde_json::json!({"unobservable": true})]).await;
        assert_eq!(result.status, "incomplete");
        assert!(result
            .issues
            .iter()
            .any(|issue| issue.rule == "keyboard-focus-observation-failed"));
        assert!(!result
            .issues
            .iter()
            .any(|issue| issue.rule == "keyboard-focus-did-not-move"));
    }

    #[tokio::test]
    async fn keyboard_igt_reports_an_inaccessible_initial_frame_as_incomplete() {
        let result =
            run_keyboard_with_initial_focus(serde_json::json!({"unobservable": true}), vec![])
                .await;
        assert_eq!(result.status, "incomplete");
        assert!(result
            .issues
            .iter()
            .any(|issue| issue.rule == "keyboard-focus-observation-failed"));
    }

    #[tokio::test]
    async fn keyboard_igt_counts_native_focusable_controls_without_an_interactive_role() {
        let focuses = ["A", "B", "A"]
            .map(|name| {
                serde_json::json!({"tag":"textarea","role":"textarea","name":name,"path":name})
            })
            .into();
        let (result, _) = run_keyboard_with_focuses_and_read_count(focuses).await;
        assert_eq!(result.status, "complete");
        assert_eq!(result.igt_elements.len(), 2);
        assert!(!result
            .issues
            .iter()
            .any(|issue| issue.rule == "no-interactive-elements"));
    }

    #[tokio::test]
    async fn keyboard_igt_does_not_claim_no_elements_when_focus_does_not_move() {
        let result = run_keyboard_with_focuses(vec![serde_json::Value::Null]).await;
        assert_eq!(result.status, "not_executable");
        assert!(!result
            .issues
            .iter()
            .any(|issue| issue.rule == "no-interactive-elements"));
    }

    #[tokio::test]
    async fn keyboard_igt_does_not_call_an_unchanged_initial_focus_a_trap() {
        let focus =
            serde_json::json!({"tag":"button","role":"button","name":"Submit","identity":"same"});
        let result = run_keyboard_with_initial_focus(focus.clone(), vec![focus]).await;
        assert_eq!(result.status, "not_executable");
        assert!(result.igt_elements.is_empty());
        assert!(!result
            .issues
            .iter()
            .any(|issue| issue.rule == "keyboard-trap"));
    }

    #[tokio::test]
    async fn keyboard_igt_reports_key_up_errors_as_incomplete() {
        let focus =
            serde_json::json!({"tag":"button","role":"button","name":"Submit","identity":"same"});
        let (result, _) = run_keyboard_with_key_up_failure(focus.clone(), vec![focus], true).await;
        assert_eq!(result.status, "incomplete");
        assert_eq!(
            result.terminated_reason,
            Some(TerminationReason::ExecutionError)
        );
        assert!(!result
            .issues
            .iter()
            .any(|issue| issue.rule == "keyboard-focus-did-not-move"));
    }

    #[tokio::test]
    async fn keyboard_igt_tracks_deep_focus_within_a_nested_context() {
        let initial = serde_json::json!({"tag":"a","role":"link","name":"Host","identity":"host"});
        let focuses = ["one", "two", "one"]
            .map(|identity| serde_json::json!({"tag":"button","role":"button","name":identity,"identity":identity}))
            .into();
        let result = run_keyboard_with_initial_focus(initial, focuses).await;
        assert_eq!(result.status, "complete");
        assert_eq!(result.igt_elements.len(), 2);
    }

    #[tokio::test]
    async fn keyboard_igt_keeps_an_initial_focus_read_error_incomplete() {
        let result = run_keyboard_with_initial_focus(
            serde_json::json!("__CDP_ERROR__"),
            vec![serde_json::json!({"tag":"a","role":"link","name":"A","identity":"one"})],
        )
        .await;
        assert_eq!(result.status, "incomplete");
        assert_eq!(
            result.terminated_reason,
            Some(TerminationReason::ExecutionError)
        );
        assert!(result
            .issues
            .iter()
            .any(|issue| issue.rule == "keyboard-focus-observation-failed"));
    }

    #[tokio::test]
    async fn keyboard_igt_reports_focus_loss_after_initial_focus_as_incomplete() {
        let initial = serde_json::json!({"tag":"a","role":"link","name":"A","identity":"one"});
        let result = run_keyboard_with_initial_focus(initial, vec![serde_json::Value::Null]).await;
        assert_eq!(result.status, "incomplete");
        assert!(result
            .issues
            .iter()
            .any(|issue| issue.rule == "keyboard-focus-lost"));
        assert!(!result
            .issues
            .iter()
            .any(|issue| issue.rule == "keyboard-focus-did-not-move"));
    }

    #[tokio::test]
    async fn keyboard_igt_reports_mid_traversal_focus_loss_as_incomplete() {
        let focuses = vec![
            serde_json::json!({"tag":"a","role":"link","name":"A","id":"same","path":"a[0]"}),
            serde_json::Value::Null,
        ];
        let result = run_keyboard_with_focuses(focuses).await;
        assert_eq!(result.status, "incomplete");
        assert_eq!(result.igt_elements.len(), 1);
        assert_eq!(result.terminated_reason, None);
        assert!(!result
            .issues
            .iter()
            .any(|issue| issue.rule == "no-interactive-elements"));
    }

    #[tokio::test]
    async fn keyboard_igt_does_not_claim_no_controls_after_focus_loss() {
        let result = run_keyboard_with_focuses(vec![
            serde_json::json!({"tag":"textarea","role":"textarea","name":"Message","identity":"textarea"}),
            serde_json::Value::Null,
        ])
        .await;
        assert_eq!(result.status, "incomplete");
        assert!(result
            .issues
            .iter()
            .any(|issue| issue.rule == "keyboard-focus-lost"));
        assert!(!result
            .issues
            .iter()
            .any(|issue| issue.rule == "no-interactive-elements"));
    }

    #[tokio::test]
    async fn keyboard_igt_keeps_distinct_elements_with_duplicate_ids() {
        let focuses = ["a[0]", "a[1]", "a[2]", "a[0]"]
            .map(|path| serde_json::json!({"tag":"a","role":"link","name":path,"id":"duplicate","path":path}))
            .into();
        let result = run_keyboard_with_focuses(focuses).await;
        assert_eq!(result.igt_elements.len(), 3);
    }

    #[tokio::test]
    async fn keyboard_igt_deduplicates_focus_when_the_dom_position_changes() {
        let focuses = [
            serde_json::json!({"tag":"a","role":"link","name":"A","identity":"one","path":"nav/a[0]"}),
            serde_json::json!({"tag":"a","role":"link","name":"B","identity":"two","path":"nav/a[1]"}),
            serde_json::json!({"tag":"a","role":"link","name":"A","identity":"one","path":"nav/a[2]"}),
        ]
        .into();
        let result = run_keyboard_with_focuses(focuses).await;

        assert_eq!(result.status, "complete");
        assert_eq!(result.igt_elements.len(), 2);
    }

    #[tokio::test]
    async fn keyboard_igt_keeps_focus_read_errors_incomplete() {
        let result = run_keyboard_with_focuses(vec![serde_json::json!("__CDP_ERROR__")]).await;
        assert_eq!(result.status, "incomplete");
        assert_ne!(result.status, "not_executable");
        assert!(!result
            .issues
            .iter()
            .any(|issue| issue.rule == "no-interactive-elements"));
    }

    #[test]
    fn plugin_capture_script_collects_the_page_inputs() {
        let script = ObscuraBridge::build_page_context_script();
        for field in [
            "dpr:window.devicePixelRatio",
            "texts:cssTexts",
            "components",
            "images_for_plugins:imageNodes",
            "documents:[{nodes:colorElements}]",
            "page });",
            "parent_styles",
            "bbox:{x:r.x,y:r.y,width:r.width,height:r.height}",
        ] {
            assert!(script.contains(field), "capture script misses {field}");
        }
    }

    /// Les sept porteurs d'alternative du critère RGAA 1.3 doivent être interrogés.
    /// Mesuré : le script n'interrogeait que `img`, donc six tests sur sept (1.3.2 à
    /// 1.3.8) n'avaient aucune preuve à juger.
    #[test]
    fn page_context_script_queries_every_alt_carrier() {
        let script = ObscuraBridge::build_page_context_script();
        for carrier in [
            "img",
            "area",
            "input[type=\"image\"]",
            "object[type^=\"image/\"]",
            "embed[type^=\"image/\"]",
            "svg",
            "canvas",
        ] {
            assert!(
                script.contains(carrier),
                "le script d'extraction n'interroge pas le porteur {carrier}"
            );
        }
    }

    /// Les critères 5.1–5.8 ne peuvent être déclarés non applicables que sur
    /// une observation explicite : la sonde doit donc capturer les tableaux
    /// dans `landmarks` *et* dans un champ `tables` (absence prouvée, et non
    /// champ manquant).
    #[test]
    fn page_context_script_captures_tables_for_5_x_applicability() {
        let script = ObscuraBridge::build_page_context_script();
        let landmarks = script
            .lines()
            .find(|line| line.contains("const landmarks = Array.from(document.querySelectorAll"))
            .expect("landmark query exists");
        assert!(
            landmarks.contains("table") && landmarks.contains("[role=\"table\"]"),
            "landmarks must include table carriers: {landmarks}"
        );
        assert!(
            script
                .contains("document.querySelectorAll('table, [role=\"table\"], [role=\"grid\"]')"),
            "detailed table capture is missing"
        );
        assert_eq!(script.matches("const tables =").count(), 1);
        assert!(
            script.contains("headings, landmarks, tables, transverse_landmarks"),
            "tables must be serialized into the page context"
        );
    }

    /// #429 : la sonde doit décrire les trois points de repère transverses et
    /// les inclure dans le contexte sérialisé, sinon l'orchestrateur n'a aucun
    /// sous-arbre à normaliser et ne peut détecter aucun bloc répété.
    #[test]
    fn page_context_script_emits_table_structure() {
        let script = ObscuraBridge::build_page_context_script();
        assert!(script.contains(r#"querySelectorAll('table, [role="table"], [role="grid"]')"#));
        assert!(
            script.contains("headings, landmarks, tables, transverse_landmarks"),
            "tables must reach the returned context"
        );
        for field in [
            "header_cells",
            "scoped_headers",
            "headers_attr_cells",
            "described",
        ] {
            assert!(script.contains(field), "missing {field}");
        }
    }

    #[test]
    fn page_context_script_emits_transverse_landmark_subtrees() {
        let script = ObscuraBridge::build_page_context_script();
        for landmark in ["banner", "navigation", "contentinfo"] {
            assert!(
                script.contains(&format!("'{landmark}'")),
                "le point de repère {landmark} doit être reconnu"
            );
        }
        assert!(
            script.contains("transverse_landmarks"),
            "champ de sortie absent"
        );
        assert!(
            script.contains("querySelectorAll('*')"),
            "sous-arbre non décrit"
        );
        assert!(script.contains("transverseNodesCache"));
        assert!(script.contains("transverse_targets"));
        assert!(script.contains("querySelectorAll(selector)"));
        assert!(script.contains("matches.length !== 1"));
    }

    #[test]
    fn target_selectors_are_json_encoded_before_page_script_evaluation() {
        let targets = HashMap::from([(
            "https://example.test/".to_string(),
            vec![("0:0:0".to_string(), "img[alt=\"x\"]".to_string())],
        )]);
        let script = ObscuraBridge::build_page_context_script_with_targets(&targets).unwrap();
        assert!(script.starts_with("globalThis.__rgaa_transverse_targets={"));
        assert!(script.contains(r#""img[alt=\"x\"]""#));
    }

    #[test]
    fn transverse_target_script_rejects_oversized_inputs() {
        let too_many = HashMap::from([(
            "https://example.test/".to_string(),
            (0..=MAX_TRANSVERSE_TARGETS_PER_PAGE)
                .map(|index| (index.to_string(), "img".to_string()))
                .collect(),
        )]);
        assert!(ObscuraBridge::build_page_context_script_with_targets(&too_many).is_err());

        let too_long = HashMap::from([(
            "https://example.test/".to_string(),
            vec![(
                "0:0:0".to_string(),
                "x".repeat(MAX_TRANSVERSE_SELECTOR_LEN + 1),
            )],
        )]);
        assert!(ObscuraBridge::build_page_context_script_with_targets(&too_long).is_err());

        let too_large: HashMap<_, _> = (0..100)
            .map(|page| {
                (
                    format!("https://example.test/{page}"),
                    (0..MAX_TRANSVERSE_TARGETS_PER_PAGE)
                        .map(|index| {
                            (
                                format!("0:0:{index}"),
                                "x".repeat(MAX_TRANSVERSE_SELECTOR_LEN),
                            )
                        })
                        .collect(),
                )
            })
            .collect();
        assert!(ObscuraBridge::build_page_context_script_with_targets(&too_large).is_err());
    }

    /// Garde, et non test de comportement : `.alt` **n'est pas implémentée** comme
    /// propriété IDL sous obscura 0.2.4 (`typeof img.alt === "undefined"`, vérifié sur
    /// `img`, `area` et `input[type=image]`), et `JSON.stringify` supprime les champs
    /// `undefined`. Le script lisait `img.alt` : l'alternative disparaissait du contexte
    /// sans aucune erreur, et le modèle chargé de juger sa pertinence recevait
    /// `alt: ""` pour toutes les images. Ce garde tourne sans navigateur, là où seul un
    /// test d'intégration aurait vu le défaut.
    #[test]
    fn page_context_script_reads_the_alt_attribute_not_the_idl_property() {
        let script = ObscuraBridge::build_page_context_script();
        assert!(
            script.contains("getAttribute('alt')"),
            "l'alternative doit être lue par getAttribute('alt')"
        );
        // Les commentaires du script citent la propriété fautive pour expliquer le
        // défaut : on ne contrôle que le code.
        let code: String = script
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        for idl in ["img.alt", "el.alt", "area.alt", "input.alt"] {
            assert!(
                !code.contains(idl),
                "`{idl}` est une propriété IDL absente sous obscura 0.2.4 : \
                 lire l'attribut avec getAttribute('alt')"
            );
        }
    }

    #[test]
    fn resolve_workers_defaults_to_cpu_count() {
        assert_eq!(resolve_workers(None, 8), 8);
    }

    #[test]
    fn resolve_workers_defaults_to_two_for_a_single_cpu() {
        assert_eq!(resolve_workers(None, 1), 2);
    }

    #[test]
    fn resolve_workers_honors_explicit_override() {
        assert_eq!(resolve_workers(Some("3"), 8), 3);
    }

    #[test]
    fn resolve_workers_ignores_invalid_or_zero_override() {
        assert_eq!(resolve_workers(Some("not-a-number"), 8), 8);
        assert_eq!(resolve_workers(Some("0"), 8), 8);
        assert_eq!(resolve_workers(Some("-1"), 8), 8);
    }

    #[test]
    fn verbose_requires_exact_value_one() {
        assert!(is_verbose_requested(Some("1")));
        assert!(!is_verbose_requested(None));
        assert!(!is_verbose_requested(Some("true")));
        assert!(!is_verbose_requested(Some("0")));
    }

    /// Each allocation must succeed and hand back a port that is *usable*: nonzero,
    /// not the shared default, and free at that moment. Sequential allocations are
    /// NOT required to differ — each listener is released before the next one binds,
    /// so the kernel is entitled to hand the same recently released port back. What
    /// matters is that the port is free when allocated, not that it is unique.
    #[test]
    fn ephemeral_ports_are_usable() {
        for _ in 0..8 {
            let bridge = ObscuraBridge::new()
                .with_ephemeral_port()
                .expect("free CDP port");
            let port = bridge.server_port();
            assert_ne!(port, 0, "the OS-assigned port was never read back");
            // Not the shared default: that is the whole point of the method.
            assert_ne!(port, 9222);
            assert!(
                !ObscuraBridge::port_is_taken(port),
                "port {port} was reported free at allocation but cannot be bound"
            );
        }
    }

    /// Only an ephemeral port is the bridge's alone. The default port and a
    /// `with_port` port keep the historical shared semantics: a fixed port is
    /// shared by whoever names it, and refusing the second bridge would make its
    /// audit fail outright. Production callers own an ephemeral port instead (#383).
    #[test]
    fn only_ephemeral_ports_are_owned_by_the_bridge() {
        assert!(!ObscuraBridge::new().owns_port, "default port is shared");
        assert!(
            !ObscuraBridge::from_env().owns_port,
            "from_env alone keeps the default port; callers opt into an ephemeral one"
        );
        assert!(
            !ObscuraBridge::new().with_port(9999).owns_port,
            "an explicit fixed port is shared state"
        );
        let owned = ObscuraBridge::new()
            .with_ephemeral_port()
            .expect("free CDP port");
        assert!(owned.owns_port);
        assert!(owned.handle().owns_port, "a handle shares the owner's port");
        assert!(
            !owned.with_port(9999).owns_port,
            "re-pinning to a fixed port gives up ownership"
        );
    }

    /// A port already held by someone else must never be accepted as readiness.
    /// Before the ownership check, `start_server` attached to whatever answered
    /// `/json/version` there — another test run's server, or an unrelated
    /// listener — and then failed obscurely when that owner left. The port is
    /// now abandoned for a fresh one instead.
    #[tokio::test]
    async fn start_server_moves_off_an_ephemeral_port_already_in_use() {
        let mut bridge = ObscuraBridge::with_binary_path(MISSING_BINARY.into())
            .with_ephemeral_port()
            .expect("free CDP port");
        let port = bridge.server_port();
        // Something else claims the port between allocation and `obscura serve`.
        let squatter = std::net::TcpListener::bind(("127.0.0.1", port)).expect("bind squatter");

        let error = bridge
            .start_server()
            .await
            .expect_err("the substrate binary does not exist");

        assert_ne!(
            bridge.server_port(),
            port,
            "the bridge stayed on a port someone else holds"
        );
        // The retry got past the port check and reached the substrate: the
        // diagnosis is the missing binary, not the lost port.
        assert!(
            error.contains("substrate unavailable"),
            "unexpected error: {error}"
        );
        assert!(bridge.server_process.lock().unwrap().is_none());
        drop(squatter);
    }

    /// The retry is bounded: a bridge that keeps losing its port gives up after
    /// `MAX_PORT_ATTEMPTS` and names the port, rather than looping forever.
    #[tokio::test]
    async fn start_server_gives_up_after_bounded_port_conflicts() {
        let squatters: Vec<std::net::TcpListener> = (0..MAX_PORT_ATTEMPTS + 2)
            .map(|_| std::net::TcpListener::bind("127.0.0.1:0").expect("bind squatter"))
            .collect();
        let ports: Vec<u16> = squatters
            .iter()
            .map(|l| l.local_addr().expect("squatter address").port())
            .collect();
        let handed_out = std::sync::atomic::AtomicUsize::new(0);
        let allocate = || {
            let i = handed_out.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(ports[i])
        };

        let mut bridge =
            ObscuraBridge::with_binary_path(MISSING_BINARY.into()).with_deferred_ephemeral_port();
        let error = bridge
            .start_server_with(allocate)
            .await
            .expect_err("every port handed out is taken");

        assert_eq!(
            handed_out.load(std::sync::atomic::Ordering::SeqCst),
            MAX_PORT_ATTEMPTS,
            "one allocation per attempt, and no more"
        );
        let last = ports[MAX_PORT_ATTEMPTS - 1];
        assert!(
            error.contains(&format!("port {last} is already in use")),
            "unexpected error: {error}"
        );
        drop(squatters);
    }

    /// A fixed port is shared by design and never abandoned for another one.
    #[tokio::test]
    async fn start_server_never_moves_a_fixed_port() {
        let squatter = std::net::TcpListener::bind("127.0.0.1:0").expect("bind squatter");
        let port = squatter.local_addr().expect("squatter address").port();
        let mut bridge = ObscuraBridge::with_binary_path(MISSING_BINARY.into()).with_port(port);

        let error = bridge
            .start_server_with(|| Err("a fixed port must not be reallocated".into()))
            .await
            .expect_err("the substrate binary does not exist");

        assert_eq!(bridge.server_port(), port);
        assert!(
            error.contains("substrate unavailable"),
            "unexpected error: {error}"
        );
    }

    /// A deferred bridge allocates nothing until it starts, so constructing one
    /// cannot fail; an allocation failure surfaces from `start_server` instead.
    #[tokio::test]
    async fn deferred_ephemeral_port_is_allocated_on_start_and_errors_are_returned() {
        let mut bridge =
            ObscuraBridge::with_binary_path(MISSING_BINARY.into()).with_deferred_ephemeral_port();
        assert!(bridge.owns_port);
        assert_eq!(bridge.server_port(), 0, "no port before the server starts");

        let mut failing = bridge.handle();
        let error = failing
            .start_server_with(|| Err("no loopback port left".into()))
            .await
            .expect_err("allocation failure is an error, not a panic");
        assert_eq!(error, "no loopback port left");

        let error = bridge
            .start_server()
            .await
            .expect_err("the substrate binary does not exist");
        assert_ne!(bridge.server_port(), 0, "the port is allocated on start");
        assert!(
            error.contains("substrate unavailable"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn two_bridges_share_the_worker_budget() {
        let in_use = std::sync::Mutex::new(0);
        let first = WorkerLease::acquire(&in_use, 12).unwrap();
        assert_eq!(first.workers, 6);
        let second = WorkerLease::acquire(&in_use, 12)
            .expect("a second bridge must receive its bounded share");
        assert_eq!(second.workers, 6);
        assert_eq!(*in_use.lock().unwrap(), 12);

        drop(second);
        drop(first);
        assert_eq!(*in_use.lock().unwrap(), 0);
    }

    #[test]
    fn bridge_handle_shares_config_but_not_the_server_process() {
        let bridge = ObscuraBridge::new().with_port(9999);
        let handle = bridge.handle();
        assert_eq!(handle.binary_path(), bridge.binary_path());
        assert_eq!(handle.server_port, bridge.server_port);
        assert!(handle.server_process.lock().unwrap().is_none());
    }

    // Network-dependent: requires a reachable browser/CDP server and example.com.
    // Ignored by default: the `obscura` substrate binary isn't installed on the
    // standard Build & Test runner (only the `e2e` job fetches it, and it
    // doesn't invoke this crate's unit tests) — run with `--ignored` on a
    // machine that has `obscura` on PATH.
    #[tokio::test]
    #[ignore = "requires the obscura substrate binary + network access"]
    async fn test_run_axe_with_broken_script_surfaces_error() {
        let mut bridge = ObscuraBridge::new()
            .with_ephemeral_port()
            .expect("free CDP port");
        bridge.start_server().await.expect("failed to start server");

        // A broken axe source throws during injection, which must surface as Err
        // rather than being silently treated as a clean (empty) result.
        let broken = "throw new Error('boom')";
        let result = bridge
            .run_axe_with_script("https://example.com", broken)
            .await;

        bridge.stop_server().await;

        assert!(
            result.is_err(),
            "broken evaluation should surface an Err, got: {:?}",
            result.ok()
        );
    }

    #[ignore]
    #[tokio::test]
    async fn analyze_rejects_invalid_request_before_starting_browser_work() {
        let bridge = ObscuraBridge::new();
        let request = AnalyzeRequest {
            url: "file:///secret.html".into(),
            config: AnalyzeConfig::default(),
        };

        assert!(matches!(
            bridge.analyze(&request).await,
            Err(ObscuraError::Validation(_))
        ));
    }

    #[test]
    fn browser_failures_are_classified_as_page_errors() {
        let result = AnalyzePageResult::failed(
            "https://unreachable.test",
            ObscuraBridge::classify_error("timed out waiting for page load".into()),
            1,
        );

        assert!(!result.completed);
        assert_eq!(result.errors[0].code, "timeout");
    }

    #[test]
    fn malformed_axe_items_are_rejected_before_mapping() {
        let payload = serde_json::json!([{}]);
        assert!(matches!(
            validate_axe_payload(&payload),
            Err(ObscuraError::Json(_))
        ));
    }

    #[test]
    fn invalid_mapped_criterion_id_returns_an_error_without_panicking() {
        let error = parse_mapped_criterion_id("invalid/id").unwrap_err();
        assert!(error.to_string().contains("invalid/id"));
    }

    #[test]
    fn axe_findings_preserve_context_and_have_stable_order() {
        let payload = serde_json::json!([{
            "id": "image-alt",
            "impact": "critical",
            "description": "Images must have alternate text",
            "help": "Ensure alt text",
            "nodes": [{"target": ["#z"], "html": "<img id=\"z\">"}, {"target": ["#a"], "html": "<img id=\"a\">"}]
        }]);
        let evidence = vec![rgaa_core::EvidenceRef::new("dom_snapshot", "sha256:x")];
        let findings = findings_from_axe("https://example.test", &payload, &evidence)
            .expect("valid axe payload");
        // image-alt decides 1.1 and 1.2 only (two nodes each); it was also mapped to 1.5,
        // 1.6, 10.2, 10.9 and 13.5, where it decided nothing.
        assert_eq!(findings.len(), 4);
        assert!(findings.windows(2).all(|pair| pair[0].id <= pair[1].id));
        let finding = findings
            .iter()
            .find(|finding| finding.target == "#a")
            .expect("target preserved");
        assert_eq!(finding.html.as_deref(), Some("<img id=\"a\">"));
        assert_eq!(finding.criterion_id.as_ref().map(|id| id.id()), Some("1.1"));
        assert_eq!(finding.source, "axe-core");
        assert_eq!(finding.evidence, evidence);
    }

    /// A re-scan after a fix is the only reason to re-scan at all, so the page
    /// DOM — and therefore the scan-level `dom_snapshot` hash — always differs
    /// between the two bundles `compare` is handed. An element that was not
    /// touched must still fingerprint identically across that pair, or every
    /// reference finding reads as resolved and every current one as new.
    #[test]
    fn untouched_element_keeps_fingerprint_across_rescan() {
        let before = serde_json::json!([{
            "id": "image-alt",
            "impact": "critical",
            "description": "Images must have alternate text",
            "help": "Ensure alt text",
            "nodes": [
                {"target": ["#kept"], "html": "<img id=\"kept\">"},
                {"target": ["#fixed"], "html": "<img id=\"fixed\">"}
            ]
        }]);
        let after = serde_json::json!([{
            "id": "image-alt",
            "impact": "critical",
            "description": "Images must have alternate text",
            "help": "Ensure alt text",
            "nodes": [{"target": ["#kept"], "html": "<img id=\"kept\">"}]
        }]);

        let fingerprint_of_kept = |payload: &serde_json::Value, dom_hash: &str| {
            let evidence = vec![rgaa_core::EvidenceRef::new("dom_snapshot", dom_hash)];
            let findings = findings_from_axe("https://example.test", payload, &evidence)
                .expect("valid axe payload");
            let kept = findings
                .iter()
                .find(|finding| {
                    finding.target == "#kept"
                        && finding.criterion_id.as_ref().map(|id| id.id()) == Some("1.1")
                })
                .expect("untouched finding is still reported");
            FindingFingerprint::from_finding(kept)
        };

        assert_eq!(
            fingerprint_of_kept(&before, "sha256:before-page"),
            fingerprint_of_kept(&after, "sha256:after-page"),
            "untouched element must fingerprint identically after the page changed"
        );
    }

    // Single test (not two) because env vars are process-global and Rust
    // runs tests in parallel threads: split set/remove steps could interleave.
    #[test]
    fn from_env_resolution() {
        let prior = std::env::var("RGAA_OBSCURA_BIN").ok();
        std::env::set_var("RGAA_OBSCURA_BIN", "/custom/obscura");
        assert_eq!(ObscuraBridge::from_env().binary_path(), "/custom/obscura");
        std::env::remove_var("RGAA_OBSCURA_BIN");
        assert_eq!(ObscuraBridge::from_env().binary_path(), "obscura");
        if let Some(value) = prior {
            std::env::set_var("RGAA_OBSCURA_BIN", value);
        }
    }

    #[ignore]
    #[tokio::test]
    async fn binary_version_reports_binary_output() {
        let bridge = ObscuraBridge::with_binary_path("/bin/echo".into());
        let version = bridge.binary_version().await.expect("echo --version");
        assert!(!version.trim().is_empty());
    }

    #[ignore]
    #[tokio::test]
    async fn binary_version_fails_for_missing_binary() {
        let bridge = ObscuraBridge::with_binary_path("/nonexistent/obscura-binary".into());
        assert!(bridge.binary_version().await.is_err());
    }

    /// Children of `pid`, from every thread: Linux lists a child under the
    /// thread that forked it, and Obscura forks its workers from a runtime
    /// thread, not from the main one.
    #[cfg(target_os = "linux")]
    fn children_of(pid: u32) -> Vec<u32> {
        std::fs::read_dir(format!("/proc/{pid}/task"))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .flat_map(|thread| {
                std::fs::read_to_string(thread.path().join("children"))
                    .unwrap_or_default()
                    .split_whitespace()
                    .filter_map(|p| p.parse::<u32>().ok())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Regression: dropping the bridge must stop the server *and* its forked
    /// workers. Killing only the parent used to leave the workers orphaned.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn drop_stops_server_and_worker_processes() {
        if !rgaa_test_corpus::e2e::enabled("drop_stops_server_and_worker_processes") {
            return;
        }

        let mut bridge = ObscuraBridge::new()
            .with_ephemeral_port()
            .expect("free CDP port");
        bridge.start_server().await.expect("server starts");
        let parent = bridge
            .server_process
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|c| c.id())
            .expect("server pid");
        let workers = children_of(parent);
        assert!(!workers.is_empty(), "expected obscura to fork workers");

        drop(bridge);
        tokio::time::sleep(Duration::from_millis(500)).await;

        for pid in std::iter::once(parent).chain(workers) {
            assert!(
                match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
                    Ok(stat) => stat.contains(") Z"),
                    Err(e) => e.kind() == std::io::ErrorKind::NotFound,
                },
                "process {pid} survived Drop"
            );
        }
    }

    /// Same guarantee through the public async API.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn stop_server_stops_server_and_worker_processes() {
        if !rgaa_test_corpus::e2e::enabled("stop_server_stops_server_and_worker_processes") {
            return;
        }
        let mut bridge = ObscuraBridge::new()
            .with_ephemeral_port()
            .expect("free CDP port");
        bridge.start_server().await.expect("server starts");
        let parent = bridge
            .server_process
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|c| c.id())
            .expect("server pid");
        let workers = children_of(parent);
        assert!(!workers.is_empty(), "expected obscura to fork workers");

        bridge.stop_server().await;
        tokio::time::sleep(Duration::from_millis(500)).await;

        for pid in std::iter::once(parent).chain(workers) {
            assert!(
                match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
                    Ok(stat) => stat.contains(") Z"),
                    Err(e) => e.kind() == std::io::ErrorKind::NotFound,
                },
                "process {pid} survived stop_server"
            );
        }
    }

    #[ignore]
    #[tokio::test]
    async fn start_server_rejects_missing_binary() {
        let mut bridge = ObscuraBridge::with_binary_path("/nonexistent/obscura-test-binary".into());
        let result = bridge.start_server().await;
        assert!(result.is_err(), "missing binary must fail, got ok");
        assert!(result.unwrap_err().contains("unavailable"));
    }

    #[ignore]
    #[tokio::test]
    async fn start_server_rejects_version_drift() {
        // /bin/true --version exits 0 with empty output, so it's a stand-in
        // for a substrate binary that answers but isn't the pinned version.
        let mut bridge = ObscuraBridge::with_binary_path("/bin/true".into());
        let result = bridge.start_server().await;
        assert!(result.is_err(), "wrong version must fail, got ok");
        assert!(result.unwrap_err().contains("version mismatch"));
    }

    #[ignore]
    #[tokio::test]
    async fn start_server_rejects_version_that_shares_pinned_prefix() {
        // Regression test: the version gate must compare the reported
        // "obscura X.Y.Z" tokens exactly, not with a substring check, so a
        // binary reporting "obscura 0.2.40" doesn't pass as "obscura 0.2.4".
        let script_path = std::env::temp_dir().join("rgaa-obscura-fake-drifted-version.sh");
        std::fs::write(&script_path, "#!/bin/sh\necho 'obscura 0.2.40'\n")
            .expect("write fake obscura binary");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755))
                .expect("chmod fake obscura binary");
        }

        let mut bridge =
            ObscuraBridge::with_binary_path(script_path.to_string_lossy().into_owned());
        let result = bridge.start_server().await;

        let _ = std::fs::remove_file(&script_path);

        assert!(result.is_err(), "prefix-sharing version must fail, got ok");
        assert!(result.unwrap_err().contains("version mismatch"));
    }

    #[test]
    fn fill_snippet_focuses_and_uses_native_setter() {
        let snippet = ObscuraBridge::fill_expression("input[name=custname]", "plain");
        assert!(snippet.contains("querySelector(\"input[name=custname]\")"));
        assert!(snippet.contains("el.focus()"));
        assert!(snippet.contains("getOwnPropertyDescriptor(proto, 'value').set"));
        assert!(snippet.contains("new InputEvent('input'"));
        assert!(snippet.contains("new Event('change'"));
        assert!(snippet.contains("pre-scan selector not found"));
    }

    #[test]
    fn fill_snippet_preserves_newlines_and_quotes() {
        let value = "line one\nline \"two\"";
        let snippet = ObscuraBridge::fill_expression("#notes", value);
        // Interpolated as a JSON string literal: safe to embed, intact on read.
        assert!(snippet.contains(&serde_json::to_string(value).expect("value serializes")));
    }

    /// Evaluates the generated `--eval` script the way the browser would and
    /// returns the JSON object it produces. Requires `node` on PATH.
    fn eval_with_node(script: &str) -> Option<serde_json::Value> {
        use std::io::Write;
        // `--eval` yields the completion value of the last expression statement,
        // i.e. `eval` semantics — not a function return.
        let program = "process.stdout.write(String(eval(require('fs').readFileSync(0, 'utf8'))));";
        let mut child = std::process::Command::new("node")
            .arg("-e")
            .arg(program)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .ok()?;
        child
            .stdin
            .take()
            .expect("piped stdin")
            .write_all(script.as_bytes())
            .expect("write script");
        let output = child.wait_with_output().ok()?;
        assert!(
            output.status.success(),
            "node failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Some(serde_json::from_slice(&output.stdout).expect("script output is JSON"))
    }

    #[test]
    fn gap_fix_script_returns_each_snippet_value_as_an_object() {
        let mut snippets: HashMap<String, String> = HashMap::new();
        // Real gap-fix shape: an IIFE that returns a JSON *string*.
        snippets.insert(
            "1.1".into(),
            "(() => { return JSON.stringify({ pass: false, details: '2 images without alt', nodes: 2 }); })()".to_string(),
        );
        // A snippet returning a plain value is passed through untouched.
        snippets.insert("plain".into(), "(() => ({ pass: true }))()".to_string());
        // A throwing snippet must not take the others down.
        snippets.insert(
            "boom".into(),
            "(() => { throw new Error('nope'); })()".to_string(),
        );

        let script = ObscuraBridge::build_gap_fix_script(&snippets);
        assert!(
            script.contains("return value;"),
            "snippet value must be returned"
        );

        let Some(result) = eval_with_node(&script) else {
            eprintln!("node not available; skipping execution check");
            return;
        };
        assert_eq!(result["1.1"]["pass"], serde_json::json!(false));
        assert_eq!(result["1.1"]["nodes"], serde_json::json!(2));
        assert_eq!(result["plain"]["pass"], serde_json::json!(true));
        assert_eq!(result["boom"]["success"], serde_json::json!(false));
        assert_eq!(result["boom"]["error"], serde_json::json!("nope"));
    }
}

#[cfg(test)]
mod send_sync_tests {
    use super::*;

    #[test]
    fn obscura_bridge_is_send_sync() {
        fn assert_send<T: Send>() {}
        fn assert_sync<T: Sync>() {}
        assert_send::<ObscuraBridge>();
        assert_sync::<ObscuraBridge>();
        assert_send::<Arc<ObscuraBridge>>();
    }
}

#[cfg(test)]
mod send_sync_types {
    #[test]
    fn core_types_are_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<crate::ObscuraBridge>();
    }
}
