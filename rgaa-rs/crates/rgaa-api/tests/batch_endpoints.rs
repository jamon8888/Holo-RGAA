//! Batch REST endpoints (#167): create, poll per-URL status, read the
//! aggregated result, and stop serving a batch once it has expired.
//!
//! Real HTTP against a real `axum::serve` router on an ephemeral port — the
//! routes go through the same extractors, status codes and JSON bodies a
//! client sees. The audits themselves come from a scripted runner: what is
//! under test is the batch state machine and its HTTP surface, not the
//! browser pipeline.

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use reqwest_egress as reqwest;
use rgaa_api::batch::{
    batch_router, BatchRecord, BatchRunner, BatchService, BatchState, BatchStore, BatchStoreError,
    Clock, InMemoryBatchStore, MAX_BATCH_URLS,
};
use rgaa_core::{AuditResult, CrawlConfig};
use rgaa_license::LicenseGate;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

fn audit(url: &str, taux: f64) -> AuditResult {
    AuditResult {
        audit_id: format!("audit-for-{url}"),
        navigateur_audit: None,
        url: url.to_string(),
        pages: vec![],
        site_criteria: Vec::new(),
        total_criteria: 106,
        passed: 50,
        failed: 10,
        na: 46,
        overall_compliance: taux,
        taux_global: taux,
        coverage_percent: 56.6,
        automatic_verdict_coverage_percent: 0.0,
        test_evidence_coverage_percent: 0.0,
        verified_compliance_percent: 0.0,
        etat_conformite: "partielle".to_string(),
        duration_ms: 1,
        audit_complete: false,
        audit_type: rgaa_core::AuditType::Complet,
        domain_observations: Vec::new(),
    }
}

/// Replays a fixed outcome per URL. When `gate` is present, one outcome is
/// released per message the test sends — which is how a half-finished batch
/// is observed deterministically, without sleeping and hoping.
struct ScriptedRunner {
    outcomes: HashMap<String, Result<AuditResult, String>>,
    gate: Option<tokio::sync::Mutex<tokio::sync::mpsc::Receiver<()>>>,
    run_error: Option<String>,
}

#[async_trait::async_trait]
impl BatchRunner for ScriptedRunner {
    async fn run(
        &self,
        _org_id: uuid::Uuid,
        _compte_id: Option<uuid::Uuid>,
        urls: Vec<String>,
        _config: CrawlConfig,
        on_url: rgaa_orchestrator::BatchObserver,
    ) -> Result<(), String> {
        if let Some(error) = &self.run_error {
            return Err(error.clone());
        }
        for url in urls {
            if let Some(gate) = &self.gate {
                gate.lock().await.recv().await;
            }
            match self.outcomes.get(&url) {
                Some(Ok(result)) => on_url(&url, Ok(result)),
                Some(Err(e)) => on_url(&url, Err(e.as_str())),
                None => on_url(&url, Err("no scripted outcome")),
            }
        }
        Ok(())
    }
}

/// Test clock: readable by the service, movable by the test.
#[derive(Clone)]
struct TestClock(Arc<std::sync::Mutex<DateTime<Utc>>>);

impl TestClock {
    fn new() -> Self {
        Self(Arc::new(std::sync::Mutex::new(Utc::now())))
    }

    fn advance(&self, by: ChronoDuration) {
        let mut now = self.0.lock().unwrap();
        *now += by;
    }

    fn as_clock(&self) -> Clock {
        let inner = Arc::clone(&self.0);
        Arc::new(move || *inner.lock().unwrap())
    }
}

async fn spawn(runner: ScriptedRunner, clock: Clock) -> SocketAddr {
    // Licensing is not under test here (see `license_wiring.rs`): admit all.
    let service = BatchService::new(
        Arc::new(InMemoryBatchStore::new()),
        Arc::new(runner),
        clock,
        Arc::new(LicenseGate::unrestricted()),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, batch_router(service)).await;
    });
    addr
}

async fn create(addr: SocketAddr, urls: &[&str]) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("http://{addr}/v1/batches"))
        .json(&json!({ "urls": urls }))
        .send()
        .await
        .expect("create batch")
}

async fn status(addr: SocketAddr, id: &str) -> reqwest::Response {
    reqwest::get(format!("http://{addr}/v1/batches/{id}"))
        .await
        .expect("get status")
}

async fn results(addr: SocketAddr, id: &str) -> reqwest::Response {
    reqwest::get(format!("http://{addr}/v1/batches/{id}/results"))
        .await
        .expect("get results")
}

