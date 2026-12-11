//! Multi-URL batch audits over REST (#167): create a batch, poll its
//! per-URL progress, read the aggregated result.
//!
//! A batch outlives the request that created it — a 1000-URL batch takes
//! hours, far past any HTTP timeout — so creation only records the batch
//! and returns its id; the audits run on a detached task that reports each
//! URL's outcome back into the store as it lands.
//!
//! The fan-out itself is [`rgaa_orchestrator::Orchestrator::run_batch_observed`],
//! not a second scheduler living here: this module owns batch *state*, the
//! orchestrator owns batch *execution* and its concurrency bound.

use async_trait::async_trait;
use axum::{
    extract::{Extension, Path, State},
    http::{HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use tokio::sync::Semaphore;

use rgaa_core::{AuditResult, AuditType, CrawlConfig};
use rgaa_license::{Feature, LicenseGate};
use rgaa_orchestrator::Orchestrator;
use uuid::Uuid;

/// How long a batch stays readable after creation. Batch records hold every
/// audit summary in the lot, so they are kept bounded by age rather than
/// forever; 24h is the window the API contract promises (#167).
pub const BATCH_TTL_HOURS: i64 = 24;

/// Refused above this many URLs in one batch. Matches the pipeline's own
/// documented operating point (#42: 1000-audit batches) — a request for
/// more would be accepted and then never finish inside its own TTL.
pub const MAX_BATCH_URLS: usize = 1000;

/// Upper bound on outcomes waiting for the store writer. One result is
/// emitted per submitted URL, so this retains even a full batch during a
/// temporary store stall.
pub const BATCH_RESULT_CHANNEL_CAPACITY: usize = MAX_BATCH_URLS;
const BATCH_RUNNER_LEASE: ChronoDuration = ChronoDuration::seconds(90);

/// Supplies "now". Injected rather than calling [`Utc::now`] directly so
/// expiry can be tested by moving the clock instead of sleeping 24 hours.
pub type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

/// Real wall clock, used everywhere outside tests.
#[must_use]
pub fn system_clock() -> Clock {
    Arc::new(Utc::now)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UrlState {
    Pending,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchState {
    Running,
    Completed,
    /// The batch could not be settled reliably — a store write failed, the
    /// result queue saturated, or a restart stranded it. `Failed` is never
    /// mistaken for a successful aggregation by the results endpoint.
    Failed,
}

/// One URL's slot in a batch. `audit_id` is the handle into the ordinary
/// audit storage, so a client can fetch the full `AuditResult` through the
/// existing endpoints without the batch record duplicating it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UrlProgress {
    /// Stable identity assigned from the URL's position in the submitted
    /// list. Outcomes are recorded against this, never against a URL string
    /// that a runner might normalise or repeat.
    #[serde(default)]
    pub item_id: usize,
    pub url: String,
    pub state: UrlState,
    pub audit_id: Option<String>,
    pub taux_global: Option<f64>,
    pub etat_conformite: Option<String>,
    pub error: Option<String>,
}

/// The whole persisted state of a batch. Deliberately one self-contained
/// serializable value: the store only has to round-trip it, and a
/// subscriber (#168's SSE stream / webhook) can diff two snapshots of it to
/// derive progress events without this module growing an event log.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchRecord {
    pub batch_id: String,
    /// Owner of the batch. Defaulted for records written before tenancy;
    /// every request through the real router overwrites it with the
    /// authenticated caller's organization.
    #[serde(default = "rgaa_storage::legacy_org_id")]
    pub org_id: uuid::Uuid,
    #[serde(default)]
    pub compte_id: Option<uuid::Uuid>,
    pub state: BatchState,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub config: CrawlConfig,
    pub urls: Vec<UrlProgress>,
    /// Set when the batch itself could not be settled (persistence failure,
    /// saturated result queue, restart reconciliation). Absent on healthy
    /// batches, including legacy records written before this field existed.
    #[serde(default)]
    pub error: Option<String>,
    /// Refreshed while a runner is alive so a rolling restart preserves it.
    #[serde(default)]
    pub runner_lease_until: Option<DateTime<Utc>>,
}

impl BatchRecord {
    /// Builds a fresh record with every URL pending and `expires_at` set
    /// from `now`, so the TTL is anchored to the injected clock rather than
    /// to wall time.
    #[must_use]
    pub fn new(
        batch_id: String,
        urls: Vec<String>,
        config: CrawlConfig,
        now: DateTime<Utc>,
    ) -> Self {
        Self {
            batch_id,
            org_id: rgaa_storage::legacy_org_id(),
            compte_id: None,
            state: BatchState::Running,
            created_at: now,
            expires_at: now + ChronoDuration::hours(BATCH_TTL_HOURS),
            config,
            urls: urls
                .into_iter()
                .enumerate()
                .map(|(item_id, url)| UrlProgress {
                    item_id,
                    url,
                    state: UrlState::Pending,
                    audit_id: None,
                    taux_global: None,
                    etat_conformite: None,
                    error: None,
                })
                .collect(),
            error: None,
            runner_lease_until: None,
        }
    }

    #[must_use]
    pub fn is_expired(&self, now: DateTime<Utc>) -> bool {
        now >= self.expires_at
    }

    /// Records one item's outcome against its stable `item_id`. Applied inside
    /// the store's update so two audits finishing at the same time cannot lose
    /// each other's write. The id, rather than the URL text, is the identity:
    /// a runner that normalises a URL still updates the right slot. Batch
    /// settlement happens only after the runner returns.
    pub fn record_outcome(&mut self, item_id: usize, outcome: Result<&AuditResult, &str>) {
        self.record_summary(
            item_id,
            outcome.map(|audit| {
                (
                    audit.audit_id.as_str(),
                    audit.taux_global,
                    audit.etat_conformite.as_str(),
                )
            }),
        );
    }

    fn record_summary(&mut self, item_id: usize, outcome: Result<(&str, f64, &str), &str>) {
        if let Some(slot) = self.urls.iter_mut().find(|u| u.item_id == item_id) {
            match outcome {
                Ok((audit_id, taux_global, etat_conformite)) => {
                    slot.state = UrlState::Completed;
                    slot.audit_id = Some(audit_id.to_owned());
                    slot.taux_global = Some(taux_global);
                    slot.etat_conformite = Some(etat_conformite.to_owned());
                }
                Err(e) => {
                    slot.state = UrlState::Failed;
                    slot.error = Some(e.to_string());
                }
            }
        }
    }

    /// Marks every still-pending URL failed and settles the batch. Needed
    /// because the orchestrator can fail before it ever reaches the per-URL
    /// fan-out (no browser, bad agent config): without this the batch would
    /// sit in `Running` until it expired, with no way for a client to tell it
    /// from a slow audit. Infrastructure failures pass `BatchState::Failed`;
    /// ordinary run failures pass `BatchState::Completed`.
    fn fail_pending_as(&mut self, error: &str, state: BatchState) {
        for slot in self
            .urls
            .iter_mut()
            .filter(|u| u.state == UrlState::Pending)
        {
            slot.state = UrlState::Failed;
            slot.error = Some(error.to_string());
        }
        self.state = state;
        self.error = Some(error.to_string());
        self.runner_lease_until = None;
    }

    /// Reconciliation after a restart: a batch left `Running` has no live
    /// task behind it, so it must never be polled as if it were still working.
    fn reconcile_after_restart(&mut self, error: &str, now: DateTime<Utc>) -> bool {
        if self.state != BatchState::Running
            || self.runner_lease_until.is_some_and(|lease| lease > now)
        {
            return false;
        }
        self.fail_pending_as(error, BatchState::Failed);
        true
    }
}

#[derive(Debug)]
pub struct BatchStoreError(pub String);

impl std::fmt::Display for BatchStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for BatchStoreError {}

/// Persistence seam for batch state.
///
/// `update` takes a mutator rather than a whole record so the backend can
/// serialize concurrent writes itself (the Postgres impl reads the row
/// `FOR UPDATE`); a read-then-write from the caller would drop outcomes
/// whenever two URLs of the same batch finished together.
#[async_trait]
// `for<'r>` on `mutate` is not decoration. Without it, `async_trait`'s
// desugaring ties the closure's `&mut BatchRecord` to the method's own
// `'async_trait` lifetime instead of making it higher-ranked, and the
// Postgres impl then cannot borrow the record again after calling
// `mutate` — "cannot borrow `record` as immutable because it is also
// borrowed as mutable", on code that is plainly sequential.
pub trait BatchStore: Send + Sync {
    /// Validates account ownership before quota is charged or work is queued.
    async fn account_belongs_to_org(
        &self,
        org_id: Uuid,
        compte_id: Uuid,
    ) -> Result<bool, BatchStoreError> {
        let _ = (org_id, compte_id);
        Ok(true)
    }
    async fn insert(&self, record: &BatchRecord) -> Result<(), BatchStoreError>;
    async fn load(&self, batch_id: &str) -> Result<Option<BatchRecord>, BatchStoreError>;
    async fn update(
        &self,
        batch_id: &str,
        mutate: &(dyn for<'r> Fn(&'r mut BatchRecord) + Send + Sync),
    ) -> Result<(), BatchStoreError>;
    /// All batches still marked `Running`. Used once at startup to settle
    /// batches whose detached task died with the previous process.
    async fn list_active(&self) -> Result<Vec<BatchRecord>, BatchStoreError>;
    /// Drops records whose `expires_at` has passed. Reclaims storage; it is
    /// not what enforces expiry — [`BatchRecord::is_expired`] is, on every
    /// read, so a batch is unreadable at T+24h whether or not a purge ran.
    async fn purge_expired(&self, now: DateTime<Utc>) -> Result<u64, BatchStoreError>;
}

/// Process-local store. Used by tests and by any deployment run without a
/// database; batch state does not survive a restart here, so production
/// wiring uses [`PostgresBatchStore`].
#[derive(Default)]
pub struct InMemoryBatchStore {
    records: Mutex<HashMap<String, BatchRecord>>,
}

impl InMemoryBatchStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, BatchRecord>> {
        // A panic inside a mutator would otherwise poison the map and take
        // down every later batch request; the map itself stays consistent
        // because mutators only ever edit one record they already hold.
        self.records.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[async_trait]
impl BatchStore for InMemoryBatchStore {
    async fn insert(&self, record: &BatchRecord) -> Result<(), BatchStoreError> {
        self.lock().insert(record.batch_id.clone(), record.clone());
        Ok(())
    }

    async fn load(&self, batch_id: &str) -> Result<Option<BatchRecord>, BatchStoreError> {
        Ok(self.lock().get(batch_id).cloned())
    }

    async fn update(
        &self,
        batch_id: &str,
        mutate: &(dyn for<'r> Fn(&'r mut BatchRecord) + Send + Sync),
    ) -> Result<(), BatchStoreError> {
        match self.lock().get_mut(batch_id) {
            Some(record) => {
                mutate(record);
                Ok(())
            }
            None => Err(BatchStoreError(format!("unknown batch {batch_id}"))),
        }
    }

    async fn list_active(&self) -> Result<Vec<BatchRecord>, BatchStoreError> {
        Ok(self
            .lock()
            .values()
            .filter(|r| r.state == BatchState::Running)
            .cloned()
            .collect())
    }

    async fn purge_expired(&self, now: DateTime<Utc>) -> Result<u64, BatchStoreError> {
        let mut records = self.lock();
        let before = records.len();
        records.retain(|_, r| !r.is_expired(now));
        Ok((before - records.len()) as u64)
    }
}

/// Postgres-backed store: the whole record as one JSONB document, with the
/// two fields the server queries on (`batch_id`, `expires_at`) lifted into
/// columns. The record's shape is owned by this module and read by nothing
/// else in SQL, so a column-per-field schema would only add migrations
/// every time a progress field is added.
pub struct PostgresBatchStore {
    pool: PgPool,
}

impl PostgresBatchStore {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn store_err(e: impl std::fmt::Display) -> BatchStoreError {
    BatchStoreError(e.to_string())
}

#[async_trait]
impl BatchStore for PostgresBatchStore {
    async fn account_belongs_to_org(
        &self,
        org_id: Uuid,
        compte_id: Uuid,
    ) -> Result<bool, BatchStoreError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM comptes_clients WHERE org_id = $1 AND id = $2)",
        )
        .bind(org_id)
        .bind(compte_id)
        .fetch_one(&self.pool)
        .await
        .map_err(store_err)
    }

    async fn insert(&self, record: &BatchRecord) -> Result<(), BatchStoreError> {
        let json = serde_json::to_value(record).map_err(store_err)?;
        sqlx::query(
            "INSERT INTO audit_batches (batch_id, record, org_id, compte_id, created_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&record.batch_id)
        .bind(json)
        .bind(record.org_id)
        .bind(record.compte_id)
        .bind(record.created_at)
        .bind(record.expires_at)
        .execute(&self.pool)
        .await
        .map_err(store_err)?;
        Ok(())
    }

    async fn load(&self, batch_id: &str) -> Result<Option<BatchRecord>, BatchStoreError> {
        let row: Option<(sqlx::types::Json<BatchRecord>,)> =
            sqlx::query_as("SELECT record FROM audit_batches WHERE batch_id = $1")
                .bind(batch_id)
                .fetch_optional(&self.pool)
                .await
                .map_err(store_err)?;
        Ok(row.map(|(r,)| r.0))
    }

    async fn update(
        &self,
        batch_id: &str,
        mutate: &(dyn for<'r> Fn(&'r mut BatchRecord) + Send + Sync),
    ) -> Result<(), BatchStoreError> {
        // `FOR UPDATE` inside the transaction: two URLs of the same batch
        // finishing concurrently would otherwise both read the pre-update
        // document and the second write would erase the first's progress.
        let mut tx = self.pool.begin().await.map_err(store_err)?;
        let row: Option<(sqlx::types::Json<BatchRecord>,)> =
            sqlx::query_as("SELECT record FROM audit_batches WHERE batch_id = $1 FOR UPDATE")
                .bind(batch_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(store_err)?;
        let Some((record,)) = row else {
            return Err(BatchStoreError(format!("unknown batch {batch_id}")));
        };
        let mut record = record.0;
        mutate(&mut record);
        let json = serde_json::to_value(&record).map_err(store_err)?;
        sqlx::query("UPDATE audit_batches SET record = $2 WHERE batch_id = $1")
            .bind(batch_id)
            .bind(json)
            .execute(&mut *tx)
            .await
            .map_err(store_err)?;
        tx.commit().await.map_err(store_err)?;
        Ok(())
    }

    async fn list_active(&self) -> Result<Vec<BatchRecord>, BatchStoreError> {
        // Query the JSONB document, not a gossip column: `state` lives only
        // inside `record`, and adding a synchronised column would need a
        // migration every time the record shape changed.
        let rows: Vec<(sqlx::types::Json<BatchRecord>,)> =
            sqlx::query_as("SELECT record FROM audit_batches WHERE record->>'state' = 'running'")
                .fetch_all(&self.pool)
                .await
                .map_err(store_err)?;
        Ok(rows.into_iter().map(|(r,)| r.0).collect())
    }

    async fn purge_expired(&self, now: DateTime<Utc>) -> Result<u64, BatchStoreError> {
        let result = sqlx::query("DELETE FROM audit_batches WHERE expires_at <= $1")
            .bind(now)
            .execute(&self.pool)
            .await
            .map_err(store_err)?;
        Ok(result.rows_affected())
    }
}

