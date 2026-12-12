pub mod postgres;
pub mod repository;

pub use postgres::PostgresStorage;
pub use repository::{
    compute_bundle_hash, hash_api_key, ApiKeyRow, AuditRow, CriterionResultRow, FindingRow,
    OrganizationRow, Repository,
};

use async_trait::async_trait;
use rgaa_core::{AuditBundle, AuditResult};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

/// Owner of every pre-tenancy row and of unscoped writers (orchestrator,
/// CLI, MCP). Mirrored by `003_tenancy.sql`, which gives every `org_id`
/// column this value as its default. A literal UUID is an identifier, not a
/// secret, so it is safe to keep in code.
pub const LEGACY_ORG_ID: &str = "00000000-0000-0000-0000-000000000001";

/// Research plan row as stored in the database (Postgres).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, sqlx::FromRow)]
pub struct ResearchPlanRow {
    pub id: Uuid,
    pub org_id: Uuid,
    pub compte_id: Uuid,
    pub statut: String,
    pub description: String,
    pub marche: String,
    pub langue: String,
    pub concurrents: Vec<String>,
    pub seeds: Vec<String>,
    pub pages_cibles: i32,
    pub requetes_ciblees: i32,
    pub estimation_cout: f64,
    pub cout_reel: f64,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub completed_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// Research GSC observation row as stored in the database.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, sqlx::FromRow)]
pub struct ResearchObservationRow {
    pub id: Uuid,
    pub plan_id: Uuid,
    pub requete: String,
    pub page_url: Option<String>,
    pub impressions: i32,
    pub clics: i32,
    pub position_moyenne: Option<f64>,
    pub preuve_sha256: String,
    pub tronque: bool,
    pub collecte_le: chrono::DateTime<chrono::Utc>,
}

/// Research cluster row as stored in the database.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, sqlx::FromRow)]
pub struct ResearchClusterRow {
    pub id: Uuid,
    pub plan_id: Uuid,
    pub requete_principale: String,
    pub requetes: Vec<String>,
    pub pages_communes: Vec<String>,
    pub impressions: i64,
    pub cible: String,
}

/// Parsed form of [`LEGACY_ORG_ID`]. Fails only on a programmer error.
#[must_use]
pub fn legacy_org_id() -> Uuid {
    Uuid::parse_str(LEGACY_ORG_ID).expect("LEGACY_ORG_ID is a valid UUID")
}

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("content_conflict: audit {0} is already stored with different content")]
    Conflict(String),
    #[error("audit_id is required")]
    InvalidAuditId,
}

