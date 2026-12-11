//! Tenant isolation and route auth exercised over HTTP, without Postgres.
//!
//! Storage and key lookup are replaced by in-memory fakes behind the same
//! seams production uses, so the router, middleware order and handler scoping
//! are the real ones. No test here skips.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::response::Response;
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

use rgaa_api::batch::{system_clock, BatchRunner, BatchService, InMemoryBatchStore};
use rgaa_api::routes::{
    admin_auth, audit_auth, ApiKeyValidator, AuthContext, ADMIN_SCOPE, AUDIT_SCOPE, COMPTE_SCOPE,
};
use rgaa_api::{build_app_with_api_keys, AppState};
use rgaa_core::ReviewDecision;
use rgaa_core::{AuditBundle, AuditConfig, AuditResult, CrawlConfig};
use rgaa_license::LicenseGate;
use rgaa_orchestrator::Orchestrator;
use rgaa_storage::{AuditSummary, Storage, StorageError};

const ORG_A: Uuid = Uuid::from_u128(1);
const ORG_B: Uuid = Uuid::from_u128(2);
const REVIEW_KEY_ID: Uuid = Uuid::from_u128(10);
const REVIEW_SIGNING_KEY_ENV: &str = "RGAA_REVIEW_SIGNING_KEY_00000000-0000-0000-0000-00000000000a";
const TENANT_AUDIT_ID: &str = "00000000-0000-0000-0000-000000000622";

#[derive(Default)]
struct TenantStorage {
    bundles: Mutex<HashMap<(Uuid, String), AuditBundle>>,
    audits: Mutex<HashMap<(Uuid, String), AuditResult>>,
    audit_accounts: Mutex<HashMap<(Uuid, String), Option<Uuid>>>,
    account_owners: Mutex<HashMap<Uuid, Uuid>>,
    review_decisions: Mutex<Vec<(Uuid, ReviewDecision)>>,
}

#[async_trait::async_trait]
impl Storage for TenantStorage {
    fn pool(&self) -> &sqlx::PgPool {
        // Never used by the routes exercised here. A lazy pool on a dead
        // address makes an accidental DB call fail loudly instead of passing.
        unreachable!("tests must not touch Postgres")
    }
    async fn save_audit(&self, audit: &AuditResult) -> Result<String, StorageError> {
        Ok(audit.audit_id.clone())
    }
    async fn get_audit(&self, _id: &str) -> Result<Option<AuditResult>, StorageError> {
        Ok(None)
    }
    async fn list_audits(
        &self,
        _limit: usize,
        _offset: usize,
    ) -> Result<Vec<AuditSummary>, StorageError> {
        Ok(vec![])
    }
    async fn delete_audit(&self, _id: &str) -> Result<(), StorageError> {
        Ok(())
    }
    async fn save_audit_log(
        &self,
        _audit_id: &str,
        _action: &str,
        _details: Option<Value>,
    ) -> Result<String, StorageError> {
        Ok(String::new())
    }
    async fn put_bundle(&self, _bundle: &AuditBundle) -> Result<(), StorageError> {
        Ok(())
    }
    async fn get_bundle_by_audit_id(
        &self,
        _audit_id: &str,
    ) -> Result<Option<AuditBundle>, StorageError> {
        Ok(None)
    }
    async fn save_audit_for_org(
        &self,
        org_id: Uuid,
        audit: &AuditResult,
    ) -> Result<String, StorageError> {
        let mut audits = self.audits.lock().unwrap();
        if audits
            .iter()
            .any(|((owner, id), _)| id == &audit.audit_id && *owner != org_id)
        {
            return Err(StorageError::NotFound(audit.audit_id.clone()));
        }
        match audits.get(&(org_id, audit.audit_id.clone())) {
            Some(existing) if existing == audit => Ok(audit.audit_id.clone()),
            Some(_) => Err(StorageError::Conflict(audit.audit_id.clone())),
            None => {
                audits.insert((org_id, audit.audit_id.clone()), audit.clone());
                Ok(audit.audit_id.clone())
            }
        }
    }
    async fn save_audit_for_org_and_compte(
        &self,
        org_id: Uuid,
        compte_id: Option<Uuid>,
        audit: &AuditResult,
    ) -> Result<String, StorageError> {
        if let Some(compte_id) = compte_id {
            if self
                .account_owners
                .lock()
                .unwrap()
                .get(&compte_id)
                .is_some_and(|owner| *owner != org_id)
            {
                return Err(StorageError::NotFound(compte_id.to_string()));
            }
        }
        let id = self.save_audit_for_org(org_id, audit).await?;
        self.audit_accounts
            .lock()
            .unwrap()
            .insert((org_id, id.clone()), compte_id);
        Ok(id)
    }
    async fn get_audit_for_org(
        &self,
        org_id: Uuid,
        id: &str,
    ) -> Result<Option<AuditResult>, StorageError> {
        Ok(self
            .audits
            .lock()
            .unwrap()
            .get(&(org_id, id.to_string()))
            .cloned())
    }
    async fn list_audits_for_org(
        &self,
        org_id: Uuid,
        _limit: usize,
        _offset: usize,
    ) -> Result<Vec<AuditSummary>, StorageError> {
        Ok(self
            .audits
            .lock()
            .unwrap()
            .iter()
            .filter(|((owner, _), _)| *owner == org_id)
            .map(|((_, id), audit)| AuditSummary {
                id: id.clone(),
                url: audit.url.clone(),
                taux_global: audit.taux_global,
                etat_conformite: audit.etat_conformite.clone(),
                created_at: chrono::Utc::now(),
            })
            .collect())
    }
    async fn delete_audit_for_org(&self, org_id: Uuid, id: &str) -> Result<(), StorageError> {
        let removed = self
            .bundles
            .lock()
            .unwrap()
            .remove(&(org_id, id.to_string()))
            .is_some()
            | self
                .audits
                .lock()
                .unwrap()
                .remove(&(org_id, id.to_string()))
                .is_some();
        if removed {
            Ok(())
        } else {
            Err(StorageError::NotFound(id.to_string()))
        }
    }
    async fn put_bundle_for_org(
        &self,
        org_id: Uuid,
        bundle: &AuditBundle,
    ) -> Result<(), StorageError> {
        self.bundles
            .lock()
            .unwrap()
            .insert((org_id, bundle.audit_id.clone()), bundle.clone());
        Ok(())
    }
    async fn put_bundle_for_org_and_compte(
        &self,
        org_id: Uuid,
        compte_id: Option<Uuid>,
        bundle: &AuditBundle,
    ) -> Result<(), StorageError> {
        if let Some(compte_id) = compte_id {
            if self
                .account_owners
                .lock()
                .unwrap()
                .get(&compte_id)
                .is_some_and(|owner| *owner != org_id)
            {
                return Err(StorageError::NotFound(compte_id.to_string()));
            }
        }
        self.put_bundle_for_org(org_id, bundle).await?;
        self.audit_accounts
            .lock()
            .unwrap()
            .insert((org_id, bundle.audit_id.clone()), compte_id);
        Ok(())
    }
    async fn get_bundle_for_org(
        &self,
        org_id: Uuid,
        audit_id: &str,
    ) -> Result<Option<AuditBundle>, StorageError> {
        Ok(self
            .bundles
            .lock()
            .unwrap()
            .get(&(org_id, audit_id.to_string()))
            .cloned())
    }

