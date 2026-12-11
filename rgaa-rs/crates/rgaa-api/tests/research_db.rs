//! Intégration `/v1/research/plans` sur une vraie base (Isolation U-3).
//!
//! Ignoré par défaut : CI fournit `DATABASE_URL` (service postgres:16) et
//! exécute ces tests explicitement en `--run-ignored ignored-only` (voir
//! `.github/workflows/ci.yml`, étape « Tests PostgreSQL PRD Compte »).
//! Le prix vient de la configuration de l'instance (R9) : aucun montant écrit
//! en dur ici, comme dans le code de production.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

use rgaa_api::batch::{system_clock, BatchRunner, BatchService, InMemoryBatchStore};
use rgaa_api::routes::{ApiKeyValidator, AuthContext, COMPTE_SCOPE};
use rgaa_api::{build_app_with_api_keys, AppState};
use rgaa_core::CrawlConfig;
use rgaa_license::LicenseGate;
use rgaa_orchestrator::{BatchObserver, Orchestrator};

struct IdleRunner;

#[async_trait::async_trait]
impl BatchRunner for IdleRunner {
    async fn run(
        &self,
        _org_id: Uuid,
        _compte_id: Option<Uuid>,
        _urls: Vec<String>,
        _config: CrawlConfig,
        _on_url: BatchObserver,
    ) -> Result<(), String> {
        Ok(())
    }
}

const ORG_A: Uuid = Uuid::from_u128(41);
const ORG_B: Uuid = Uuid::from_u128(42);

struct OrgKeys;

#[async_trait::async_trait]
impl ApiKeyValidator for OrgKeys {
    async fn authenticate(&self, key: &str, required_scope: &str) -> Option<AuthContext> {
        if required_scope != COMPTE_SCOPE {
            return None;
        }
        let org_id = match key {
            "key-a" => ORG_A,
            "key-b" => ORG_B,
            _ => return None,
        };
        Some(AuthContext {
            org_id,
            key_id: Uuid::new_v4(),
            scopes: vec![COMPTE_SCOPE.to_string()],
        })
    }
}

fn app_with_storage(storage: Arc<dyn rgaa_storage::Storage>) -> Router {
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

async fn send(
    app: &Router,
    method: Method,
    path: &str,
    key: &str,
    body: Option<Value>,
) -> axum::response::Response {
    let mut req = Request::builder().method(method).uri(path);
    req = req.header(header::AUTHORIZATION, format!("Bearer {key}"));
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
#[ignore = "requires DATABASE_URL pointing to a disposable PostgreSQL database"]
async fn research_plan_est_relisible_et_isole_par_tenant() {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL to a disposable database");
    // Sans tarif configuré, la création est refusée (R9) : on en fixe un pour
    // le test, mais il vient bien de la config et non du corps de la requête.
    std::env::set_var("RGAA_RESEARCH_COUT_PAR_PAGE", "0.13");
    let storage: Arc<dyn rgaa_storage::Storage> = Arc::new(
        rgaa_storage::PostgresStorage::new(&url)
            .await
            .expect("connect and migrate disposable database"),
    );

    // Deux organisations et un compte client appartenant à la première.
    sqlx::query("INSERT INTO organizations (id, name, plan) VALUES ($1, 'research-a', 'professional'), ($2, 'research-b', 'professional') ON CONFLICT (id) DO NOTHING")
        .bind(ORG_A).bind(ORG_B).execute(storage.pool()).await.expect("organizations");
    let row = sqlx::query(
        "INSERT INTO comptes_clients (org_id, nom) VALUES ($1, 'client recherche') RETURNING id",
    )
    .bind(ORG_A)
    .fetch_one(storage.pool())
    .await
    .expect("compte client");
    let compte_id: Uuid = sqlx::Row::try_get(&row, "id").expect("compte id");

    let app = app_with_storage(storage);
    let corps = json!({
        "compte_id": compte_id,
        "description": "site vitrine",
        "marche": "FR",
        "langue": "fr",
        "pages": 10,
        "requetes": 100,
    });

    // Création par le tenant A : 201, plan relisible (U-3).
    let cree = send(
        &app,
        Method::POST,
        "/v1/research/plans",
        "key-a",
        Some(corps.clone()),
    )
    .await;
    assert_eq!(cree.status(), StatusCode::CREATED, "{cree:?}");
    let octets = axum::body::to_bytes(cree.into_body(), usize::MAX)
        .await
        .expect("body");
    let plan: Value = serde_json::from_slice(&octets).expect("json");
    let plan_id = plan["id"].as_str().expect("id");
    assert_eq!(plan["statut"], "pending_approval");
    assert_eq!(plan["estimation_cout"], 1.3);

    let relu = send(
        &app,
        Method::GET,
        &format!("/v1/research/plans/{plan_id}"),
        "key-a",
        None,
    )
    .await;
    assert_eq!(
        relu.status(),
        StatusCode::OK,
        "le plan créé est relisible après retour serveur"
    );

    // Le tenant B ne peut ni lire le plan, ni créer un plan sur le compte d'A.
    let etranger = send(
        &app,
        Method::GET,
        &format!("/v1/research/plans/{plan_id}"),
        "key-b",
        None,
    )
    .await;
    assert_eq!(
        etranger.status(),
        StatusCode::NOT_FOUND,
        "isolation horizontale"
    );
    let cree_etranger = send(
        &app,
        Method::POST,
        "/v1/research/plans",
        "key-b",
        Some(corps),
    )
    .await;
    assert_eq!(
        cree_etranger.status(),
        StatusCode::NOT_FOUND,
        "compte d'un autre tenant"
    );

    std::env::remove_var("RGAA_RESEARCH_COUT_PAR_PAGE");
}