/// Executes the audits for a batch, reporting each URL's outcome as it
/// lands. A trait, not the concrete [`Orchestrator`], so the HTTP layer can
/// be tested end-to-end without a browser, an LLM, or a database.
#[async_trait]
pub trait BatchRunner: Send + Sync {
    async fn run(
        &self,
        org_id: Uuid,
        compte_id: Option<Uuid>,
        urls: Vec<String>,
        config: CrawlConfig,
        on_url: rgaa_orchestrator::BatchObserver,
    ) -> Result<(), String>;
}

/// Production runner: delegates straight to the existing batch pipeline and
/// its concurrency bound.
pub struct OrchestratorRunner {
    orchestrator: Arc<Orchestrator>,
}

impl OrchestratorRunner {
    #[must_use]
    pub fn new(orchestrator: Arc<Orchestrator>) -> Self {
        Self { orchestrator }
    }
}

#[async_trait]
impl BatchRunner for OrchestratorRunner {
    async fn run(
        &self,
        org_id: Uuid,
        compte_id: Option<Uuid>,
        urls: Vec<String>,
        config: CrawlConfig,
        on_url: rgaa_orchestrator::BatchObserver,
    ) -> Result<(), String> {
        self.orchestrator
            .run_batch_observed_for_org_and_compte(org_id, compte_id, &urls, &config, on_url)
            .await
            .map(|_| ())
    }
}

