use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use rgaa_core::AuditResult;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct AuditRow {
    pub id: Uuid,
    pub url: String,
    pub status: String,
    pub result: Option<Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct CriterionResultRow {
    pub id: Uuid,
    pub audit_id: Uuid,
    pub criterion_id: String,
    pub title: String,
    pub classification: String,
    pub status: String,
    pub violations: Value,
    pub confidence: Option<f64>,
    pub justification: Option<String>,
    pub source: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct FindingRow {
    pub id: Uuid,
    pub org_id: Uuid,
    /// TEXT column (every write path binds `bundle.audit_id: String`);
    /// serializes identically to the old Uuid in API JSON.
    pub audit_id: String,
    pub finding_id: String,
    pub rule: String,
    pub criterion_id: Option<String>,
    pub url: String,
    pub target: String,
    pub component_path: Option<String>,
    pub status: String,
    pub severity: Option<String>,
    pub fingerprint: String,
    pub evidence_kind: Vec<String>,
    pub evidence_hash: Vec<String>,
    pub source: String,
    pub details: Option<Value>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ApiKeyRow {
    pub id: Uuid,
    pub org_id: Uuid,
    pub key_hash: String,
    pub name: String,
    pub scopes: Vec<String>,
    pub expires_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct OrganizationRow {
    pub id: Uuid,
    pub name: String,
    pub plan: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct Repository {
    pool: PgPool,
}

impl Repository {
    pub fn new(pool: &PgPool) -> Self {
        Self { pool: pool.clone() }
    }

    pub async fn create_audit(&self, url: &str) -> anyhow::Result<Uuid> {
        let id = Uuid::new_v4();
        sqlx::query(
            r#"
            INSERT INTO audits (id, url, status, created_at, updated_at)
            VALUES ($1, $2, 'pending', NOW(), NOW())
            "#,
        )
        .bind(id)
        .bind(url)
        .execute(&self.pool)
        .await?;
        Ok(id)
    }

    pub async fn update_audit_status(&self, id: Uuid, status: &str) -> anyhow::Result<()> {
        sqlx::query(
            r#"
            UPDATE audits SET status = $1, updated_at = NOW()
            WHERE id = $2
            "#,
        )
        .bind(status)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn complete_audit(&self, id: Uuid, result: &AuditResult) -> anyhow::Result<()> {
        let result_json = serde_json::to_value(result)?;
        sqlx::query(
            r#"
            UPDATE audits SET status = 'completed', result = $1, updated_at = NOW()
            WHERE id = $2
            "#,
        )
        .bind(result_json)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_audit(&self, id: Uuid) -> anyhow::Result<Option<Value>> {
        let row: Option<(Value,)> = sqlx::query_as(
            r#"
            SELECT result FROM audits WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(result,)| result))
    }

    pub async fn list_audits(&self, limit: i64, offset: i64) -> anyhow::Result<Vec<AuditRow>> {
        let rows = sqlx::query_as::<_, AuditRow>(
            r#"
            SELECT id, url, status, result, created_at, updated_at
            FROM audits
            ORDER BY created_at DESC
            LIMIT $1 OFFSET $2
            "#,
        )
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    // API key validation
    pub async fn validate_api_key(
        &self,
        api_key: &str,
        required_scope: &str,
    ) -> anyhow::Result<Option<ApiKeyRow>> {
        let key_hash = hash_api_key(api_key);
        let row = sqlx::query_as::<_, ApiKeyRow>(
            r#"
            SELECT * FROM api_keys WHERE key_hash = $1 AND (expires_at IS NULL OR expires_at > NOW())
            "#,
        )
        .bind(&key_hash)
        .fetch_optional(&self.pool)
        .await?;

        if let Some(key_row) = row {
            if key_row.scopes.contains(&required_scope.to_string())
                || key_row.scopes.contains(&"*".to_string())
            {
                // Update last_used_at
                sqlx::query("UPDATE api_keys SET last_used_at = NOW() WHERE id = $1")
                    .bind(key_row.id)
                    .execute(&self.pool)
                    .await?;
                Ok(Some(key_row))
            } else {
                Ok(None)
            }
        } else {
            Ok(None)
        }
    }

    pub async fn create_api_key(
        &self,
        name: &str,
        scopes: &[String],
        expires_at: Option<DateTime<Utc>>,
    ) -> anyhow::Result<(Uuid, String)> {
        self.create_api_key_for_org(crate::legacy_org_id(), name, scopes, expires_at)
            .await
    }

    /// Creates an organization and returns it. Used only by the admin API,
    /// behind an `admin:*` key or the one-shot bootstrap secret.
    pub async fn create_organization(
        &self,
        name: &str,
        plan: &str,
    ) -> anyhow::Result<OrganizationRow> {
        let row = sqlx::query_as::<_, OrganizationRow>(
            r#"
            INSERT INTO organizations (id, name, plan)
            VALUES ($1, $2, $3)
            RETURNING id, name, plan, created_at
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(name)
        .bind(plan)
        .fetch_one(&self.pool)
        .await?;
        Ok(row)
    }

    pub async fn list_organizations(&self) -> anyhow::Result<Vec<OrganizationRow>> {
        Ok(sqlx::query_as::<_, OrganizationRow>(
            "SELECT id, name, plan, created_at FROM organizations ORDER BY created_at, id",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn organization_exists(&self, org_id: Uuid) -> anyhow::Result<bool> {
        Ok(
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM organizations WHERE id = $1)")
                .bind(org_id)
                .fetch_one(&self.pool)
                .await?,
        )
    }

    /// Issues a key owned by `org_id`. The plaintext is returned exactly once
    /// — only its hash is persisted (see [`hash_api_key`]).
    pub async fn create_api_key_for_org(
        &self,
        org_id: Uuid,
        name: &str,
        scopes: &[String],
        expires_at: Option<DateTime<Utc>>,
    ) -> anyhow::Result<(Uuid, String)> {
        self.issue_api_key_for_org(org_id, name, scopes, expires_at, false)
            .await
    }

    pub async fn create_bootstrap_api_key_for_org(
        &self,
        org_id: Uuid,
        name: &str,
        scopes: &[String],
        expires_at: Option<DateTime<Utc>>,
    ) -> anyhow::Result<(Uuid, String)> {
        self.issue_api_key_for_org(org_id, name, scopes, expires_at, true)
            .await
    }

    async fn issue_api_key_for_org(
        &self,
        org_id: Uuid,
        name: &str,
        scopes: &[String],
        expires_at: Option<DateTime<Utc>>,
        bootstrap_claim: bool,
    ) -> anyhow::Result<(Uuid, String)> {
        let key = Uuid::new_v4().to_string();
        let key_hash = hash_api_key(&key);
        let id = Uuid::new_v4();
        let mut tx = self.pool.begin().await?;
        if bootstrap_claim {
            let claimed: Option<bool> = sqlx::query_scalar(
                "UPDATE admin_bootstrap SET consumed = TRUE WHERE singleton = TRUE AND consumed = FALSE RETURNING consumed",
            )
            .fetch_optional(&mut *tx)
            .await?;
            anyhow::ensure!(
                claimed == Some(true),
                "bootstrap secret was already consumed"
            );
        }
        sqlx::query(
            r#"
            INSERT INTO api_keys (id, org_id, key_hash, name, scopes, expires_at, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, NOW())
            "#,
        )
        .bind(id)
        .bind(org_id)
        .bind(&key_hash)
        .bind(name)
        .bind(scopes)
        .bind(expires_at)
        .execute(&mut *tx)
        .await?;
        if !bootstrap_claim && scopes.iter().any(|s| s == "admin:*" || s == "*") {
            sqlx::query("UPDATE admin_bootstrap SET consumed = TRUE WHERE singleton = TRUE")
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok((id, key))
    }

    /// Revokes a key. Returns `true` when a key was actually removed.
    pub async fn revoke_api_key(&self, id: Uuid) -> anyhow::Result<bool> {
        let result = sqlx::query("DELETE FROM api_keys WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    /// `true` once any admin key has been issued. The bootstrap secret must
    /// not come back even if that key is later revoked.
    pub async fn bootstrap_consumed(&self) -> anyhow::Result<bool> {
        let consumed: Option<bool> =
            sqlx::query_scalar("SELECT consumed FROM admin_bootstrap WHERE singleton = TRUE")
                .fetch_optional(&self.pool)
                .await?;
        Ok(consumed.unwrap_or(true)) // fail closed if the marker row is missing
    }

    pub async fn get_bundle_by_audit_id(&self, audit_id: &str) -> anyhow::Result<Option<Value>> {
        let row: Option<(Value,)> = sqlx::query_as(
            r#"
            SELECT result FROM audits WHERE audit_id = $1
            "#,
        )
        .bind(audit_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(result,)| result))
    }

    /// Lists findings for `audit_id`.
    ///
    /// Takes `&str`, not `Uuid`: `findings.audit_id` is a TEXT column and
    /// every write path binds `AuditBundle::audit_id`, which is a `String`
    /// that need not be a UUID. Demanding a `Uuid` here made `/v1/findings`
    /// reject with 400 an audit whose findings were stored just fine.
    pub async fn list_findings(
        &self,
        audit_id: &str,
        status: Option<&str>,
        severity: Option<&str>,
        rule: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> anyhow::Result<Vec<FindingRow>> {
        self.list_findings_inner(None, audit_id, status, severity, rule, limit, offset)
            .await
    }

    /// Tenant-scoped counterpart of [`Self::list_findings`]. Rows from any
    /// other organization are invisible, not merely unlabelled.
    #[allow(clippy::too_many_arguments)]
    pub async fn list_findings_for_org(
        &self,
        org_id: Uuid,
        audit_id: &str,
        status: Option<&str>,
        severity: Option<&str>,
        rule: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> anyhow::Result<Vec<FindingRow>> {
        self.list_findings_inner(
            Some(org_id),
            audit_id,
            status,
            severity,
            rule,
            limit,
            offset,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn list_findings_inner(
        &self,
        org_id: Option<Uuid>,
        audit_id: &str,
        status: Option<&str>,
        severity: Option<&str>,
        rule: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> anyhow::Result<Vec<FindingRow>> {
        let mut query = String::from(
            r#"
            SELECT id, org_id, audit_id, finding_id, rule, criterion_id, url, target, component_path, status, severity, fingerprint, evidence_kind, evidence_hash, source, details, created_at
            FROM findings
            WHERE audit_id = $1
            "#,
        );
        if org_id.is_some() {
            query.push_str(" AND org_id = $2");
        }
        let mut param_count = if org_id.is_some() { 3 } else { 2 };

        // Stored statuses are `Debug` names (`Fail`, `NeedsReview`); callers send
        // the API vocabulary (`fail`, `needs_review`). Both sides are normalised
        // the same way, see `status_key`.
        if let Some(_status) = status {
            param_count += 1;
            query.push_str(&format!(
                " AND lower(regexp_replace(status, '[-_ ]', '', 'g')) = ${}",
                param_count - 1
            ));
        }
        if let Some(_severity) = severity {
            param_count += 1;
            query.push_str(&format!(" AND severity = ${}", param_count - 1));
        }
        if let Some(_rule) = rule {
            param_count += 1;
            query.push_str(&format!(" AND rule = ${}", param_count - 1));
        }

        query.push_str(" ORDER BY created_at DESC LIMIT $");
        query.push_str(&param_count.to_string());
        param_count += 1;
        query.push_str(" OFFSET $");
        query.push_str(&param_count.to_string());

        // Audited dynamic SQL: every fragment appended above is a fixed literal
        // and a numeric placeholder; all caller-provided values are bound.
        let mut q = sqlx::query_as(sqlx::AssertSqlSafe(query)).bind(audit_id);
        if let Some(org_id) = org_id {
            q = q.bind(org_id);
        }
        if let Some(status) = status {
            q = q.bind(status_key(status));
        }
        if let Some(severity) = severity {
            q = q.bind(severity);
        }
        if let Some(rule) = rule {
            q = q.bind(rule);
        }
        q = q.bind(limit).bind(offset);

        let rows = q.fetch_all(&self.pool).await?;
        Ok(rows)
    }

    pub async fn store_policy_evaluation(
        &self,
        eval: &rgaa_remediation::PolicyResult,
        audit_id: Uuid,
        baseline_id: Option<Uuid>,
    ) -> anyhow::Result<()> {
        sqlx::query(
            r#"
            INSERT INTO policy_evaluations (id, audit_id, baseline_id, passed, failures, warnings, counts, evaluated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, NOW())
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(audit_id)
        .bind(baseline_id)
        .bind(eval.passed)
        .bind(serde_json::to_value(&eval.failures)?)
        .bind(serde_json::to_value(&eval.warnings)?)
        .bind(serde_json::to_value(&eval.counts)?)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

/// Hashes an API key for storage. The raw key is **never** persisted or
/// logged — only its SHA-256 hex digest is stored, and callers must not
/// record the plaintext key in tracing spans or logs.
///
/// # Security
///
/// Uses SHA-256 (not a password hash) because API keys are already
/// high-entropy random values; the goal is to prevent key exfiltration
/// from a database dump, not to slow down brute force.
pub fn hash_api_key(key: &str) -> String {
    use sha2::Digest;
    let mut hasher = sha2::Sha256::new();
    hasher.update(key.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Comparison key for a status: lowercase, with `-`, `_` and spaces removed.
/// `Fail`, `fail` and `needs_review` / `NeedsReview` map to the same key, which
/// is what the SQL side computes with `regexp_replace` + `lower`.
fn status_key(status: &str) -> String {
    status
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Full-content SHA-256 of a bundle, hex encoded.
///
/// Hashing the complete serialized bundle (rather than a hand-picked set of
/// fields with `DefaultHasher`) means any change to any field produces a new
/// version hash, and the same bytes always produce the same hash. The
/// serialization is deterministic: serde derives emit fields in declaration
/// order and `serde_json` maps are key-sorted unless `preserve_order` is on.
///
/// # Errors
/// Returns [`StorageError::Serialization`] if the bundle cannot be encoded.
pub fn compute_bundle_hash(bundle: &rgaa_core::AuditBundle) -> Result<String, crate::StorageError> {
    use sha2::Digest;
    let bytes = serde_json::to_vec(bundle)?;
    let digest = sha2::Sha256::digest(&bytes);
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod hash_tests {
    use super::*;
    use rgaa_core::{AuditBundle, AuditConfig};

    fn bundle() -> AuditBundle {
        AuditBundle::new("text-id-1", "https://example.test", AuditConfig::default())
    }

    #[test]
    fn bundle_hash_is_a_64_hex_sha256_of_the_full_content() {
        let hash = compute_bundle_hash(&bundle()).expect("hash");
        assert_eq!(hash.len(), 64);
        assert!(hash.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(hash, compute_bundle_hash(&bundle()).expect("hash"));
    }

    #[test]
    fn changing_a_field_outside_the_old_hash_inputs_changes_the_hash() {
        let mut a = bundle();
        let mut b = bundle();
        b.summary.passed = 42; // ignored by the old partial DefaultHasher
        assert_ne!(
            compute_bundle_hash(&a).expect("hash"),
            compute_bundle_hash(&b).expect("hash")
        );

        a.url = "https://other.test".to_string();
        assert_ne!(
            compute_bundle_hash(&bundle()).expect("hash"),
            compute_bundle_hash(&a).expect("hash")
        );
    }
}