    async fn save_review_decision(
        &self,
        org_id: Uuid,
        decision: &ReviewDecision,
    ) -> Result<Uuid, StorageError> {
        self.review_decisions
            .lock()
            .unwrap()
            .push((org_id, decision.clone()));
        Ok(Uuid::new_v4())
    }
}

struct OrgKeys;

#[async_trait::async_trait]
impl ApiKeyValidator for OrgKeys {
    async fn authenticate(&self, key: &str, required_scope: &str) -> Option<AuthContext> {
        match (key, required_scope) {
            ("key-a", AUDIT_SCOPE) => Some(AuthContext {
                org_id: ORG_A,
                key_id: REVIEW_KEY_ID,
                scopes: vec![AUDIT_SCOPE.to_string()],
            }),
            ("key-b", AUDIT_SCOPE) => Some(AuthContext {
                org_id: ORG_B,
                key_id: Uuid::new_v4(),
                scopes: vec![AUDIT_SCOPE.to_string()],
            }),
            ("key-a-compte", COMPTE_SCOPE) => Some(AuthContext {
                org_id: ORG_A,
                key_id: Uuid::new_v4(),
                scopes: vec![COMPTE_SCOPE.to_string()],
            }),
            ("key-b-compte", COMPTE_SCOPE) => Some(AuthContext {
                org_id: ORG_B,
                key_id: Uuid::new_v4(),
                scopes: vec![COMPTE_SCOPE.to_string()],
            }),
            ("admin", ADMIN_SCOPE) => Some(AuthContext {
                org_id: ORG_A,
                key_id: Uuid::nil(),
                scopes: vec![ADMIN_SCOPE.to_string()],
            }),
            _ => None,
        }
    }
}

struct IdleRunner;

#[async_trait::async_trait]
impl BatchRunner for IdleRunner {
    async fn run(
        &self,
        _org_id: uuid::Uuid,
        _compte_id: Option<uuid::Uuid>,
        _urls: Vec<String>,
        _config: CrawlConfig,
        _on_url: rgaa_orchestrator::BatchObserver,
    ) -> Result<(), String> {
        Ok(())
    }
}