/// Everything the batch endpoints need, independent of [`crate::AppState`]
/// so the batch router can be built and served on its own.
#[derive(Clone)]
pub struct BatchService {
    store: Arc<dyn BatchStore>,
    runner: Arc<dyn BatchRunner>,
    clock: Clock,
    /// Meters `POST /v1/batches` at one unit per URL (#87). The route-level
    /// licence layer only checks access, because it cannot see the body.
    license: Arc<LicenseGate>,
    /// One permit = one whole batch fan-out. The orchestrator creates a fresh
    /// semaphore per batch, so without this shared gate two concurrent
    /// batches would each get the full audit budget and double the global
    /// load. Holding a permit for the batch's lifetime keeps total in-flight
    /// audits at the pipeline's own bound.
    run_slots: Arc<Semaphore>,
}

impl BatchService {
    /// `license` is required rather than defaulted: a service built without
    /// one would silently run batches unmetered. Tests that are not about
    /// licensing pass `Arc::new(LicenseGate::unrestricted())`.
    #[must_use]
    pub fn new(
        store: Arc<dyn BatchStore>,
        runner: Arc<dyn BatchRunner>,
        clock: Clock,
        license: Arc<LicenseGate>,
    ) -> Self {
        Self {
            store,
            runner,
            clock,
            license,
            run_slots: Arc::new(Semaphore::new(
                std::env::var("RGAA_BATCH_MAX_CONCURRENT_BATCHES")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .filter(|&v| v > 0 && v <= Semaphore::MAX_PERMITS)
                    .unwrap_or(1),
            )),
        }
    }