#[async_trait]
pub trait Storage: Send + Sync {
    fn pool(&self) -> &PgPool;
    async fn save_audit(&self, audit: &AuditResult) -> Result<String, StorageError>;
    async fn get_audit(&self, id: &str) -> Result<Option<AuditResult>, StorageError>;
    async fn list_audits(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<AuditSummary>, StorageError>;
    async fn delete_audit(&self, id: &str) -> Result<(), StorageError>;
    async fn save_audit_log(
        &self,
        audit_id: &str,
        action: &str,
        details: Option<Value>,
    ) -> Result<String, StorageError>;
    async fn put_bundle(&self, bundle: &AuditBundle) -> Result<(), StorageError>;
    async fn get_bundle_by_audit_id(
        &self,
        audit_id: &str,
    ) -> Result<Option<AuditBundle>, StorageError>;

    /// Saves the audit under `org_id` without ever overwriting an existing
    /// row. Saving the same id with the same content again succeeds.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::InvalidAuditId`] if `audit.audit_id` is not a
    /// UUID, [`StorageError::Conflict`] if `org_id` already holds different
    /// content under that id, [`StorageError::NotFound`] if the id belongs to
    /// another organization, or a serialization/database error.
    async fn save_audit_for_org(
        &self,
        org_id: Uuid,
        audit: &AuditResult,
    ) -> Result<String, StorageError>;
    /// Gets an audit only when it belongs to `org_id`.
    ///
    /// Returns `Ok(None)` for a missing audit or one owned by another
    /// organization. A database or decoding failure is returned as an error.
    async fn get_audit_for_org(
        &self,
        org_id: Uuid,
        id: &str,
    ) -> Result<Option<AuditResult>, StorageError>;
    /// Lists only audits owned by `org_id`, newest first.
    ///
    /// # Errors
    ///
    /// Returns a database error if the query fails.
    async fn list_audits_for_org(
        &self,
        org_id: Uuid,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<AuditSummary>, StorageError>;
    /// Deletes only when the row belongs to `org_id`. A missing or foreign
    /// row is reported as [`StorageError::NotFound`] so callers can answer
    /// 404 without revealing that the id exists in another organization.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::NotFound`] for a missing or foreign-owned row,
    /// or a database error if the delete fails.
    async fn delete_audit_for_org(&self, org_id: Uuid, id: &str) -> Result<(), StorageError>;
    /// Stores a bundle only under `org_id`; it cannot take over another
    /// organization's audit id.
    ///
    /// # Errors
    ///
    /// Returns [`StorageError::NotFound`] for a foreign-owned audit id, or a
    /// serialization/database error if the write fails.
    async fn put_bundle_for_org(
        &self,
        org_id: Uuid,
        bundle: &AuditBundle,
    ) -> Result<(), StorageError>;
    /// Gets a bundle only when its audit belongs to `org_id`.
    ///
    /// Returns `Ok(None)` for a missing or foreign-owned audit. A database or
    /// decoding failure is returned as an error.
    async fn get_bundle_for_org(
        &self,
        org_id: Uuid,
        audit_id: &str,
    ) -> Result<Option<AuditBundle>, StorageError>;

    // Research plan methods (T1, #824)
    async fn save_research_plan(
        &self,
        org_id: Uuid,
        plan: &ResearchPlanRow,
    ) -> Result<String, StorageError>;
    async fn get_research_plan(
        &self,
        org_id: Uuid,
        plan_id: Uuid,
    ) -> Result<Option<ResearchPlanRow>, StorageError>;
    async fn list_research_plans(
        &self,
        org_id: Uuid,
        compte_id: Option<Uuid>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<ResearchPlanRow>, StorageError>;
    async fn update_research_plan_status(
        &self,
        org_id: Uuid,
        plan_id: Uuid,
        new_status: &str,
    ) -> Result<(), StorageError>;
    async fn save_research_observations(
        &self,
        org_id: Uuid,
        plan_id: Uuid,
        observations: &[ResearchObservationRow],
    ) -> Result<(), StorageError>;
    async fn get_research_observations(
        &self,
        org_id: Uuid,
        plan_id: Uuid,
    ) -> Result<Vec<ResearchObservationRow>, StorageError>;
    async fn save_research_clusters(
        &self,
        org_id: Uuid,
        plan_id: Uuid,
        clusters: &[ResearchClusterRow],
    ) -> Result<(), StorageError>;
    async fn get_research_clusters(
        &self,
        org_id: Uuid,
        plan_id: Uuid,
    ) -> Result<Vec<ResearchClusterRow>, StorageError>;
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AuditSummary {
    pub id: String,
    pub url: String,
    pub taux_global: f64,
    pub etat_conformite: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::PgPool;

    #[test]
    fn legacy_org_id_is_a_stable_valid_uuid() {
        assert_eq!(
            legacy_org_id().to_string(),
            "00000000-0000-0000-0000-000000000001"
        );
    }

    #[tokio::test]
    #[ignore = "requires database"]
    async fn test_create_audit() {
        let pool = PgPool::connect("postgres://localhost/rgaa").await.unwrap();
        let repo = Repository::new(&pool);
        let id = repo.create_audit("https://example.test").await.unwrap();
        assert!(!id.is_nil());
    }
}