fn app() -> Router {
    let storage: Arc<dyn Storage> = Arc::new(TenantStorage::default());
    app_with_storage(storage)
}

fn app_with_storage(storage: Arc<dyn Storage>) -> Router {
    let state = AppState {
        orchestrator: Arc::new(Orchestrator::with_storage(storage.clone())),
        storage,
        batches: BatchService::new(
            Arc::new(InMemoryBatchStore::new()),
            Arc::new(IdleRunner),
            system_clock(),
            Arc::new(LicenseGate::unrestricted()),
        ),
    };
    build_app_with_api_keys(
        state,
        Arc::new(LicenseGate::unrestricted()),
        Arc::new(OrgKeys),
    )
    .expect("router")
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a disposable PostgreSQL database"]
async fn foreign_account_is_hidden_as_not_found() {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL to a disposable database");
    let storage: Arc<dyn Storage> = Arc::new(
        rgaa_storage::PostgresStorage::new(&url)
            .await
            .expect("connect and migrate disposable database"),
    );
    sqlx::query("INSERT INTO organizations (id, name, plan) VALUES ($1, 'tenant-a-test', 'free'), ($2, 'tenant-b-test', 'free') ON CONFLICT (id) DO NOTHING")
        .bind(ORG_A).bind(ORG_B).execute(storage.pool()).await.expect("test organizations");
    let row = sqlx::query(
        "INSERT INTO comptes_clients (org_id, nom) VALUES ($1, 'client privé') RETURNING id",
    )
    .bind(ORG_A)
    .fetch_one(storage.pool())
    .await
    .expect("test account");
    let id: Uuid = sqlx::Row::try_get(&row, "id").expect("account id");
    sqlx::query("INSERT INTO actifs (org_id, compte_id, type, valeur) VALUES ($1, $2, 'domaine', 'fixture.invalid')")
        .bind(ORG_A).bind(id).execute(storage.pool()).await.expect("test account asset");
    let app = app_with_storage(storage);
    assert_eq!(
        send(
            &app,
            Method::GET,
            &format!("/v1/comptes/{id}"),
            Some("key-a-compte"),
            None
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        send(
            &app,
            Method::GET,
            &format!("/v1/comptes/{id}"),
            Some("key-b-compte"),
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(
            &app,
            Method::GET,
            &format!("/v1/comptes/{id}/actifs"),
            Some("key-a-compte"),
            None
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        send(
            &app,
            Method::GET,
            &format!("/v1/comptes/{id}/actifs"),
            Some("key-b-compte"),
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a disposable PostgreSQL database"]
async fn active_account_routes_refuse_a_prospect_without_mandate() {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL to a disposable database");
    let storage: Arc<dyn Storage> = Arc::new(
        rgaa_storage::PostgresStorage::new(&url)
            .await
            .expect("connect and migrate disposable database"),
    );
    sqlx::query("INSERT INTO organizations (id, name, plan) VALUES ($1, 'tenant-a-actions', 'free') ON CONFLICT (id) DO NOTHING")
        .bind(ORG_A)
        .execute(storage.pool())
        .await
        .expect("test organization");
    let row = sqlx::query("INSERT INTO comptes_clients (org_id, nom, statut) VALUES ($1, 'prospect actions', 'prospect') RETURNING id")
        .bind(ORG_A)
        .fetch_one(storage.pool())
        .await
        .expect("test prospect");
    let id: Uuid = sqlx::Row::try_get(&row, "id").expect("prospect id");
    let app = app_with_storage(storage);
    for action in [
        "send-form",
        "login",
        "connector",
        "open-pull-request",
        "read-private-repository",
    ] {
        let response = send(
            &app,
            Method::POST,
            &format!("/v1/comptes/{id}/actions/{action}"),
            Some("key-a-compte"),
            None,
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{action}");
    }
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a disposable PostgreSQL database"]
async fn ending_client_follow_up_enables_dc12_purge() {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL to a disposable database");
    let storage: Arc<dyn Storage> = Arc::new(
        rgaa_storage::PostgresStorage::new(&url)
            .await
            .expect("connect and migrate disposable database"),
    );
    sqlx::query("INSERT INTO organizations (id, name, plan) VALUES ($1, 'tenant-a-test', 'free'), ($2, 'tenant-b-test', 'free') ON CONFLICT (id) DO NOTHING")
        .bind(ORG_A).bind(ORG_B).execute(storage.pool()).await.expect("test organizations");
    let app = app_with_storage(storage.clone());
    let today = chrono::Utc::now().date_naive();
    let eligible_date = today
        .checked_sub_months(chrono::Months::new(12))
        .and_then(|date| date.pred_opt())
        .expect("eligible follow-up date");
    let recent_date = today
        .checked_sub_months(chrono::Months::new(11))
        .expect("recent follow-up date");
    let created_at = chrono::Utc::now() - chrono::Duration::days(800);
    let eligible_id: Uuid = sqlx::query_scalar(
        "INSERT INTO comptes_clients (org_id, nom, statut, created_at) VALUES ($1, $2, 'client', $3) RETURNING id",
    )
    .bind(ORG_A)
    .bind(format!("eligible-{}", Uuid::new_v4()))
    .bind(created_at)
    .fetch_one(storage.pool())
    .await
    .expect("eligible account");
    let recent_id: Uuid = sqlx::query_scalar(
        "INSERT INTO comptes_clients (org_id, nom, statut, created_at) VALUES ($1, $2, 'client', $3) RETURNING id",
    )
    .bind(ORG_A)
    .bind(format!("recent-{}", Uuid::new_v4()))
    .bind(created_at)
    .fetch_one(storage.pool())
    .await
    .expect("recent account");
    let prospect_id: Uuid = sqlx::query_scalar(
        "INSERT INTO comptes_clients (org_id, nom, statut) VALUES ($1, $2, 'prospect') RETURNING id",
    )
    .bind(ORG_A)
    .bind(format!("prospect-{}", Uuid::new_v4()))
    .fetch_one(storage.pool())
    .await
    .expect("prospect account");

    for (id, date) in [(eligible_id, eligible_date), (recent_id, recent_date)] {
        let response = send(
            &app,
            Method::POST,
            &format!("/v1/comptes/{id}/fin-suivi"),
            Some("key-a-compte"),
            Some(json!({"date": date})),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
    }
    let replay = send(
        &app,
        Method::POST,
        &format!("/v1/comptes/{eligible_id}/fin-suivi"),
        Some("key-a-compte"),
        Some(json!({"date": eligible_date})),
    )
    .await;
    assert_eq!(replay.status(), StatusCode::NO_CONTENT);
    let get = send(
        &app,
        Method::GET,
        &format!("/v1/comptes/{eligible_id}"),
        Some("key-a-compte"),
        None,
    )
    .await;
    let body = axum::body::to_bytes(get.into_body(), 1024 * 1024)
        .await
        .expect("account response body");
    let account: Value = serde_json::from_slice(&body).expect("account JSON");
    assert_eq!(account["suivi_termine_at"], eligible_date.to_string());
    assert_eq!(
        send(
            &app,
            Method::POST,
            &format!("/v1/comptes/{eligible_id}/fin-suivi"),
            Some("key-b-compte"),
            Some(json!({"date": eligible_date})),
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(
            &app,
            Method::POST,
            &format!("/v1/comptes/{prospect_id}/fin-suivi"),
            Some("key-a-compte"),
            Some(json!({"date": today})),
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );

    let purge = send(
        &app,
        Method::POST,
        "/v1/admin/comptes/purge",
        Some("admin"),
        Some(json!({"org_id": ORG_A, "dry_run": true})),
    )
    .await;
    assert_eq!(purge.status(), StatusCode::OK);
    let body = axum::body::to_bytes(purge.into_body(), 1024 * 1024)
        .await
        .expect("purge response body");
    let report: Value = serde_json::from_slice(&body).expect("purge report JSON");
    let candidates = report["comptes"].as_array().expect("purge candidates");
    assert!(candidates
        .iter()
        .any(|candidate| candidate["id"] == eligible_id.to_string()));
    assert!(!candidates
        .iter()
        .any(|candidate| candidate["id"] == recent_id.to_string()));

    sqlx::query("DELETE FROM comptes_clients WHERE id = ANY($1)")
        .bind([eligible_id, recent_id, prospect_id].as_slice())
        .execute(storage.pool())
        .await
        .expect("clean test accounts");
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a disposable PostgreSQL database"]
async fn imports_thirty_accounts_in_under_two_minutes() {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL to a disposable database");
    let storage: Arc<dyn Storage> = Arc::new(
        rgaa_storage::PostgresStorage::new(&url)
            .await
            .expect("connect and migrate disposable database"),
    );
    sqlx::query("INSERT INTO organizations (id, name, plan) VALUES ($1, 'tenant-a-test', 'free') ON CONFLICT (id) DO NOTHING")
        .bind(ORG_A).execute(storage.pool()).await.expect("test organization");
    let prefix = Uuid::new_v4().simple().to_string();
    let app = app_with_storage(storage.clone());
    let urls: Vec<String> = (0..30)
        .map(|i| format!("https://client-{prefix}-{i}.example/"))
        .collect();
    let started = std::time::Instant::now();
    let response = send(
        &app,
        Method::POST,
        "/v1/comptes/import",
        Some("key-a-compte"),
        Some(json!({"urls": urls})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("import result body");
    let result: Value = serde_json::from_slice(&body).expect("import result JSON");
    assert_eq!(result["imported"], 30);
    let pattern = format!("client-{prefix}-%");
    let accounts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM comptes_clients WHERE org_id = $1 AND hote_import LIKE $2",
    )
    .bind(ORG_A)
    .bind(&pattern)
    .fetch_one(storage.pool())
    .await
    .expect("count imported accounts");
    let assets: i64 =
        sqlx::query_scalar("SELECT count(*) FROM actifs WHERE org_id = $1 AND hote LIKE $2")
            .bind(ORG_A)
            .bind(&pattern)
            .fetch_one(storage.pool())
            .await
            .expect("count imported assets");
    assert_eq!(accounts, 30);
    assert_eq!(assets, 30);
    assert!(started.elapsed().as_secs() < 120);
}

#[tokio::test]
async fn audit_only_key_cannot_record_account_mandate() {
    let app = app();
    assert_eq!(
        send(
            &app,
            Method::POST,
            &format!("/v1/comptes/{}/mandat", Uuid::new_v4()),
            Some("key-a"),
            Some(json!({"portees":["login"],"date":"2026-01-01","signataire":"A","reference_document":"m.pdf"})),
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a disposable PostgreSQL database"]
async fn import_handler_reports_duplicate_lines_and_reuses_host_account() {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL to a disposable database");
    let storage: Arc<dyn Storage> = Arc::new(
        rgaa_storage::PostgresStorage::new(&url)
            .await
            .expect("connect and migrate disposable database"),
    );
    sqlx::query("INSERT INTO organizations (id, name, plan) VALUES ($1, 'tenant-a-test', 'free') ON CONFLICT (id) DO NOTHING")
        .bind(ORG_A).execute(storage.pool()).await.expect("test organization");
    let app = app_with_storage(storage.clone());
    let host = format!("repeat-{}.example", Uuid::new_v4().simple());
    let first = format!("https://{host}/first");
    let second = format!("https://{host}/second");
    let response = send(
        &app,
        Method::POST,
        "/v1/comptes/import",
        Some("key-a-compte"),
        Some(json!({"urls":[first, second, first]})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("import result body");
    let result: Value = serde_json::from_slice(&body).expect("import result JSON");
    assert_eq!(result["imported"], 2);
    assert_eq!(result["rejected"][0]["line"], 3);
    let accounts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM comptes_clients WHERE org_id = $1 AND hote_import = $2",
    )
    .bind(ORG_A)
    .bind(&host)
    .fetch_one(storage.pool())
    .await
    .expect("count imported accounts");
    let assets: i64 =
        sqlx::query_scalar("SELECT count(*) FROM actifs WHERE org_id = $1 AND hote = $2")
            .bind(ORG_A)
            .bind(&host)
            .fetch_one(storage.pool())
            .await
            .expect("count imported assets");
    assert_eq!((accounts, assets), (1, 2));
    let replay = send(
        &app,
        Method::POST,
        "/v1/comptes/import",
        Some("key-a-compte"),
        Some(json!({"urls":[first, second]})),
    )
    .await;
    assert_eq!(replay.status(), StatusCode::OK);
    let accounts_after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM comptes_clients WHERE org_id = $1 AND hote_import = $2",
    )
    .bind(ORG_A)
    .bind(&host)
    .fetch_one(storage.pool())
    .await
    .expect("count account after replay");
    let assets_after: i64 =
        sqlx::query_scalar("SELECT count(*) FROM actifs WHERE org_id = $1 AND hote = $2")
            .bind(ORG_A)
            .bind(&host)
            .fetch_one(storage.pool())
            .await
            .expect("count assets after replay");
    assert_eq!((accounts_after, assets_after), (1, 2));
}

async fn send(
    app: &Router,
    method: Method,
    path: &str,
    key: Option<&str>,
    body: Option<Value>,
) -> Response {
    let mut req = Request::builder().method(method).uri(path);
    if let Some(key) = key {
        req = req.header(header::AUTHORIZATION, format!("Bearer {key}"));
    }
    let req = match body {
        Some(value) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(value.to_string())),
        None => req.body(Body::empty()),
    }
    .expect("request");
    app.clone().oneshot(req).await.expect("response")
}

#[tokio::test]
async fn review_submission_requires_authentication() {
    let response = app()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/review/decisions")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "target_kind=deliverable&target_id=brief&decision=approuve&reason=ok",
                ))
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn review_submission_is_signed_and_persisted_without_four_eyes() {
    std::env::set_var(REVIEW_SIGNING_KEY_ENV, "test-review-key");
    let storage = Arc::new(TenantStorage::default());
    let app = app_with_storage(storage.clone());
    let response = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/review/decisions")
                .header(header::AUTHORIZATION, "Bearer key-a")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("target_kind=deliverable&target_id=brief&decision=approuve&reason=ok&fingerprint=sha256%3Aabc"))
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::CREATED);
    let rows = storage.review_decisions.lock().unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].1.signature.is_some());
    assert!(rows[0]
        .1
        .verify_signature(&rgaa_core::ReviewSigningKey::new("test-review-key")));
    assert!(!serde_json::to_string(&rows[0].1)
        .unwrap()
        .contains("test-review-key"));
}

#[tokio::test]
async fn review_impact_is_kept_only_for_control_targets() {
    std::env::set_var(REVIEW_SIGNING_KEY_ENV, "test-review-key");
    let storage = Arc::new(TenantStorage::default());
    let app = app_with_storage(storage.clone());
    for kind in ["deliverable", "control"] {
        let body = format!(
            "target_kind={kind}&target_id=t&decision=approuve&reason=ok&impact=bloquant&fingerprint=sha256%3Aabc"
        );
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/review/decisions")
                    .header(header::AUTHORIZATION, "Bearer key-a")
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(body))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::CREATED);
    }
    let rows = storage.review_decisions.lock().unwrap();
    assert!(rows[0].1.business_impact.is_none());
    assert!(rows[1].1.business_impact.is_some());
}

#[tokio::test]
async fn review_deliverable_approval_without_fingerprint_is_rejected() {
    std::env::set_var(REVIEW_SIGNING_KEY_ENV, "test-review-key");
    let storage = Arc::new(TenantStorage::default());
    let app = app_with_storage(storage.clone());
    for fingerprint in ["", "&fingerprint=%20"] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/review/decisions")
                    .header(header::AUTHORIZATION, "Bearer key-a")
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(format!(
                        "target_kind=deliverable&target_id=brief&decision=approuve&reason=ok{fingerprint}"
                    )))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    assert!(storage.review_decisions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn review_page_defaults_to_four_eyes_disabled() {
    let response = send(&app(), Method::GET, "/review", Some("key-a"), None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    assert!(String::from_utf8_lossy(&body).contains("quatre yeux agence : désactivé"));
}

fn bundle_body(id: &str) -> Value {
    json!({ "bundle": AuditBundle::new(id, "https://example.test", AuditConfig::default()) })
}

fn audit_body(id: &str, taux_global: f64) -> Value {
    json!({
        "audit_id": id, "navigateur_audit": null, "url": "https://example.test",
        "pages": [], "site_criteria": [], "total_criteria": 0, "passed": 0,
        "failed": 0, "na": 0, "overall_compliance": taux_global,
        "taux_global": taux_global, "coverage_percent": 0.0,
        "automatic_verdict_coverage_percent": 0.0, "test_evidence_coverage_percent": 0.0,
        "verified_compliance_percent": 0.0, "etat_conformite": "partielle",
        "duration_ms": 1, "audit_complete": false, "audit_type": "complet"
    })
}

#[tokio::test]
async fn v1_audit_result_contract_is_idempotent_and_tenant_scoped() {
    let app = app();
    let audit = audit_body(TENANT_AUDIT_ID, 62.5);
    assert_eq!(
        send(
            &app,
            Method::POST,
            "/v1/audits",
            Some("key-a"),
            Some(audit.clone())
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        send(
            &app,
            Method::POST,
            "/v1/audits",
            Some("key-b"),
            Some(audit.clone())
        )
        .await
        .status(),
        StatusCode::NOT_FOUND,
        "an organization cannot claim another organization's audit id"
    );
    assert_eq!(
        send(
            &app,
            Method::POST,
            "/v1/audits",
            Some("key-a"),
            Some(audit.clone())
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        send(
            &app,
            Method::POST,
            "/v1/audits",
            Some("key-a"),
            Some(audit_body(TENANT_AUDIT_ID, 90.0))
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        send(
            &app,
            Method::GET,
            &format!("/v1/audits/{TENANT_AUDIT_ID}"),
            Some("key-b"),
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(
            &app,
            Method::GET,
            &format!("/v1/audits/{TENANT_AUDIT_ID}"),
            Some("key-a"),
            None
        )
        .await
        .status(),
        StatusCode::OK
    );
    let foreign_list = send(
        &app,
        Method::GET,
        "/v1/audits?limit=50&offset=0",
        Some("key-b"),
        None,
    )
    .await;
    let body = axum::body::to_bytes(foreign_list.into_body(), usize::MAX)
        .await
        .expect("body");
    assert_eq!(
        serde_json::from_slice::<Value>(&body).expect("JSON"),
        json!([])
    );
    let owner_list = send(
        &app,
        Method::GET,
        "/v1/audits?limit=50&offset=0",
        Some("key-a"),
        None,
    )
    .await;
    let body = axum::body::to_bytes(owner_list.into_body(), usize::MAX)
        .await
        .expect("owner list body");
    assert_eq!(
        serde_json::from_slice::<Value>(&body).expect("JSON")[0]["id"],
        TENANT_AUDIT_ID
    );
}

#[tokio::test]
async fn legacy_audit_routes_are_not_anonymous() {
    let app = app();
    assert_eq!(
        send(&app, Method::GET, "/audit/some-id", None, None)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(
            &app,
            Method::POST,
            "/audit",
            None,
            Some(json!({ "url": "https://example.test" }))
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
    // A valid key reaches the handler; the fake has no such audit.
    assert_eq!(
        send(&app, Method::GET, "/audit/some-id", Some("key-a"), None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(
            &app,
            Method::POST,
            "/audit",
            Some("key-a"),
            Some(json!({ "url": "http://127.0.0.1:8080/" }))
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn cross_org_bundle_read_and_delete_are_not_found() {
    let app = app();
    let post = send(
        &app,
        Method::POST,
        "/v1/audit-bundles",
        Some("key-a"),
        Some(bundle_body("text-id-1")),
    )
    .await;
    assert_eq!(post.status(), StatusCode::OK);

    assert_eq!(
        send(
            &app,
            Method::GET,
            "/v1/audit-bundles/text-id-1",
            Some("key-b"),
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND,
        "another tenant must not even see the id exists"
    );
    assert_eq!(
        send(
            &app,
            Method::GET,
            "/v1/audit-bundles/text-id-1",
            Some("key-a"),
            None
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        send(
            &app,
            Method::DELETE,
            "/v1/audit-bundles/text-id-1",
            Some("key-b"),
            None
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(
            &app,
            Method::DELETE,
            "/v1/audit-bundles/text-id-1",
            Some("key-a"),
            None
        )
        .await
        .status(),
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn bundle_writes_propagate_optional_account_and_reject_foreign_account() {
    let storage = Arc::new(TenantStorage::default());
    let account_a = Uuid::new_v4();
    let account_b = Uuid::new_v4();
    storage
        .account_owners
        .lock()
        .unwrap()
        .extend([(account_a, ORG_A), (account_b, ORG_B)]);
    let app = app_with_storage(storage.clone());

    let scoped = send(
        &app,
        Method::POST,
        "/v1/audit-bundles",
        Some("key-a"),
        Some(json!({ "compte_id": account_a, "bundle": AuditBundle::new("scoped", "https://example.test", AuditConfig::default()) })),
    )
    .await;
    assert_eq!(scoped.status(), StatusCode::OK);
    assert_eq!(
        storage.audit_accounts.lock().unwrap()[&(ORG_A, "scoped".into())],
        Some(account_a)
    );

    let unscoped = send(
        &app,
        Method::POST,
        "/v1/audit-bundles",
        Some("key-a"),
        Some(bundle_body("unscoped")),
    )
    .await;
    assert_eq!(unscoped.status(), StatusCode::OK);
    assert_eq!(
        storage.audit_accounts.lock().unwrap()[&(ORG_A, "unscoped".into())],
        None
    );

    let foreign = send(
        &app,
        Method::POST,
        "/v1/audit-bundles",
        Some("key-a"),
        Some(json!({ "compte_id": account_b, "bundle": AuditBundle::new("foreign", "https://example.test", AuditConfig::default()) })),
    )
    .await;
    assert_eq!(foreign.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn batch_creation_refuses_private_targets() {
    let app = app();
    let r = send(
        &app,
        Method::POST,
        "/v1/batches",
        Some("key-a"),
        Some(json!({ "urls": ["http://127.0.0.1:8080/"] })),
    )
    .await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn admin_scope_is_separate_from_audit_scope() {
    async fn status_for(key: &str) -> StatusCode {
        let router = Router::new()
            .route(
                "/v1/admin/organizations",
                axum::routing::get(|| async { "ok" }),
            )
            .route_layer(axum::middleware::from_fn_with_state(
                admin_auth(Arc::new(OrgKeys)),
                rgaa_api::routes::auth_middleware,
            ));
        send(
            &router,
            Method::GET,
            "/v1/admin/organizations",
            Some(key),
            None,
        )
        .await
        .status()
    }
    assert_eq!(status_for("admin").await, StatusCode::OK);
    assert_eq!(status_for("key-a").await, StatusCode::UNAUTHORIZED);

    // And an audit route rejects the admin key when it lacks audit:write.
    let router = Router::new()
        .route("/v1/audit-bundles", axum::routing::get(|| async { "ok" }))
        .route_layer(axum::middleware::from_fn_with_state(
            audit_auth(Arc::new(OrgKeys)),
            rgaa_api::routes::auth_middleware,
        ));
    assert_eq!(
        send(
            &router,
            Method::GET,
            "/v1/audit-bundles",
            Some("admin"),
            None
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn asset_with_overlong_host_is_rejected_before_database_access() {
    let router = app();
    let host = format!("{}.example.test", "a".repeat(200));
    let response = send(
        &router,
        Method::POST,
        &format!("/v1/comptes/{}/actifs", Uuid::new_v4()),
        Some("key-a-compte"),
        Some(json!({"type_actif":"url", "valeur":format!("https://{host}/")})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn compte_key_cannot_call_admin_purge_route() {
    let response = send(
        &app(),
        Method::POST,
        "/v1/admin/comptes/purge",
        Some("key-a-compte"),
        Some(json!({"org_id": ORG_A})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a disposable PostgreSQL database"]
async fn opportunity_lifecycle_feeds_dashboard_and_stays_in_its_organization() {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL to a disposable database");
    let storage: Arc<dyn Storage> = Arc::new(
        rgaa_storage::PostgresStorage::new(&url)
            .await
            .expect("connect and migrate disposable database"),
    );
    sqlx::query("INSERT INTO organizations (id, name, plan) VALUES ($1, 'tenant-a-test', 'free'), ($2, 'tenant-b-test', 'free') ON CONFLICT (id) DO NOTHING")
        .bind(ORG_A).bind(ORG_B).execute(storage.pool()).await.expect("test organizations");
    sqlx::query("DELETE FROM opportunites WHERE org_id = $1")
        .bind(ORG_A)
        .execute(storage.pool())
        .await
        .expect("clean opportunities");
    let row = sqlx::query(
        "INSERT INTO comptes_clients (org_id, nom) VALUES ($1, 'client opportunités') RETURNING id",
    )
    .bind(ORG_A)
    .fetch_one(storage.pool())
    .await
    .expect("test account");
    let id: Uuid = sqlx::Row::try_get(&row, "id").expect("account id");
    sqlx::query("INSERT INTO actifs (org_id, compte_id, type, valeur) VALUES ($1, $2, 'domaine', 'fixture.invalid')")
        .bind(ORG_A).bind(id).execute(storage.pool()).await.expect("test account asset");
    let app = app_with_storage(storage.clone());
    let base = format!("/v1/comptes/{id}/opportunites");
    let nouvelle = serde_json::json!({
        "regle_id": "regle-fixture", "offre_id": "offre-fixture", "actif": "fixture.invalid",
        "levier_id": "levier-fixture", "preuves": [format!("sha256:{}", "a1".repeat(32))]
    });
    let post = |path: String, key: &'static str, body: serde_json::Value| {
        let app = app.clone();
        async move {
            send(&app, Method::POST, &path, Some(key), Some(body))
                .await
                .status()
        }
    };

    assert_eq!(
        post(base.clone(), "key-b-compte", nouvelle.clone()).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        post(base.clone(), "key-a-compte", nouvelle.clone()).await,
        StatusCode::CREATED
    );
    assert_eq!(
        post(base.clone(), "key-a-compte", nouvelle).await,
        StatusCode::CONFLICT
    );

    let row = sqlx::query("SELECT id FROM opportunites WHERE compte_id = $1")
        .bind(id)
        .fetch_one(storage.pool())
        .await
        .expect("stored opportunity");
    let opportunite: Uuid = sqlx::Row::try_get(&row, "id").expect("opportunity id");
    let etat = format!("{base}/{opportunite}/etat");
    let vers = |etat: &str| serde_json::json!({ "etat": etat });
    assert_eq!(
        post(etat.clone(), "key-b-compte", vers("presentee")).await,
        StatusCode::NOT_FOUND
    );
    for (cible, attendu) in [
        ("devis", StatusCode::CONFLICT),
        ("presentee", StatusCode::OK),
        ("devis", StatusCode::OK),
        ("perdue", StatusCode::BAD_REQUEST),
    ] {
        assert_eq!(
            post(etat.clone(), "key-a-compte", vers(cible)).await,
            attendu,
            "{cible}"
        );
    }
    assert_eq!(
        post(
            etat,
            "key-a-compte",
            serde_json::json!({ "etat": "perdue", "motif_perte": "budget" })
        )
        .await,
        StatusCode::OK
    );

    for path in [base.as_str(), "/v1/comptes/tableau-de-bord"] {
        assert_eq!(
            send(&app, Method::GET, path, Some("key-a-compte"), None)
                .await
                .status(),
            StatusCode::OK,
            "{path}"
        );
    }
    sqlx::query("DELETE FROM comptes_clients WHERE id = $1")
        .bind(id)
        .execute(storage.pool())
        .await
        .expect("cascade cleanup");
}