    /// Replaces the licence gate, so [`crate::build_app`] can guarantee the
    /// batch handler meters against the same gate as the route layer.
    #[must_use]
    pub fn with_license(mut self, license: Arc<LicenseGate>) -> Self {
        self.license = license;
        self
    }

    /// Overrides the number of simultaneous batch fan-outs. Primarily for
    /// tests that need to observe the gate; production uses the env-driven
    /// default of one, which keeps total audits within the pipeline bound.
    #[must_use]
    pub fn with_concurrent_batches(mut self, slots: usize) -> Self {
        self.run_slots = Arc::new(Semaphore::new(slots.clamp(1, Semaphore::MAX_PERMITS)));
        self
    }

    fn now(&self) -> DateTime<Utc> {
        (self.clock)()
    }

    /// Loads a batch, treating an expired one as absent.
    ///
    /// Expiry is enforced here rather than by a sweeper task: a sweeper that
    /// has not run yet (or died) would keep serving a batch past its
    /// advertised `expires_at`, and the 24h guarantee would then depend on
    /// the sweeper's liveness instead of on the record itself.
    async fn load_live(&self, batch_id: &str, org_id: Uuid) -> Result<BatchRecord, StatusCode> {
        let record = self
            .store
            .load(batch_id)
            .await
            .map_err(|e| {
                tracing::error!(batch_id, error = %e, "batch store read failed");
                StatusCode::INTERNAL_SERVER_ERROR
            })?
            .ok_or(StatusCode::NOT_FOUND)?;

        if record.org_id != org_id {
            return Err(StatusCode::NOT_FOUND);
        }
        if record.is_expired(self.now()) {
            // 410, not 404: the id was valid and the client's own poll loop
            // should stop rather than retry a batch that will never return.
            return Err(StatusCode::GONE);
        }
        Ok(record)
    }

    /// Settles batches left `Running` by a previous process. Their detached
    /// tasks died with it, so no outcome will ever arrive; leaving them
    /// `Running` makes clients poll until the 24h TTL instead of seeing a
    /// definitive failure. Call this once at startup, before serving traffic.
    /// A live batch can only exist after this returns, so reconciliation
    /// cannot race an in-flight audit of this process.
    pub async fn reconcile_stale(&self) -> Result<usize, BatchStoreError> {
        const REASON: &str = "server restarted before the batch finished";
        let now = self.now();
        let mut reconciled = 0;
        let mut failures = Vec::new();
        for record in self.store.list_active().await? {
            if record.is_expired(now) || record.runner_lease_until.is_some_and(|lease| lease > now)
            {
                continue;
            }
            let batch_id = record.batch_id.clone();
            let did_reconcile = std::sync::atomic::AtomicBool::new(false);
            match self
                .store
                .update(&batch_id, &|r| {
                    did_reconcile.store(
                        r.reconcile_after_restart(REASON, now),
                        std::sync::atomic::Ordering::Relaxed,
                    );
                })
                .await
            {
                Ok(()) => {
                    reconciled +=
                        usize::from(did_reconcile.load(std::sync::atomic::Ordering::Relaxed));
                }
                Err(e) => {
                    tracing::error!(batch_id, error = %e, "failed to reconcile stale batch");
                    failures.push(format!("{batch_id}: {e}"));
                }
            }
        }
        if !failures.is_empty() {
            return Err(BatchStoreError(format!(
                "failed to reconcile {} stale batches: {}",
                failures.len(),
                failures.join(", ")
            )));
        }
        Ok(reconciled)
    }
}

#[derive(Deserialize)]
pub struct CreateBatchRequest {
    pub urls: Vec<String>,
    #[serde(default)]
    pub compte_id: Option<Uuid>,
    /// Scope for every URL in the batch; overrides `config.audit_type`.
    #[serde(default)]
    pub audit_type: Option<AuditType>,
    #[serde(default)]
    pub config: Option<CrawlConfig>,
}