/// Polls status until `predicate` holds. The batch runs on a detached task,
/// so a bare read right after a tick is inherently racy; a bounded poll
/// keeps the assertion about the endpoint's eventual answer, and still
/// fails loudly if the state never arrives.
async fn poll_until(addr: SocketAddr, id: &str, predicate: impl Fn(&Value) -> bool) -> Value {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let body: Value = status(addr, id).await.json().await.expect("status json");
        if predicate(&body) {
            return body;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "batch never reached the expected state; last status: {body}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Fails the first N updates, then behaves like the inner store. Models a
/// transient database write failure in the detached writer: persistence
/// must be reported as a batch failure, not silently logged away.
struct FailFirstUpdatesStore {
    inner: InMemoryBatchStore,
    remaining: AtomicUsize,
}

impl FailFirstUpdatesStore {
    fn new(failures: usize) -> Self {
        Self {
            inner: InMemoryBatchStore::new(),
            remaining: AtomicUsize::new(failures),
        }
    }
}

#[async_trait::async_trait]
impl BatchStore for FailFirstUpdatesStore {
    async fn insert(&self, record: &BatchRecord) -> Result<(), BatchStoreError> {
        self.inner.insert(record).await
    }

    async fn load(&self, batch_id: &str) -> Result<Option<BatchRecord>, BatchStoreError> {
        self.inner.load(batch_id).await
    }

    async fn update(
        &self,
        batch_id: &str,
        mutate: &(dyn for<'r> Fn(&'r mut BatchRecord) + Send + Sync),
    ) -> Result<(), BatchStoreError> {
        if self.remaining.load(Ordering::SeqCst) > 0 {
            self.remaining.fetch_sub(1, Ordering::SeqCst);
            return Err(BatchStoreError("database write failed".to_string()));
        }
        self.inner.update(batch_id, mutate).await
    }

    async fn list_active(&self) -> Result<Vec<BatchRecord>, BatchStoreError> {
        self.inner.list_active().await
    }

    async fn purge_expired(&self, now: chrono::DateTime<Utc>) -> Result<u64, BatchStoreError> {
        self.inner.purge_expired(now).await
    }
}

/// Counts simultaneous fan-outs and waits for an explicit release, so the
/// global batch gate can be observed without sleeping on real audits.
struct GatedRunner {
    active: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
    started: tokio::sync::mpsc::Sender<()>,
    receiver: tokio::sync::Mutex<tokio::sync::mpsc::Receiver<()>>,
}

#[async_trait::async_trait]
impl BatchRunner for GatedRunner {
    async fn run(
        &self,
        _org_id: uuid::Uuid,
        _compte_id: Option<uuid::Uuid>,
        _urls: Vec<String>,
        _config: CrawlConfig,
        _on_url: rgaa_orchestrator::BatchObserver,
    ) -> Result<(), String> {
        let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(now, Ordering::SeqCst);
        self.started
            .send(())
            .await
            .map_err(|_| "test stopped receiving runner starts".to_string())?;
        self.receiver.lock().await.recv().await;
        self.active.fetch_sub(1, Ordering::SeqCst);
        Ok(())
    }
}

fn scripted(outcomes: Vec<(&str, Result<AuditResult, String>)>) -> ScriptedRunner {
    ScriptedRunner {
        outcomes: outcomes
            .into_iter()
            .map(|(u, o)| (u.to_string(), o))
            .collect(),
        gate: None,
        run_error: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn posting_urls_returns_an_accepted_batch_id() {
    let clock = TestClock::new();
    let addr = spawn(
        scripted(vec![("https://a.test", Ok(audit("https://a.test", 80.0)))]),
        clock.as_clock(),
    )
    .await;

    let response = create(addr, &["https://a.test"]).await;
    assert_eq!(response.status(), 202);

    let body: Value = response.json().await.expect("create json");
    assert!(!body["batch_id"].as_str().expect("batch_id").is_empty());
    assert_eq!(body["url_count"], 1);
    assert_eq!(body["state"], "running");
    assert!(body["expires_at"].is_string());
}

#[tokio::test(flavor = "multi_thread")]
async fn status_reports_per_url_progress_as_each_url_finishes() {
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    let clock = TestClock::new();
    let runner = ScriptedRunner {
        outcomes: [
            (
                "https://a.test".to_string(),
                Ok(audit("https://a.test", 90.0)),
            ),
            (
                "https://b.test".to_string(),
                Ok(audit("https://b.test", 70.0)),
            ),
        ]
        .into_iter()
        .collect(),
        gate: Some(tokio::sync::Mutex::new(rx)),
        run_error: None,
    };
    let addr = spawn(runner, clock.as_clock()).await;

    let body: Value = create(addr, &["https://a.test", "https://b.test"])
        .await
        .json()
        .await
        .expect("create json");
    let id = body["batch_id"].as_str().expect("batch_id").to_string();

    // Nothing released yet: both URLs must still be pending, and the batch
    // must not claim to be finished.
    let initial: Value = status(addr, &id).await.json().await.expect("status json");
    assert_eq!(initial["state"], "running");
    assert_eq!(initial["pending"], 2);
    assert_eq!(initial["total"], 2);

    tx.send(()).await.expect("release first url");
    let half = poll_until(addr, &id, |b| b["completed"] == 1).await;
    assert_eq!(half["state"], "running");
    assert_eq!(half["pending"], 1);
    let first = &half["urls"][0];
    assert_eq!(first["url"], "https://a.test");
    assert_eq!(first["state"], "completed");
    assert_eq!(first["audit_id"], "audit-for-https://a.test");
    assert_eq!(first["taux_global"], 90.0);

    tx.send(()).await.expect("release second url");
    let done = poll_until(addr, &id, |b| b["state"] == "completed").await;
    assert_eq!(done["completed"], 2);
    assert_eq!(done["pending"], 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn final_results_are_refused_while_the_batch_is_still_running() {
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    let clock = TestClock::new();
    let runner = ScriptedRunner {
        outcomes: [(
            "https://a.test".to_string(),
            Ok(audit("https://a.test", 42.0)),
        )]
        .into_iter()
        .collect(),
        gate: Some(tokio::sync::Mutex::new(rx)),
        run_error: None,
    };
    let addr = spawn(runner, clock.as_clock()).await;

    let body: Value = create(addr, &["https://a.test"])
        .await
        .json()
        .await
        .expect("create json");
    let id = body["batch_id"].as_str().expect("batch_id").to_string();

    // A partial average read as final is the failure mode this guards.
    assert_eq!(results(addr, &id).await.status(), 409);

    tx.send(()).await.expect("release url");
    poll_until(addr, &id, |b| b["state"] == "completed").await;
    assert_eq!(results(addr, &id).await.status(), 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn final_results_aggregate_only_the_urls_that_produced_an_audit() {
    let clock = TestClock::new();
    let addr = spawn(
        scripted(vec![
            ("https://a.test", Ok(audit("https://a.test", 80.0))),
            ("https://b.test", Ok(audit("https://b.test", 60.0))),
            ("https://c.test", Err("navigation timed out".to_string())),
        ]),
        clock.as_clock(),
    )
    .await;

    let body: Value = create(
        addr,
        &["https://a.test", "https://b.test", "https://c.test"],
    )
    .await
    .json()
    .await
    .expect("create json");
    let id = body["batch_id"].as_str().expect("batch_id").to_string();
    poll_until(addr, &id, |b| b["state"] == "completed").await;
    let settled: Value = status(addr, &id).await.json().await.expect("status json");
    assert_eq!(settled["error"], Value::Null);

    let aggregated: Value = results(addr, &id).await.json().await.expect("results json");
    assert_eq!(aggregated["audited"], 2);
    assert_eq!(aggregated["failed"], 1);
    // The failed URL must not be averaged in as a zero.
    assert_eq!(aggregated["taux_global_moyen"], 70.0);
    let failed = aggregated["urls"]
        .as_array()
        .expect("urls")
        .iter()
        .find(|u| u["url"] == "https://c.test")
        .expect("failed url present");
    assert_eq!(failed["state"], "failed");
    assert_eq!(failed["error"], "navigation timed out");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_batch_stops_being_readable_24_hours_after_creation() {
    let clock = TestClock::new();
    let addr = spawn(
        scripted(vec![("https://a.test", Ok(audit("https://a.test", 80.0)))]),
        clock.as_clock(),
    )
    .await;

    let body: Value = create(addr, &["https://a.test"])
        .await
        .json()
        .await
        .expect("create json");
    let id = body["batch_id"].as_str().expect("batch_id").to_string();
    poll_until(addr, &id, |b| b["state"] == "completed").await;

    clock.advance(ChronoDuration::hours(23));
    assert_eq!(status(addr, &id).await.status(), 200);
    assert_eq!(results(addr, &id).await.status(), 200);

    clock.advance(ChronoDuration::hours(1));
    assert_eq!(status(addr, &id).await.status(), 410);
    assert_eq!(results(addr, &id).await.status(), 410);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_fails_before_fan_out_settles_the_batch_instead_of_hanging() {
    let clock = TestClock::new();
    let runner = ScriptedRunner {
        outcomes: HashMap::new(),
        gate: None,
        run_error: Some("obscura server failed to start".to_string()),
    };
    let addr = spawn(runner, clock.as_clock()).await;

    let body: Value = create(addr, &["https://a.test"])
        .await
        .json()
        .await
        .expect("create json");
    let id = body["batch_id"].as_str().expect("batch_id").to_string();

    let done = poll_until(addr, &id, |b| b["state"] == "failed").await;
    assert_eq!(done["failed"], 1);
    assert_eq!(done["urls"][0]["error"], "obscura server failed to start");

    assert_eq!(results(addr, &id).await.status(), 409);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_batch_id_is_a_not_found_rather_than_an_error() {
    let clock = TestClock::new();
    let addr = spawn(scripted(vec![]), clock.as_clock()).await;
    assert_eq!(status(addr, "no-such-batch").await.status(), 404);
    assert_eq!(results(addr, "no-such-batch").await.status(), 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_batch_with_no_urls_or_too_many_urls_is_rejected() {
    let clock = TestClock::new();
    let addr = spawn(scripted(vec![]), clock.as_clock()).await;

    assert_eq!(create(addr, &[]).await.status(), 400);

    let too_many: Vec<String> = (0..=MAX_BATCH_URLS)
        .map(|i| format!("https://{i}.test"))
        .collect();
    let response = reqwest::Client::new()
        .post(format!("http://{addr}/v1/batches"))
        .json(&json!({ "urls": too_many }))
        .send()
        .await
        .expect("create batch");
    assert_eq!(response.status(), 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn duplicate_urls_are_rejected_before_a_batch_is_created() {
    let clock = TestClock::new();
    let addr = spawn(scripted(vec![]), clock.as_clock()).await;

    let response = create(addr, &["https://a.test", "https://a.test"]).await;
    assert_eq!(response.status(), 400);
    let body: Value = response.json().await.expect("error json");
    assert!(body["error"].as_str().unwrap().contains("duplicate url"));

    // A successful create still works, so the rejection is specific.
    assert_eq!(
        create(addr, &["https://a.test", "https://b.test"])
            .await
            .status(),
        202
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_progress_write_settles_the_batch_as_failed() {
    let clock = TestClock::new();
    let store = Arc::new(FailFirstUpdatesStore::new(1));
    let service = BatchService::new(
        store,
        Arc::new(scripted(vec![(
            "https://a.test",
            Ok(audit("https://a.test", 80.0)),
        )])),
        clock.as_clock(),
        Arc::new(LicenseGate::unrestricted()),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, batch_router(service)).await;
    });

    let body: Value = create(addr, &["https://a.test"])
        .await
        .json()
        .await
        .expect("create json");
    let id = body["batch_id"].as_str().expect("batch_id").to_string();
    let done = poll_until(addr, &id, |b| b["state"] == "failed").await;
    assert!(done["error"].as_str().unwrap().contains("persist"));
    // A failed batch must never serve an aggregated result.
    assert_eq!(results(addr, &id).await.status(), 409);
}

#[tokio::test(flavor = "multi_thread")]
async fn reconciliation_settles_batches_left_running_by_a_restart() {
    let clock = TestClock::new();
    let store = Arc::new(InMemoryBatchStore::new());
    let stale = BatchRecord::new(
        "stale".to_string(),
        vec!["https://a.test".to_string()],
        CrawlConfig::default(),
        Utc::now(),
    );
    store.insert(&stale).await.expect("insert stale");
    let mut settled = BatchRecord::new(
        "already-done".to_string(),
        vec!["https://b.test".to_string()],
        CrawlConfig::default(),
        Utc::now(),
    );
    settled.state = BatchState::Completed;
    store.insert(&settled).await.expect("insert settled");
    let service = BatchService::new(
        store.clone(),
        Arc::new(scripted(vec![])),
        clock.as_clock(),
        Arc::new(LicenseGate::unrestricted()),
    );

    assert_eq!(service.reconcile_stale().await.expect("reconcile"), 1);
    let stale = store.load("stale").await.expect("load").expect("present");
    assert_eq!(stale.state, BatchState::Failed);
    assert!(stale.error.as_deref().unwrap().contains("restarted"));
    assert!(stale
        .urls
        .iter()
        .all(|u| u.state == rgaa_api::batch::UrlState::Failed));
    let settled = store
        .load("already-done")
        .await
        .expect("load")
        .expect("present");
    assert_eq!(settled.state, BatchState::Completed); // a settled batch is left alone
    assert_eq!(service.reconcile_stale().await.expect("reconcile again"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_global_gate_keeps_two_batches_from_fanning_out_together() {
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    let (started_tx, mut started_rx) = tokio::sync::mpsc::channel(2);
    let service = BatchService::new(
        Arc::new(InMemoryBatchStore::new()),
        Arc::new(GatedRunner {
            active: Arc::clone(&active),
            peak: Arc::clone(&peak),
            started: started_tx,
            receiver: tokio::sync::Mutex::new(rx),
        }),
        TestClock::new().as_clock(),
        Arc::new(LicenseGate::unrestricted()),
    )
    // The production default is one slot; make the bound explicit here.
    .with_concurrent_batches(1);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, batch_router(service)).await;
    });

    assert_eq!(create(addr, &["https://a.test"]).await.status(), 202);
    assert_eq!(create(addr, &["https://b.test"]).await.status(), 202);
    tokio::time::timeout(Duration::from_secs(1), started_rx.recv())
        .await
        .expect("first runner should start")
        .expect("first runner start signal");
    assert!(
        tokio::time::timeout(Duration::from_millis(50), started_rx.recv())
            .await
            .is_err(),
        "second runner must wait for the first slot"
    );
    assert_eq!(peak.load(Ordering::SeqCst), 1);
    assert_eq!(active.load(Ordering::SeqCst), 1);
    tx.send(()).await.expect("release first");
    tokio::time::timeout(Duration::from_secs(1), started_rx.recv())
        .await
        .expect("second runner should start after release")
        .expect("second runner start signal");
    assert_eq!(peak.load(Ordering::SeqCst), 1);
    assert_eq!(active.load(Ordering::SeqCst), 1);
    tx.send(()).await.expect("release second");
}

/// Accepts exactly one account id; everything else is "not in your org".
struct OneAccountStore {
    inner: InMemoryBatchStore,
    owned: uuid::Uuid,
}

#[async_trait::async_trait]
impl BatchStore for OneAccountStore {
    async fn account_belongs_to_org(
        &self,
        _org_id: uuid::Uuid,
        compte_id: uuid::Uuid,
    ) -> Result<bool, BatchStoreError> {
        Ok(compte_id == self.owned)
    }

    async fn insert(&self, record: &BatchRecord) -> Result<(), BatchStoreError> {
        self.inner.insert(record).await
    }

    async fn load(&self, batch_id: &str) -> Result<Option<BatchRecord>, BatchStoreError> {
        self.inner.load(batch_id).await
    }

    async fn update(
        &self,
        batch_id: &str,
        mutate: &(dyn for<'r> Fn(&'r mut BatchRecord) + Send + Sync),
    ) -> Result<(), BatchStoreError> {
        self.inner.update(batch_id, mutate).await
    }

    async fn list_active(&self) -> Result<Vec<BatchRecord>, BatchStoreError> {
        self.inner.list_active().await
    }

    async fn purge_expired(&self, now: chrono::DateTime<Utc>) -> Result<u64, BatchStoreError> {
        self.inner.purge_expired(now).await
    }
}

/// Reports the account id each run was given.
struct AccountEchoRunner(tokio::sync::mpsc::UnboundedSender<Option<uuid::Uuid>>);

#[async_trait::async_trait]
impl BatchRunner for AccountEchoRunner {
    async fn run(
        &self,
        _org_id: uuid::Uuid,
        compte_id: Option<uuid::Uuid>,
        _urls: Vec<String>,
        _config: CrawlConfig,
        _on_url: rgaa_orchestrator::BatchObserver,
    ) -> Result<(), String> {
        let _ = self.0.send(compte_id);
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn batch_refuses_an_account_outside_the_org_and_forwards_an_owned_one() {
    let owned = uuid::Uuid::new_v4();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let service = BatchService::new(
        Arc::new(OneAccountStore {
            inner: InMemoryBatchStore::new(),
            owned,
        }),
        Arc::new(AccountEchoRunner(tx)),
        TestClock::new().as_clock(),
        Arc::new(LicenseGate::unrestricted()),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, batch_router(service)).await;
    });
    let post = |compte_id: uuid::Uuid| {
        reqwest::Client::new()
            .post(format!("http://{addr}/v1/batches"))
            .json(&json!({ "urls": ["https://a.test"], "compte_id": compte_id }))
            .send()
    };

    let foreign = post(uuid::Uuid::new_v4()).await.expect("foreign");
    assert_eq!(foreign.status(), 404);
    assert!(rx.try_recv().is_err(), "no run for a refused account");

    let accepted = post(owned).await.expect("owned");
    assert_eq!(accepted.status(), 202);
    assert_eq!(rx.recv().await, Some(Some(owned)));
}
