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

    // Tenant-scoped variants. Unlike the legacy methods above, which keep
    // serving unscoped callers by writing to the legacy organization, each of
    // these takes the caller's `org_id` and filters on it. A row owned by a
    // different organization is indistinguishable from a missing row.
    async fn save_audit_for_org(
        &self,
        org_id: Uuid,
        audit: &AuditResult,
    ) -> Result<String, StorageError>;
    async fn get_audit_for_org(
        &self,
        org_id: Uuid,
        id: &str,
    ) -> Result<Option<AuditResult>, StorageError>;
    async fn list_audits_for_org(
        &self,
        org_id: Uuid,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<AuditSummary>, StorageError>;
    /// Deletes only when the row belongs to `org_id`. A missing or foreign
    /// row is reported as [`StorageError::NotFound`] so callers can answer
    /// 404 without revealing that the id exists in another organization.
    async fn delete_audit_for_org(&self, org_id: Uuid, id: &str) -> Result<(), StorageError>;
    async fn put_bundle_for_org(
        &self,
        org_id: Uuid,
        bundle: &AuditBundle,
    ) -> Result<(), StorageError>;
    async fn get_bundle_for_org(
        &self,
        org_id: Uuid,
        audit_id: &str,
    ) -> Result<Option<AuditBundle>, StorageError>;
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