#[derive(Serialize)]
pub struct CreateBatchResponse {
    pub batch_id: String,
    pub state: BatchState,
    pub url_count: usize,
    pub expires_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct BatchStatusResponse {
    pub batch_id: String,
    pub state: BatchState,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub total: usize,
    pub completed: usize,
    pub failed: usize,
    pub pending: usize,
    /// Present when the batch infrastructure failed (store write, saturated
    /// queue, restart reconciliation), as opposed to individual audit errors.
    pub error: Option<String>,
    pub urls: Vec<UrlProgress>,
}

#[derive(Serialize)]
pub struct BatchResultsResponse {
    pub batch_id: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub audited: usize,
    pub failed: usize,
    /// Mean `taux_global` over the URLs that produced a result. `None` when
    /// every URL failed — an average of nothing is not zero conformity.
    pub taux_global_moyen: Option<f64>,
    pub error: Option<String>,
    pub urls: Vec<UrlProgress>,
}

/// Public because it appears in a public handler's return type; clients
/// only ever see it as `{"error": "..."}`.
#[derive(Serialize)]
pub struct ErrorBody {
    pub error: String,
}

fn bad_request(message: &str) -> (StatusCode, Json<ErrorBody>) {
    (
        StatusCode::BAD_REQUEST,
        Json(ErrorBody {
            error: message.to_string(),
        }),
    )
}

/// First repeated URL in submission order, so the client is told which entry
/// to remove instead of just "there is a duplicate somewhere".
fn first_duplicate(urls: &[String]) -> Option<&str> {
    let mut seen = HashSet::with_capacity(urls.len());
    urls.iter()
        .find(|url| !seen.insert(url.as_str()))
        .map(String::as_str)
}

/// Organization of the caller, or the legacy organization when the batch
/// router is served standalone (as the state-machine tests do). Through the
/// real app the `AuthContext` is always present.
fn batch_org(auth: &Option<Extension<crate::routes::AuthContext>>) -> uuid::Uuid {
    auth.as_ref()
        .map(|Extension(ctx)| ctx.org_id)
        .unwrap_or_else(rgaa_storage::legacy_org_id)
}

/// Licence headers computed by a handler that metered its own request.
///
/// The route-level licence layer runs before the handler and writes its own
/// (pre-consumption) `X-RateLimit-*` values over the response afterwards, so
/// a handler that consumes quota stashes the fresh values here and
/// [`restore_handler_license_headers`], layered outside the licence layer,
/// puts them back.
#[derive(Clone)]
struct HandlerLicenseHeaders(Vec<(&'static str, String)>);

fn set_license_headers(response: &mut Response, pairs: Vec<(&'static str, String)>) {
    for (name, value) in &pairs {
        if let Ok(value) = HeaderValue::from_str(value) {
            response
                .headers_mut()
                .insert(HeaderName::from_static(name), value);
        }
    }
    response
        .extensions_mut()
        .insert(HandlerLicenseHeaders(pairs));
}

/// Middleware: re-applies the licence headers a handler computed after
/// metering (see [`HandlerLicenseHeaders`]). Must sit *outside* the licence
/// layer, i.e. be added with `route_layer` after it.
pub async fn restore_handler_license_headers(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let mut response = next.run(request).await;
    if let Some(HandlerLicenseHeaders(pairs)) = response.extensions_mut().remove() {
        set_license_headers(&mut response, pairs);
    }
    response
}

/// DNS lookups run in parallel (`CONCURRENCY` at a time) under one
/// deadline: sequential, a slow resolver made the request last minutes.
/// Fails closed: one bad URL, a panicked check or the deadline refuses the batch.
async fn all_urls_allowed(urls: &[String]) -> bool {
    const CONCURRENCY: usize = 16;
    const DEADLINE: std::time::Duration = std::time::Duration::from_secs(15);
    let check = async {
        for chunk in urls.chunks(CONCURRENCY) {
            let mut set = tokio::task::JoinSet::new();
            for url in chunk {
                let url = url.clone();
                set.spawn(async move { crate::routes::validate_audit_url(&url).await.is_ok() });
            }
            while let Some(done) = set.join_next().await {
                match done {
                    Ok(true) => {}
                    Ok(false) => return false,
                    Err(e) => {
                        tracing::error!(error = %e, "URL validation task failed; refusing the batch");
                        return false;
                    }
                }
            }
        }
        true
    };
    tokio::time::timeout(DEADLINE, check).await.unwrap_or(false)
}

pub async fn create_batch(
    State(service): State<BatchService>,
    auth: Option<Extension<crate::routes::AuthContext>>,
    Json(payload): Json<CreateBatchRequest>,
) -> Response {
    // URL validation runs on the wired (authenticated) router. Serving this
    // router standalone is a test seam for the state machine, not a public
    // listener, so it needs neither auth nor DNS-based SSRF checks.
    if payload.urls.is_empty() {
        return bad_request("urls must not be empty").into_response();
    }
    if payload.urls.len() > MAX_BATCH_URLS {
        return bad_request(&format!("at most {MAX_BATCH_URLS} urls per batch")).into_response();
    }
    if let Some(duplicate) = first_duplicate(&payload.urls) {
        return bad_request(&format!("duplicate url: {duplicate}")).into_response();
    }
    if auth.is_some() && !all_urls_allowed(&payload.urls).await {
        return bad_request("url is not an allowed audit target").into_response();
    }
    if let Some(compte_id) = payload.compte_id {
        match service
            .store
            .account_belongs_to_org(batch_org(&auth), compte_id)
            .await
        {
            Ok(true) => {}
            Ok(false) => return StatusCode::NOT_FOUND.into_response(),
            Err(error) => {
                tracing::error!(%error, "batch account validation failed");
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
        }
    }
    // Two identical URLs would compete for one slot: the second outcome
    // would overwrite the first and the batch could never tell them apart.
    // Refuse the whole request rather than silently dropping half the work.

    // One unit per URL, all or nothing: a batch the quota cannot cover is
    // refused whole and consumes nothing, rather than half-run. Checked after
    // validation so a malformed request costs nothing, and before the insert
    // so a refused batch never exists.
    let cost = u32::try_from(payload.urls.len()).unwrap_or(u32::MAX);
    let admission = match service
        .license
        .clone()
        .check_async(Feature::Batch, cost)
        .await
    {
        Ok(admission) => admission,
        // The denial carries its own status, headers (`Retry-After`,
        // `X-RateLimit-*`) and body. Install them as handler headers so the
        // outer `restore_handler_license_headers` overwrites the licence
        // layer's pre-consumption (cost=0) headers with these accurate ones.
        Err(denial) => {
            let headers = denial.headers();
            let mut response = (*denial).into_response();
            set_license_headers(&mut response, headers);
            return response;
        }
    };

    let now = service.now();

    // Opportunistic, on the create path rather than on a timer: it is the
    // only path that grows the table, and piggybacking keeps the server free
    // of a background task whose failure would be invisible.
    if let Err(e) = service.store.purge_expired(now).await {
        tracing::warn!(error = %e, "expired batch purge failed; expiry still enforced on read");
    }

    let mut config = payload.config.unwrap_or_default();
    if let Some(audit_type) = payload.audit_type {
        config.audit_type = audit_type;
    }
    let mut record = BatchRecord::new(
        uuid::Uuid::new_v4().to_string(),
        payload.urls.clone(),
        config,
        now,
    );
    record.org_id = batch_org(&auth);
    record.compte_id = payload.compte_id;
    record.runner_lease_until = Some(now + BATCH_RUNNER_LEASE);

    // Units admitted above stay consumed if the insert fails (documented in
    // docs/plugin-integration.md): usage is never refunded, so a reported
    // event never has to be withdrawn.
    if let Err(e) = service.store.insert(&record).await {
        tracing::error!(error = %e, "batch store insert failed");
        let mut response = (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorBody {
                error: "failed to persist batch".to_string(),
            }),
        )
            .into_response();
        set_license_headers(&mut response, admission.headers());
        return response;
    }

    let response = CreateBatchResponse {
        batch_id: record.batch_id.clone(),
        state: record.state,
        url_count: record.urls.len(),
        expires_at: record.expires_at,
    };

    spawn_batch(service.clone(), record);

    // 202: the batch is recorded and will run, but nothing has been audited
    // yet — a 201 would imply the results resource is already readable.
    let mut response = (StatusCode::ACCEPTED, Json(response)).into_response();
    set_license_headers(&mut response, admission.headers());
    response
}

/// Detaches the audit work from the creating request. The task owns only
/// `Arc`s, so it keeps running (and keeps reporting progress into the
/// store) after the HTTP response has been sent.
fn spawn_batch(service: BatchService, record: BatchRecord) {
    let urls: Vec<String> = record.urls.iter().map(|u| u.url.clone()).collect();
    // Identity is captured once, from the submitted list. The observer can
    // only hand back a URL string; looking it up here binds it to the slot
    // allocated at creation, so a normalised or repeated URL cannot write
    // into the wrong item.
    let item_ids: HashMap<String, usize> = record
        .urls
        .iter()
        .map(|slot| (slot.url.clone(), slot.item_id))
        .collect();
    let batch_id = record.batch_id.clone();
    let org_id = record.org_id;
    let compte_id = record.compte_id;
    let config = record.config.clone();
    let run_slots = Arc::clone(&service.run_slots);
    let lease_store = Arc::clone(&service.store);
    let lease_batch_id = batch_id.clone();
    let lease_clock = Arc::clone(&service.clock);

    tokio::spawn(async move {
        let heartbeat = tokio::spawn(async move {
            let heartbeat_period = std::time::Duration::from_secs(30);
            let mut interval = tokio::time::interval_at(
                tokio::time::Instant::now() + heartbeat_period,
                heartbeat_period,
            );
            loop {
                interval.tick().await;
                if let Err(error) = lease_store
                    .update(&lease_batch_id, &|record| {
                        record.runner_lease_until = Some(lease_clock() + BATCH_RUNNER_LEASE);
                    })
                    .await
                {
                    tracing::warn!(batch_id = lease_batch_id, error = %error, "failed to renew batch runner lease");
                }
            }
        });

        // Keep the number of active batches bounded. A queued batch stays
        // Pending and readable until a slot frees.
        let _slot = run_slots
            .acquire()
            .await
            .expect("batch run slots are never closed");

        // The orchestrator's observer is synchronous while a store write is
        // not. Outcomes go over a bounded channel to one writer task instead
        // of a detached write per outcome: a detached write could still be
        // in flight when the run returns. Queue only the fields used by batch
        // progress, rather than cloning a full audit for each URL.
        type Outcome = (usize, Result<(String, f64, String), String>);
        let channel_capacity = urls.len().clamp(1, BATCH_RESULT_CHANNEL_CAPACITY);
        let (tx, mut rx) = tokio::sync::mpsc::channel::<Outcome>(channel_capacity);
        let infrastructure_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        let writer_store = Arc::clone(&service.store);
        let writer_batch_id = batch_id.clone();
        let writer_error = Arc::clone(&infrastructure_error);
        let writer = tokio::spawn(async move {
            while let Some((item_id, outcome)) = rx.recv().await {
                let update = writer_store
                    .update(&writer_batch_id, &move |record: &mut BatchRecord| {
                        record.record_summary(
                            item_id,
                            outcome
                                .as_ref()
                                .map(|(id, rate, state)| (id.as_str(), *rate, state.as_str()))
                                .map_err(String::as_str),
                        );
                    })
                    .await;
                if let Err(e) = update {
                    tracing::error!(batch_id = writer_batch_id, error = %e, "failed to record batch progress");
                    let mut guard = writer_error.lock().unwrap_or_else(|e| e.into_inner());
                    if guard.is_none() {
                        *guard = Some(format!("failed to persist batch progress: {e}"));
                    }
                }
            }
        });

        let observer_items = item_ids;
        let observer_tx = tx.clone();
        let observer_error = Arc::clone(&infrastructure_error);
        let observer: rgaa_orchestrator::BatchObserver =
            Arc::new(move |url: &str, outcome: Result<&AuditResult, &str>| {
                let Some(&item_id) = observer_items.get(url) else {
                    tracing::warn!(url, "batch runner reported an unknown url");
                    let mut guard = observer_error.lock().unwrap_or_else(|e| e.into_inner());
                    if guard.is_none() {
                        *guard = Some(format!("batch runner reported an unknown url: {url}"));
                    }
                    return;
                };
                let item = (
                    item_id,
                    outcome
                        .map(|audit| {
                            (
                                audit.audit_id.clone(),
                                audit.taux_global,
                                audit.etat_conformite.clone(),
                            )
                        })
                        .map_err(str::to_string),
                );
                match observer_tx.try_send(item) {
                    Ok(()) => {}
                    Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
                        let mut guard = observer_error.lock().unwrap_or_else(|e| e.into_inner());
                        if guard.is_none() {
                            *guard = Some(
                                "batch runner reported more outcomes than submitted URLs"
                                    .to_string(),
                            );
                        }
                    }
                    Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => {
                        tracing::warn!(url, "batch writer is gone; outcome dropped");
                        let mut guard = observer_error.lock().unwrap_or_else(|e| e.into_inner());
                        if guard.is_none() {
                            *guard = Some("batch writer stopped before progress was saved".into());
                        }
                    }
                }
            });

        let run = service
            .runner
            .run(org_id, compte_id, urls, config, observer)
            .await;

        drop(tx);
        if let Err(e) = writer.await {
            let mut guard = infrastructure_error
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if guard.is_none() {
                *guard = Some(format!("batch writer stopped: {e}"));
            }
        }

        let infrastructure_error = infrastructure_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let run_error = match run {
            Ok(()) => None,
            Err(e) => {
                tracing::error!(batch_id, error = %e, "batch run failed");
                Some(e)
            }
        };

        // Store or runner failures make the batch incomplete. Individual URL
        // failures are already recorded by the observer and can still settle.
        let (reason, state, force) = match infrastructure_error {
            Some(e) => (e, BatchState::Failed, true),
            None => match run_error {
                Some(e) => (e, BatchState::Failed, true),
                None => (
                    "audit produced no result".to_string(),
                    BatchState::Completed,
                    false,
                ),
            },
        };
        heartbeat.abort();
        for attempt in 0..3 {
            match service
                .store
                .update(&batch_id, &|record: &mut BatchRecord| {
                    if force || record.state != BatchState::Completed {
                        record.fail_pending_as(&reason, state);
                        if !force {
                            record.error = None;
                        }
                    }
                    record.runner_lease_until = None;
                })
                .await
            {
                Ok(()) => break,
                Err(error) => {
                    tracing::warn!(batch_id, attempt = attempt + 1, error = %error, "failed to settle batch");
                    if attempt < 2 {
                        tokio::time::sleep(std::time::Duration::from_millis(100 * (attempt + 1)))
                            .await;
                    }
                }
            }
        }
    });
}

pub async fn get_batch_status(
    State(service): State<BatchService>,
    auth: Option<Extension<crate::routes::AuthContext>>,
    Path(batch_id): Path<String>,
) -> Result<Json<BatchStatusResponse>, StatusCode> {
    let record = service.load_live(&batch_id, batch_org(&auth)).await?;

    let completed = count_state(&record, UrlState::Completed);
    let failed = count_state(&record, UrlState::Failed);
    let pending = count_state(&record, UrlState::Pending);

    Ok(Json(BatchStatusResponse {
        batch_id: record.batch_id.clone(),
        state: record.state,
        created_at: record.created_at,
        expires_at: record.expires_at,
        total: record.urls.len(),
        completed,
        failed,
        pending,
        error: record.error,
        urls: record.urls,
    }))
}

pub async fn get_batch_results(
    State(service): State<BatchService>,
    auth: Option<Extension<crate::routes::AuthContext>>,
    Path(batch_id): Path<String>,
) -> Result<Json<BatchResultsResponse>, StatusCode> {
    let record = service.load_live(&batch_id, batch_org(&auth)).await?;

    if record.state != BatchState::Completed {
        // 409, not an empty 200: these are the *final* aggregated results,
        // and a partial average silently read as final is the failure mode
        // worth refusing. Progress lives on the status endpoint. A `Failed`
        // batch stays refused forever — no aggregation can be trusted.
        return Err(StatusCode::CONFLICT);
    }

    let scores: Vec<f64> = record.urls.iter().filter_map(|u| u.taux_global).collect();
    let taux_global_moyen = if scores.is_empty() {
        None
    } else {
        Some(scores.iter().sum::<f64>() / scores.len() as f64)
    };

    Ok(Json(BatchResultsResponse {
        batch_id: record.batch_id.clone(),
        created_at: record.created_at,
        expires_at: record.expires_at,
        audited: count_state(&record, UrlState::Completed),
        failed: count_state(&record, UrlState::Failed),
        taux_global_moyen,
        error: record.error,
        urls: record.urls,
    }))
}

fn count_state(record: &BatchRecord, state: UrlState) -> usize {
    record.urls.iter().filter(|u| u.state == state).count()
}

/// The three batch routes, already bound to their own state.
///
/// Returns a stateless `Router` so callers can merge it into a larger app
/// (and wrap it in auth) without [`BatchService`] leaking into that app's
/// state type — and so tests can serve exactly these routes.
pub fn batch_router(service: BatchService) -> Router {
    Router::new()
        .route("/v1/batches", post(create_batch))
        .route("/v1/batches/:id", get(get_batch_status))
        .route("/v1/batches/:id/results", get(get_batch_results))
        .with_state(service)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires DATABASE_URL pointing to a disposable PostgreSQL database"]
    async fn postgres_batch_store_persists_and_cascades_account_scope() {
        let database_url =
            std::env::var("DATABASE_URL").expect("set DATABASE_URL to a disposable database");
        let storage = rgaa_storage::PostgresStorage::new(&database_url)
            .await
            .expect("connect and migrate schema");
        let repository = rgaa_storage::Repository::new(storage.pool());
        let org = repository
            .create_organization("batch-account-scope", "free")
            .await
            .expect("organization");
        let compte_id = Uuid::new_v4();
        let foreign_compte_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO comptes_clients (id, org_id, nom, statut) VALUES ($1, $2, 'client', 'client')",
        )
        .bind(compte_id)
        .bind(org.id)
        .execute(storage.pool())
        .await
        .expect("account");
        let batch_store = PostgresBatchStore::new(storage.pool().clone());
        assert!(batch_store
            .account_belongs_to_org(org.id, compte_id)
            .await
            .expect("validate owned account"));
        assert!(!batch_store
            .account_belongs_to_org(org.id, foreign_compte_id)
            .await
            .expect("validate unknown account"));

        let mut record = record_at(Utc::now());
        record.org_id = org.id;
        record.compte_id = Some(compte_id);
        batch_store
            .insert(&record)
            .await
            .expect("insert account-scoped batch");
        let stored_compte: Option<Uuid> =
            sqlx::query_scalar("SELECT compte_id FROM audit_batches WHERE batch_id = $1")
                .bind(&record.batch_id)
                .fetch_one(storage.pool())
                .await
                .expect("stored account id");
        assert_eq!(stored_compte, Some(compte_id));

        sqlx::query("DELETE FROM comptes_clients WHERE id = $1")
            .bind(compte_id)
            .execute(storage.pool())
            .await
            .expect("delete account");
        let remaining: i64 =
            sqlx::query_scalar("SELECT count(*) FROM audit_batches WHERE batch_id = $1")
                .bind(&record.batch_id)
                .fetch_one(storage.pool())
                .await
                .expect("check cascade");
        assert_eq!(remaining, 0);
        sqlx::query("DELETE FROM organizations WHERE id = $1")
            .bind(org.id)
            .execute(storage.pool())
            .await
            .expect("cleanup organization");
    }

    #[tokio::test]
    async fn one_private_url_among_many_refuses_the_whole_batch() {
        // IP literals: no DNS, so the test stays offline.
        let mut urls: Vec<String> = (1..=40)
            .map(|i| format!("http://93.184.216.{i}/"))
            .collect();
        assert!(all_urls_allowed(&urls).await);
        urls[37] = "http://127.0.0.1/".to_string();
        assert!(!all_urls_allowed(&urls).await);
    }

    fn record_at(now: DateTime<Utc>) -> BatchRecord {
        BatchRecord::new(
            "b1".to_string(),
            vec!["https://a.test".to_string(), "https://b.test".to_string()],
            CrawlConfig::default(),
            now,
        )
    }

    #[test]
    fn a_batch_expires_exactly_24_hours_after_creation() {
        let now = Utc::now();
        let record = record_at(now);
        assert!(!record.is_expired(now + ChronoDuration::hours(23)));
        assert!(record.is_expired(now + ChronoDuration::hours(24)));
    }

    #[test]
    fn per_url_outcomes_do_not_settle_the_batch() {
        let mut record = record_at(Utc::now());
        record.record_outcome(0, Err("boom"));
        assert_eq!(record.state, BatchState::Running);
        record.record_outcome(1, Err("boom"));
        assert_eq!(record.state, BatchState::Running);
        assert!(record.urls.iter().all(|url| url.state == UrlState::Failed));
    }

    #[test]
    fn outcomes_are_recorded_against_item_identity_not_url_text() {
        let mut record = record_at(Utc::now());
        // Deliberately out of order: the second item lands first.
        record.record_outcome(1, Err("second failed"));
        assert_eq!(record.urls[0].state, UrlState::Pending);
        assert_eq!(record.urls[1].state, UrlState::Failed);
        assert_eq!(record.urls[1].error.as_deref(), Some("second failed"));
        record.record_outcome(0, Err("first failed"));
        assert_eq!(record.state, BatchState::Running);
    }

    #[test]
    fn duplicate_urls_are_detected_in_submission_order() {
        let urls = vec![
            "https://a.test".to_string(),
            "https://b.test".to_string(),
            "https://a.test".to_string(),
        ];
        assert_eq!(first_duplicate(&urls), Some("https://a.test"));
        assert_eq!(first_duplicate(&urls[..2]), None);
    }

    #[test]
    fn a_runner_failure_before_fan_out_fails_the_pending_urls() {
        let mut record = record_at(Utc::now());
        record.fail_pending_as("no browser", BatchState::Completed);
        assert_eq!(record.state, BatchState::Completed);
        assert!(record.urls.iter().all(|u| u.state == UrlState::Failed));
    }

    #[test]
    fn restart_reconciliation_settles_a_stale_running_batch_as_failed() {
        let now = Utc::now();
        let mut record = record_at(now);
        record.runner_lease_until = Some(now - ChronoDuration::seconds(1));
        record.record_outcome(0, Err("already settled"));
        assert!(record.reconcile_after_restart("server restarted", now));
        assert_eq!(record.state, BatchState::Failed);
        assert_eq!(record.error.as_deref(), Some("server restarted"));
        assert_eq!(record.urls[0].error.as_deref(), Some("already settled"));
        assert_eq!(record.urls[1].error.as_deref(), Some("server restarted"));
        // Idempotent: a second pass leaves the record alone.
        assert!(!record.reconcile_after_restart("server restarted", now));
    }

    #[test]
    fn restart_reconciliation_preserves_a_batch_with_a_live_runner_lease() {
        let now = Utc::now();
        let mut record = record_at(now);
        record.runner_lease_until = Some(now + ChronoDuration::seconds(30));
        assert!(!record.reconcile_after_restart("server restarted", now));
        assert_eq!(record.state, BatchState::Running);
    }

    #[test]
    fn records_written_before_item_ids_and_error_exist_still_deserialize() {
        let legacy = serde_json::json!({
            "batch_id": "old",
            "state": "completed",
            "created_at": "2026-01-01T00:00:00Z",
            "expires_at": "2026-01-02T00:00:00Z",
            "config": CrawlConfig::default(),
            "urls": [{
                "url": "https://a.test",
                "state": "completed",
                "audit_id": "a",
                "taux_global": 80.0,
                "etat_conformite": "partielle",
                "error": null
            }]
        });
        let record: BatchRecord = serde_json::from_value(legacy).expect("legacy record");
        assert_eq!(record.urls[0].item_id, 0);
        assert!(record.error.is_none());
    }
}
