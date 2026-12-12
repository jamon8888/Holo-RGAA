use axum::{
    extract::{Extension, Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use rgaa_core::{AuditBundle, AuditResult, AuditType, CrawlConfig, RgaaCriteria};
use rgaa_remediation::RemediationPolicy;
pub use rgaa_spider::{forbidden_domain, is_forbidden_ip};
use rgaa_storage::{legacy_org_id, OrganizationRow, Repository, StorageError};

use crate::AppState;

pub const ADMIN_SCOPE: &str = "admin:*";
pub const AUDIT_SCOPE: &str = "audit:write";
pub const COMPTE_SCOPE: &str = "compte:write";
pub const BOOTSTRAP_SECRET_ENV: &str = "RGAA_BOOTSTRAP_SECRET";

fn default_domains() -> Vec<rgaa_core::AuditDomain> {
    vec![rgaa_core::AuditDomain::A11y]
}

/// Identity carried from authentication to every handler.
///
/// `org_id` is the tenant boundary: no handler may read or write a row whose
/// owner differs from it. `key_id` is `nil` for the bootstrap secret, which
/// is not a stored key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthContext {
    pub org_id: Uuid,
    pub key_id: Uuid,
    pub scopes: Vec<String>,
}

impl AuthContext {
    #[must_use]
    pub fn has_scope(&self, required: &str) -> bool {
        self.scopes
            .iter()
            .any(|s| s == required || s == "*" || (required == ADMIN_SCOPE && s == ADMIN_SCOPE))
    }
}

/// State for [`auth_middleware`]: which validator to use and which scope the
/// route requires.
#[derive(Clone)]
pub struct AuthState {
    pub validator: Arc<dyn ApiKeyValidator>,
    pub required_scope: &'static str,
}

#[must_use]
pub fn audit_auth(validator: Arc<dyn ApiKeyValidator>) -> AuthState {
    AuthState {
        validator,
        required_scope: AUDIT_SCOPE,
    }
}

#[must_use]
pub fn compte_auth(validator: Arc<dyn ApiKeyValidator>) -> AuthState {
    AuthState {
        validator,
        required_scope: COMPTE_SCOPE,
    }
}

#[must_use]
pub fn admin_auth(validator: Arc<dyn ApiKeyValidator>) -> AuthState {
    AuthState {
        validator,
        required_scope: ADMIN_SCOPE,
    }
}

#[derive(Deserialize)]
pub struct AuditRequest {
    pub url: String,
    #[serde(default)]
    pub compte_id: Option<Uuid>,
    /// Scope of the audit; absent means the full 106-criterion audit.
    #[serde(default)]
    pub audit_type: AuditType,
    #[serde(default = "default_domains")]
    pub domains: Vec<rgaa_core::AuditDomain>,
}

#[derive(Serialize)]
pub struct AuditResponse {
    pub audit_id: String,
    pub url: String,
    pub navigateur_audit: Option<String>,
    pub taux_global: f64,
    pub coverage_percent: f64,
    pub automatic_verdict_coverage_percent: f64,
    pub test_evidence_coverage_percent: f64,
    pub verified_compliance_percent: f64,
    pub etat_conformite: String,
    pub audit_complete: bool,
    /// Scope actually evaluated, echoed from the audit result.
    pub audit_type: AuditType,
    /// Mandatory disclaimer for a partial audit; `null` for a full audit.
    pub audit_notice: Option<String>,
    pub passed: usize,
    pub failed: usize,
    pub na: usize,
    pub domain_observations: Vec<rgaa_core::DomainObservation>,
}

impl From<AuditResult> for AuditResponse {
    fn from(result: AuditResult) -> Self {
        Self {
            audit_id: result.audit_id,
            url: result.url,
            navigateur_audit: result.navigateur_audit,
            taux_global: result.taux_global,
            coverage_percent: result.coverage_percent,
            automatic_verdict_coverage_percent: result.automatic_verdict_coverage_percent,
            test_evidence_coverage_percent: result.test_evidence_coverage_percent,
            verified_compliance_percent: result.verified_compliance_percent,
            etat_conformite: result.etat_conformite,
            audit_complete: result.audit_complete,
            audit_type: result.audit_type,
            audit_notice: result.audit_type.partial_notice().map(str::to_owned),
            passed: result.passed,
            failed: result.failed,
            na: result.na,
            domain_observations: result.domain_observations,
        }
    }
}

#[derive(Serialize)]
pub struct CriteriaResponse {
    pub id: String,
    pub title: String,
    pub classification: String,
}

/// `POST /audit` — deprecated and not licence-checked (#87), but authenticated
/// and tenant-scoped: an unauthenticated caller can no longer spend LLM
/// budget, and one tenant cannot read another's result through this route.
pub async fn run_audit(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Json(payload): Json<AuditRequest>,
) -> Result<Json<AuditResponse>, StatusCode> {
    validate_audit_url(&payload.url).await?;
    let config = CrawlConfig {
        audit_type: payload.audit_type,
        domains: payload.domains,
        ..CrawlConfig::default()
    };
    let result = state
        .orchestrator
        .run_crawl_and_audit(&payload.url, &config)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Evaluation is storage-free in the API; persist once under the caller's
    // organization so no intermediate page result enters the legacy tenant.
    state
        .storage
        .save_audit_for_org_and_compte(auth.org_id, payload.compte_id, &result)
        .await
        .map_err(map_storage_error)?;

    if let Some(storage) = state
        .storage
        .get_audit_for_org(auth.org_id, &result.audit_id)
        .await
        .ok()
        .flatten()
    {
        return Ok(Json(AuditResponse::from(storage)));
    }

    Ok(Json(AuditResponse::from(result)))
}

/// `GET /audit/:id` — deprecated and not licence-checked (#87), but now
/// authenticated and tenant-scoped. Another tenant's id is a 404.
pub async fn get_audit(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(audit_id): Path<String>,
) -> Result<Json<AuditResponse>, StatusCode> {
    state
        .storage
        .get_audit_for_org(auth.org_id, &audit_id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map(|r| Json(AuditResponse::from(r)))
        .ok_or(StatusCode::NOT_FOUND)
}

pub async fn list_criteria() -> Json<Vec<CriteriaResponse>> {
    let criteria = RgaaCriteria::all()
        .iter()
        .map(|c| CriteriaResponse {
            id: c.id.to_string(),
            title: c.title.to_string(),
            classification: format!("{:?}", c.classification),
        })
        .collect();
    Json(criteria)
}

pub async fn health() -> &'static str {
    "OK"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_response_from_audit_result() {
        let result = AuditResult {
            audit_id: "test-id".to_string(),
            navigateur_audit: Some("obscura 0.2.4".to_string()),
            url: "https://example.com".to_string(),
            pages: vec![],
            site_criteria: Vec::new(),
            total_criteria: 106,
            passed: 50,
            failed: 10,
            na: 46,
            overall_compliance: 83.33,
            taux_global: 83.33,
            coverage_percent: 56.6,
            automatic_verdict_coverage_percent: 0.0,
            test_evidence_coverage_percent: 0.0,
            verified_compliance_percent: 0.0,
            etat_conformite: "partielle".to_string(),
            duration_ms: 1000,
            audit_complete: false,
            audit_type: rgaa_core::AuditType::Complet,
            domain_observations: Vec::new(),
        };

        let response = AuditResponse::from(result.clone());
        assert_eq!(response.audit_id, result.audit_id);
        assert_eq!(response.url, result.url);
        assert_eq!(response.taux_global, result.taux_global);
        assert_eq!(response.passed, result.passed);
        assert_eq!(response.failed, result.failed);
        assert_eq!(response.na, result.na);
        assert_eq!(response.audit_type, AuditType::Complet);
        assert_eq!(response.audit_notice, None);
        assert_eq!(response.navigateur_audit.as_deref(), Some("obscura 0.2.4"));
    }

    #[test]
    fn partial_audit_exposes_the_mandatory_notice() {
        let mut result = AuditResult {
            audit_id: "test-id".to_string(),
            navigateur_audit: None,
            url: "https://example.com".to_string(),
            pages: vec![],
            site_criteria: Vec::new(),
            total_criteria: 25,
            passed: 25,
            failed: 0,
            na: 0,
            overall_compliance: 100.0,
            taux_global: 100.0,
            coverage_percent: 100.0,
            automatic_verdict_coverage_percent: 0.0,
            test_evidence_coverage_percent: 0.0,
            verified_compliance_percent: 0.0,
            etat_conformite: "audit partiel".to_string(),
            duration_ms: 1000,
            audit_complete: true,
            audit_type: rgaa_core::AuditType::Rapide,
            domain_observations: Vec::new(),
        };
        let response = AuditResponse::from(result.clone());
        assert_eq!(
            response.audit_notice.as_deref(),
            Some("audit partiel, ne vaut pas déclaration de conformité")
        );

        result.audit_type = rgaa_core::AuditType::Complementaire;
        assert!(AuditResponse::from(result).audit_notice.is_some());
    }

    #[test]
    fn unknown_or_foreign_account_is_a_client_error_not_a_500() {
        // `run_audit` persists through this mapping: a `compte_id` refused by
        // the (org_id, compte_id) FK surfaces as NotFound, never a 500.
        assert_eq!(
            map_storage_error(StorageError::NotFound("compte".into())),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            map_storage_error(StorageError::Conflict("audit".into())),
            StatusCode::CONFLICT
        );
    }

    #[test]
    fn audit_request_accepts_explicit_scope_and_defaults_to_complet() {
        let rapide: AuditRequest =
            serde_json::from_str(r#"{"url":"https://example.test","audit_type":"rapide"}"#)
                .unwrap();
        assert_eq!(rapide.audit_type, AuditType::Rapide);

        let implicit: AuditRequest =
            serde_json::from_str(r#"{"url":"https://example.test"}"#).unwrap();
        assert_eq!(implicit.audit_type, AuditType::Complet);

        assert!(serde_json::from_str::<AuditRequest>(
            r#"{"url":"https://example.test","audit_type":"inconnu"}"#
        )
        .is_err());
    }
}

// Bundle request/response types
#[derive(Deserialize)]
pub struct CreateBundleRequest {
    pub bundle: AuditBundle,
    #[serde(default)]
    pub compte_id: Option<Uuid>,
}

#[derive(Serialize)]
pub struct BundleResponse {
    pub audit_id: String,
    pub schema_version: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Deserialize)]
pub struct ListBundlesQuery {
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

#[derive(Serialize)]
pub struct ListBundlesResponse {
    pub bundles: Vec<BundleSummary>,
}

#[derive(Serialize)]
pub struct BundleSummary {
    pub audit_id: String,
    pub url: String,
    pub schema_version: String,
    pub status: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Deserialize)]
pub struct ListFindingsQuery {
    pub audit_id: String,
    pub status: Option<String>,
    pub severity: Option<String>,
    pub rule: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

#[derive(Serialize)]
pub struct FindingsResponse {
    pub findings: Vec<rgaa_storage::FindingRow>,
}

#[derive(Deserialize)]
pub struct PolicyEvaluateRequest {
    pub bundle: AuditBundle,
    pub baseline_audit_id: Option<String>,
}

#[derive(Serialize)]
pub struct PolicyEvaluateResponse {
    pub passed: bool,
    pub failures: Vec<rgaa_remediation::PolicyFailure>,
    pub warnings: Vec<rgaa_remediation::PolicyWarning>,
    pub counts: rgaa_remediation::PolicyCounts,
}

/// Validates the Bearer key of a request and returns the caller's identity.
///
/// A seam rather than a direct `Repository` call so route wiring and tenant
/// isolation can be tested without Postgres. Production uses
/// [`StorageApiKeys`].
#[async_trait::async_trait]
pub trait ApiKeyValidator: Send + Sync {
    /// `Some(context)` only when `key` is live, carries `required_scope` and
    /// belongs to an organization. The context is what handlers use to scope
    /// every read and write — a bare `bool` cannot express ownership.
    async fn authenticate(&self, key: &str, required_scope: &str) -> Option<AuthContext>;
}

/// The `api_keys` table plus the one-shot bootstrap secret, through
/// [`Repository`].
pub struct StorageApiKeys {
    storage: Arc<dyn rgaa_storage::Storage>,
    bootstrap_secret: Option<String>,
}

impl StorageApiKeys {
    #[must_use]
    pub fn new(storage: Arc<dyn rgaa_storage::Storage>) -> Self {
        Self::with_bootstrap(
            storage,
            std::env::var(BOOTSTRAP_SECRET_ENV)
                .ok()
                .filter(|s| !s.is_empty()),
        )
    }

    /// Injectable bootstrap secret for tests; production uses [`Self::new`],
    /// which reads `RGAA_BOOTSTRAP_SECRET`. An absent secret means the
    /// bootstrap path is simply disabled — there is no built-in default.
    #[must_use]
    pub fn with_bootstrap(
        storage: Arc<dyn rgaa_storage::Storage>,
        bootstrap_secret: Option<String>,
    ) -> Self {
        Self {
            storage,
            bootstrap_secret,
        }
    }
}

/// Constant-time comparison of secrets, so a wrong bootstrap secret does not
/// leak its length or prefix through response timing.
#[must_use]
pub fn secret_matches(provided: &str, configured: &str) -> bool {
    let a = provided.as_bytes();
    let b = configured.as_bytes();
    // HMAC/tag comparisons in `subtle` require equal lengths; hash both first
    // so the comparison itself is length-independent.
    use sha2::{Digest, Sha256};
    let ha = Sha256::digest(a);
    let hb = Sha256::digest(b);
    bool::from(ha.ct_eq(&hb))
}

/// Bootstrap is usable only while no admin key has ever been issued.
#[must_use]
pub fn bootstrap_allowed(expected: Option<&str>, provided: &str, consumed: bool) -> bool {
    if consumed {
        return false;
    }
    expected.is_some_and(|secret| secret_matches(provided, secret))
}

#[async_trait::async_trait]
impl ApiKeyValidator for StorageApiKeys {
    async fn authenticate(&self, key: &str, required_scope: &str) -> Option<AuthContext> {
        let repo = Repository::new(self.storage.pool());
        if required_scope == ADMIN_SCOPE
            && bootstrap_allowed(
                self.bootstrap_secret.as_deref(),
                key,
                matches!(repo.bootstrap_consumed().await, Ok(true) | Err(_)),
            )
        {
            return Some(AuthContext {
                org_id: legacy_org_id(),
                key_id: Uuid::nil(),
                scopes: vec![ADMIN_SCOPE.to_string()],
            });
        }

        match repo.validate_api_key(key, required_scope).await {
            Ok(Some(row)) => Some(AuthContext {
                org_id: row.org_id,
                key_id: row.id,
                scopes: row.scopes,
            }),
            Ok(None) => None,
            Err(e) => {
                // Refused (401) either way, but a DB outage must not look
                // like a wrong key in the logs.
                tracing::error!(error = %e, "API key validation failed");
                None
            }
        }
    }
}

/// Authenticates the Bearer key, then inserts the resulting [`AuthContext`]
/// into the request so downstream handlers can scope their storage calls.
pub async fn auth_middleware(
    State(state): State<AuthState>,
    headers: HeaderMap,
    mut request: axum::http::Request<axum::body::Body>,
    next: axum::middleware::Next,
) -> Result<axum::response::Response, StatusCode> {
    let api_key = headers
        .get("authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "));

    if let Some(key) = api_key {
        if let Some(context) = state
            .validator
            .authenticate(key, state.required_scope)
            .await
        {
            request.extensions_mut().insert(context);
            return Ok(next.run(request).await);
        }
    }

    Err(StatusCode::UNAUTHORIZED)
}

fn map_storage_error(error: StorageError) -> StatusCode {
    match error {
        StorageError::NotFound(_) => StatusCode::NOT_FOUND,
        StorageError::Conflict(_) => StatusCode::CONFLICT,
        StorageError::InvalidAuditId => StatusCode::BAD_REQUEST,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

// ---- outbound URL guard (SSRF) -------------------------------------------

/// Longest URL accepted for an audit. Longer values are refused before any
/// DNS lookup or crawl work.
pub const MAX_AUDIT_URL_LEN: usize = rgaa_orchestrator::egress::MAX_AUDIT_URL_LEN;

/// `true` for every address that must never be reached from an audit: loopback,
/// RFC1918 and unique-local, link-local (which includes the 169.254.169.254
/// cloud metadata endpoint), unspecified, multicast, CGNAT, benchmarking and
/// IPv4-mapped/6to4/NAT64 encodings of any of those.
/// Validates a URL that the server itself will fetch (legacy `/audit` and
/// every URL of `/v1/batches`). Rejects anything but plain http(s), strips
/// userinfo, and resolves the host to refuse private/loopback/link-local/
/// metadata targets. Resolution is part of validation: a hostname that does
/// not resolve is refused rather than handed to the crawler.
///
/// This is a 400, not a 500: the caller supplied an unreachable or forbidden
/// target. A `url::Url` parse failure is the same class of user error.
pub async fn validate_audit_url(raw: &str) -> Result<(), StatusCode> {
    rgaa_orchestrator::egress::validate_audit_url(raw)
        .await
        .map_err(|_| StatusCode::BAD_REQUEST)
}

// ---- incoming bundle validation ------------------------------------------

pub const MAX_BUNDLE_ID_LEN: usize = 256;
pub const MAX_SCHEMA_VERSION_LEN: usize = 64;
pub const MAX_BUNDLE_FINDINGS: usize = 10_000;
pub const MAX_BUNDLE_CHECKPOINTS: usize = 10_000;

/// Structural validation for an uploaded [`AuditBundle`]. The stored id stays
/// a caller-chosen string (text primary key), but it must be a usable,
/// finite identifier rather than an empty or control-character value that
/// would break paths and logs.
pub fn validate_bundle(bundle: &AuditBundle) -> Result<(), StatusCode> {
    if bundle
        .summary
        .passed
        .checked_add(bundle.summary.failed)
        .is_none()
    {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let id = bundle.audit_id.as_str();
    if id.is_empty()
        || id.len() > MAX_BUNDLE_ID_LEN
        || id.chars().any(|c| c.is_control())
        || bundle.schema_version.is_empty()
        || bundle.schema_version.len() > MAX_SCHEMA_VERSION_LEN
        || bundle.schema_version.chars().any(char::is_control)
        || bundle.url.is_empty()
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if bundle.findings.len() > MAX_BUNDLE_FINDINGS
        || bundle.checkpoints.len() > MAX_BUNDLE_CHECKPOINTS
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if bundle
        .findings
        .iter()
        .any(|f| f.id.is_empty() || f.id.chars().any(char::is_control))
        || bundle
            .checkpoints
            .iter()
            .any(|c| c.checkpoint_id.is_empty() || c.checkpoint_id.chars().any(char::is_control))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    // (audit_id, finding_id) and (audit_id, checkpoint_id) are unique keys; a
    // duplicate in one request would make the upsert order-dependent.
    let mut finding_ids = std::collections::HashSet::with_capacity(bundle.findings.len());
    if !bundle
        .findings
        .iter()
        .all(|f| finding_ids.insert(f.id.as_str()))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut checkpoint_ids = std::collections::HashSet::with_capacity(bundle.checkpoints.len());
    if !bundle
        .checkpoints
        .iter()
        .all(|c| checkpoint_ids.insert(c.checkpoint_id.as_str()))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(())
}

// Bundle handlers
pub async fn create_audit_bundle(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Json(payload): Json<CreateBundleRequest>,
) -> Result<Json<BundleResponse>, StatusCode> {
    validate_bundle(&payload.bundle)?;
    state
        .storage
        .put_bundle_for_org_and_compte(auth.org_id, payload.compte_id, &payload.bundle)
        .await
        .map_err(map_storage_error)?;

    Ok(Json(BundleResponse {
        audit_id: payload.bundle.audit_id.clone(),
        schema_version: payload.bundle.schema_version.clone(),
        created_at: chrono::Utc::now(),
    }))
}

/// Saves a complete pipeline result under the authenticated organization's scope.
pub async fn create_audit_result(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Json(audit): Json<AuditResult>,
) -> Result<Json<AuditResult>, StatusCode> {
    Uuid::parse_str(&audit.audit_id).map_err(|_| StatusCode::BAD_REQUEST)?;
    state
        .storage
        .save_audit_for_org(auth.org_id, &audit)
        .await
        .map_err(map_storage_error)?;
    Ok(Json(audit))
}

/// Reads a complete result; foreign-organization ids are indistinguishable from misses.
pub async fn get_audit_result(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> Result<Json<AuditResult>, StatusCode> {
    state
        .storage
        .get_audit_for_org(auth.org_id, &id)
        .await
        .map_err(map_storage_error)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

pub async fn list_audit_results(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Query(query): Query<ListBundlesQuery>,
) -> Result<Json<Vec<rgaa_storage::AuditSummary>>, StatusCode> {
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let offset = query.offset.unwrap_or(0);
    let rows = state
        .storage
        .list_audits_for_org(auth.org_id, limit, offset)
        .await
        .map_err(map_storage_error)?;
    Ok(Json(rows))
}

pub async fn get_audit_bundle(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> Result<Json<AuditBundle>, StatusCode> {
    state
        .storage
        .get_bundle_for_org(auth.org_id, &id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

pub async fn list_audit_bundles(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Query(query): Query<ListBundlesQuery>,
) -> Result<Json<ListBundlesResponse>, StatusCode> {
    let limit = query.limit.unwrap_or(50);
    let offset = query.offset.unwrap_or(0);

    let rows = state
        .storage
        .list_audits_for_org(auth.org_id, limit, offset)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let bundles = rows
        .into_iter()
        .map(|row| BundleSummary {
            audit_id: row.id.to_string(),
            url: row.url,
            schema_version: "1.0".to_string(),
            status: if row.etat_conformite == "totale" {
                "passed"
            } else if row.etat_conformite == "incomplet" || row.etat_conformite == "partielle" {
                "needs_review"
            } else {
                "failed"
            }
            .to_string(),
            created_at: row.created_at,
        })
        .collect();

    Ok(Json(ListBundlesResponse { bundles }))
}

pub async fn delete_audit_bundle(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<String>,
) -> Result<StatusCode, StatusCode> {
    // Audit ids are caller-chosen TEXT, not UUIDs. Parsing here used to
    // reject ids that were perfectly valid in storage.
    state
        .storage
        .delete_audit_for_org(auth.org_id, &id)
        .await
        .map_err(map_storage_error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_findings(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Query(query): Query<ListFindingsQuery>,
) -> Result<Json<FindingsResponse>, StatusCode> {
    let audit_id = query.audit_id.as_str();
    let limit = query.limit.unwrap_or(100) as i64;
    let offset = query.offset.unwrap_or(0) as i64;

    let repo = Repository::new(state.storage.pool());
    let findings = repo
        .list_findings_for_org(
            auth.org_id,
            audit_id,
            query.status.as_deref(),
            query.severity.as_deref(),
            query.rule.as_deref(),
            limit,
            offset,
        )
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(FindingsResponse { findings }))
}

pub async fn evaluate_policy(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Json(payload): Json<PolicyEvaluateRequest>,
) -> Result<Json<PolicyEvaluateResponse>, StatusCode> {
    validate_bundle(&payload.bundle)?;
    let policy = RemediationPolicy::default();
    let baseline = if let Some(baseline_id) = payload.baseline_audit_id {
        // Text ids again: no UUID parsing. A baseline from another tenant is
        // simply not found and policy evaluation proceeds without it.
        state
            .storage
            .get_bundle_for_org(auth.org_id, &baseline_id)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    } else {
        None
    };

    let result = policy.evaluate(&payload.bundle, baseline.as_ref());
    Ok(Json(PolicyEvaluateResponse {
        passed: result.passed,
        failures: result.failures,
        warnings: result.warnings,
        counts: result.counts,
    }))
}

// ---- admin API ------------------------------------------------------------

#[derive(Deserialize)]
pub struct CreateOrganizationRequest {
    pub name: String,
    #[serde(default = "default_plan")]
    pub plan: String,
}

fn default_plan() -> String {
    "free".to_string()
}

#[derive(Serialize)]
pub struct OrganizationResponse {
    pub id: Uuid,
    pub name: String,
    pub plan: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

impl From<OrganizationRow> for OrganizationResponse {
    fn from(row: OrganizationRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            plan: row.plan,
            created_at: row.created_at,
        }
    }
}

#[derive(Serialize)]
pub struct ListOrganizationsResponse {
    pub organizations: Vec<OrganizationResponse>,
}

#[derive(Deserialize)]
pub struct IssueKeyRequest {
    pub name: String,
    pub scopes: Vec<String>,
    #[serde(default)]
    pub expires_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Serialize)]
pub struct IssuedKeyResponse {
    pub id: Uuid,
    pub org_id: Uuid,
    pub name: String,
    pub scopes: Vec<String>,
    /// Plaintext key, shown exactly once. The database only stores its hash.
    pub key: String,
    pub expires_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// `POST /v1/admin/organizations` — requires `admin:*`.
pub async fn create_organization(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthContext>,
    Json(payload): Json<CreateOrganizationRequest>,
) -> Result<(StatusCode, Json<OrganizationResponse>), StatusCode> {
    let name = payload.name.trim();
    if name.is_empty() || name.len() > 256 || payload.plan.len() > 64 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let repo = Repository::new(state.storage.pool());
    let row = repo
        .create_organization(name, &payload.plan)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(row.into())))
}

/// `GET /v1/admin/organizations` — requires `admin:*`.
pub async fn list_organizations(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthContext>,
) -> Result<Json<ListOrganizationsResponse>, StatusCode> {
    let repo = Repository::new(state.storage.pool());
    let organizations = repo
        .list_organizations()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .into_iter()
        .map(OrganizationResponse::from)
        .collect();
    Ok(Json(ListOrganizationsResponse { organizations }))
}

/// `POST /v1/admin/organizations/:org_id/keys` — requires `admin:*`.
pub async fn issue_api_key(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(org_id): Path<Uuid>,
    Json(payload): Json<IssueKeyRequest>,
) -> Result<(StatusCode, Json<IssuedKeyResponse>), StatusCode> {
    let name = payload.name.trim();
    if name.is_empty()
        || name.len() > 256
        || payload.scopes.is_empty()
        || payload.scopes.iter().any(|s| s.is_empty() || s.len() > 64)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if payload
        .expires_at
        .is_some_and(|expires_at| expires_at <= chrono::Utc::now())
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let repo = Repository::new(state.storage.pool());
    if !repo
        .organization_exists(org_id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    {
        return Err(StatusCode::NOT_FOUND);
    }
    let bootstrap_claim = auth.key_id.is_nil();
    let issued = if bootstrap_claim {
        repo.create_bootstrap_api_key_for_org(org_id, name, &payload.scopes, payload.expires_at)
            .await
    } else {
        repo.create_api_key_for_org(org_id, name, &payload.scopes, payload.expires_at)
            .await
    };
    let (id, key) = issued.map_err(|error| {
        if bootstrap_claim
            && error
                .to_string()
                .contains("bootstrap secret was already consumed")
        {
            StatusCode::CONFLICT
        } else {
            tracing::error!(error = %error, "failed to issue API key");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    })?;
    Ok((
        StatusCode::CREATED,
        Json(IssuedKeyResponse {
            id,
            org_id,
            name: name.to_string(),
            scopes: payload.scopes,
            key,
            expires_at: payload.expires_at,
        }),
    ))
}

/// `DELETE /v1/admin/keys/:key_id` — requires `admin:*`.
pub async fn revoke_api_key(
    State(state): State<AppState>,
    Extension(_auth): Extension<AuthContext>,
    Path(key_id): Path<Uuid>,
) -> Result<StatusCode, StatusCode> {
    let repo = Repository::new(state.storage.pool());
    if repo
        .revoke_api_key(key_id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

#[cfg(test)]
mod security_tests {
    use super::*;
    use rgaa_core::AuditConfig;

    #[test]
    fn scopes_are_checked_with_admin_wildcard() {
        let ctx = AuthContext {
            org_id: legacy_org_id(),
            key_id: Uuid::nil(),
            scopes: vec![ADMIN_SCOPE.to_string()],
        };
        assert!(ctx.has_scope(ADMIN_SCOPE));
        assert!(!ctx.has_scope(AUDIT_SCOPE));
        let wildcard = AuthContext {
            scopes: vec!["*".to_string()],
            ..ctx
        };
        assert!(wildcard.has_scope(ADMIN_SCOPE));
        assert!(wildcard.has_scope(AUDIT_SCOPE));
    }

    #[test]
    fn bootstrap_secret_is_compared_in_constant_time_and_is_one_shot() {
        assert!(secret_matches("secret-a", "secret-a"));
        assert!(!secret_matches("secret-a", "secret-b"));
        assert!(!secret_matches("a", "a-longer-secret"));
        assert!(bootstrap_allowed(Some("s3cret"), "s3cret", false));
        assert!(!bootstrap_allowed(Some("s3cret"), "wrong", false));
        assert!(!bootstrap_allowed(None, "s3cret", false));
        assert!(!bootstrap_allowed(Some("s3cret"), "s3cret", true));
    }

    #[test]
    fn forbidden_ip_set_covers_loopback_private_linklocal_and_metadata() {
        for ip in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.5.4",
            "192.168.1.1",
            "169.254.169.254", // cloud metadata
            "100.64.0.1",      // CGNAT
            "198.18.0.1",      // benchmarking
            "0.0.0.0",
            "224.0.0.1",
            "240.0.0.1",
            "::1",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1", // IPv4-mapped loopback
            "2002:7f00:1::1",   // 6to4 loopback
        ] {
            assert!(is_forbidden_ip(ip.parse().unwrap()), "{ip} must be blocked");
        }
        for ip in ["93.184.216.34", "2606:4700::1111"] {
            assert!(
                !is_forbidden_ip(ip.parse().unwrap()),
                "{ip} must be allowed"
            );
        }
    }

    #[test]
    fn hostnames_that_only_resolve_locally_are_blocked_by_name() {
        for host in [
            "localhost",
            "foo.localhost",
            "printer.local",
            "service.internal",
            "metadata.google.internal",
        ] {
            assert!(forbidden_domain(host), "{host} must be blocked");
        }
        assert!(!forbidden_domain("example.org"));
    }

    #[tokio::test]
    async fn audit_url_guard_rejects_non_http_and_local_targets() {
        for url in [
            "file:///etc/passwd",
            "ftp://example.org/file",
            "https://user:pass@example.org/",
            "http://127.0.0.1:8080/",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]/",
            "http://localhost/",
            "not a url",
        ] {
            assert_eq!(
                validate_audit_url(url).await,
                Err(StatusCode::BAD_REQUEST),
                "{url} must be refused"
            );
        }
    }

    fn test_bundle() -> AuditBundle {
        let mut bundle =
            AuditBundle::new("text-id", "https://example.test", AuditConfig::default());
        bundle.schema_version = "1.0".to_string();
        bundle
    }

    #[test]
    fn bundle_validation_accepts_a_plain_bundle() {
        assert_eq!(validate_bundle(&test_bundle()), Ok(()));
    }

    #[test]
    fn bundle_validation_rejects_overflowing_summary_total() {
        let mut bundle = test_bundle();
        bundle.summary.passed = usize::MAX;
        bundle.summary.failed = 1;

        assert_eq!(
            validate_bundle(&bundle),
            Err(StatusCode::UNPROCESSABLE_ENTITY)
        );
    }

    #[test]
    fn bundle_validation_accepts_maximum_representable_summary_total() {
        let mut bundle = test_bundle();
        bundle.summary.passed = usize::MAX;

        assert_eq!(validate_bundle(&bundle), Ok(()));
    }

    #[test]
    fn bundle_validation_rejects_control_characters_and_duplicate_children() {
        use rgaa_core::{CheckpointResult, CriterionStatus, Finding};
        let mut bundle = test_bundle();
        bundle.audit_id = "bad\nid".to_string();
        assert_eq!(validate_bundle(&bundle), Err(StatusCode::BAD_REQUEST));

        let mut bundle = test_bundle();
        bundle.audit_id = String::new();
        assert_eq!(validate_bundle(&bundle), Err(StatusCode::BAD_REQUEST));

        let mut bundle = test_bundle();
        let finding = Finding::new("f1");
        bundle.findings.push(finding.clone());
        bundle.findings.push(finding);
        assert_eq!(validate_bundle(&bundle), Err(StatusCode::BAD_REQUEST));

        let mut bundle = test_bundle();
        let cp = CheckpointResult {
            checkpoint_id: "cp-1".into(),
            criterion_id: "1.1".into(),
            status: CriterionStatus::Fail,
            evidence: Vec::new(),
            summary: "nope".into(),
        };
        bundle.checkpoints.push(cp.clone());
        bundle.checkpoints.push(cp);
        assert_eq!(validate_bundle(&bundle), Err(StatusCode::BAD_REQUEST));
    }
}
