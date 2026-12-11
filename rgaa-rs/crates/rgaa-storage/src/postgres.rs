use async_trait::async_trait;
use chrono::{DateTime, Utc};
use rgaa_core::{AuditBundle, AuditResult, ReviewDecision};
use serde_json::Value;
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::Executor;
use std::time::Duration;
use uuid::Uuid;

use crate::repository::compute_bundle_hash;
use crate::{legacy_org_id, AuditSummary, Storage, StorageError};

/// Max simultaneous connections in the pool. Sized for the batch operating
/// point (#42: 8 concurrent audits) plus headroom for `save_audit_log` and
/// admin/listing calls sharing the pool, without dedicating a whole
/// connection to every one of the 8.
const MAX_POOL_CONNECTIONS: u32 = 10;
/// How long a caller waits for a free connection before giving up loudly
/// instead of queueing indefinitely under a connection-pool burst.
const POOL_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(10);
/// Cap each statement at 30 seconds so one query cannot hold a pooled connection indefinitely.
const STATEMENT_TIMEOUT_SQL: &str = "SET statement_timeout = 30000";

pub struct PostgresStorage {
    pool: PgPool,
}

impl PostgresStorage {
    pub async fn new(database_url: &str) -> Result<Self, StorageError> {
        let pool = PgPoolOptions::new()
            .max_connections(MAX_POOL_CONNECTIONS)
            .acquire_timeout(POOL_ACQUIRE_TIMEOUT)
            .after_connect(|conn, _meta| {
                Box::pin(async move {
                    conn.execute(STATEMENT_TIMEOUT_SQL).await?;
                    Ok(())
                })
            })
            .connect(database_url)
            .await?;

        // Single schema source: migrations/001 (the union of legacy /audit
        // columns and every /v1 table/column). Replaces the old inline DDL
        // that created only `audits`+`audit_logs` and left /v1 500-ing.
        sqlx::migrate!("./migrations").run(&pool).await?;

        Ok(Self { pool })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

/// Listing-only projection: never selects the `data` JSONB column, which
/// holds the whole `AuditResult` (every page, finding, and violation) —
/// `list_audits` only ever needed the summary fields already in
/// `AuditSummary`, so reading `data` on every row was pure waste that grows
/// with the number of audits listed, not just the number of pages shown.
#[derive(sqlx::FromRow)]
struct AuditSummaryDbRow {
    id: String,
    url: String,
    taux_global: f64,
    etat_conformite: String,
    created_at: DateTime<Utc>,
}

/// Hard ceiling on `list_audits`' page size, regardless of what a caller
/// requests, so listing stays fast even at thousands of audits.
const MAX_LIST_PAGE_SIZE: usize = 200;

/// An account id that is unknown or owned by another organization violates the
/// composite `(org_id, compte_id)` FK. Report it as `NotFound` (a 404, without
/// revealing the owner) instead of a generic database error (a 500).
fn compte_fk_error(error: sqlx::Error, compte_id: Option<Uuid>) -> StorageError {
    match (&error, compte_id) {
        (sqlx::Error::Database(db), Some(compte_id))
            if db.is_foreign_key_violation()
                && db.constraint().is_some_and(|c| c.ends_with("_compte")) =>
        {
            StorageError::NotFound(compte_id.to_string())
        }
        _ => error.into(),
    }
}

#[async_trait]
impl Storage for PostgresStorage {
    // Unscoped callers (orchestrator, CLI, MCP) keep their old behaviour:
    // they read and write the legacy organization, not every organization.
    async fn save_audit(&self, audit: &AuditResult) -> Result<String, StorageError> {
        self.save_audit_for_org(legacy_org_id(), audit).await
    }

    async fn get_audit(&self, id: &str) -> Result<Option<AuditResult>, StorageError> {
        self.get_audit_for_org(legacy_org_id(), id).await
    }

    async fn list_audits(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<AuditSummary>, StorageError> {
        self.list_audits_for_org(legacy_org_id(), limit, offset)
            .await
    }

    async fn delete_audit(&self, id: &str) -> Result<(), StorageError> {
        self.delete_audit_for_org(legacy_org_id(), id).await
    }

    async fn save_audit_log(
        &self,
        audit_id: &str,
        action: &str,
        details: Option<Value>,
    ) -> Result<String, StorageError> {
        let id = Uuid::new_v4().to_string();
        sqlx::query(
            r#"
            INSERT INTO audit_logs (id, audit_id, action, timestamp, details)
            VALUES ($1, $2, $3, NOW(), $4)
            "#,
        )
        .bind(&id)
        .bind(audit_id)
        .bind(action)
        .bind(details)
        .execute(&self.pool)
        .await?;
        Ok(id)
    }

    fn pool(&self) -> &PgPool {
        &self.pool
    }

    async fn put_bundle(&self, bundle: &AuditBundle) -> Result<(), StorageError> {
        self.put_bundle_for_org(legacy_org_id(), bundle).await
    }

    async fn get_bundle_by_audit_id(
        &self,
        audit_id: &str,
    ) -> Result<Option<AuditBundle>, StorageError> {
        self.get_bundle_for_org(legacy_org_id(), audit_id).await
    }

    async fn save_review_decision(
        &self,
        org_id: Uuid,
        decision: &ReviewDecision,
    ) -> Result<Uuid, StorageError> {
        let id = Uuid::new_v4();
        let data = serde_json::to_value(decision)?;
        sqlx::query(
            "INSERT INTO review_decisions (id, org_id, account, evidence_digest, control_version, signature, decision, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, NOW())",
        )
        .bind(id)
        .bind(org_id)
        .bind(decision.account.as_deref())
        .bind(decision.evidence_digest.as_deref())
        .bind(decision.control_version.as_deref())
        .bind(decision.signature.as_deref())
        .bind(data)
        .execute(&self.pool)
        .await?;
        Ok(id)
    }

    async fn save_audit_for_org(
        &self,
        org_id: Uuid,
        audit: &AuditResult,
    ) -> Result<String, StorageError> {
        let audit_uuid =
            Uuid::parse_str(&audit.audit_id).map_err(|_| StorageError::InvalidAuditId)?;
        let id = audit_uuid.to_string();

        let data = serde_json::to_value(audit)?;
        let written = sqlx::query(
            r#"
            INSERT INTO audits (id, url, data, taux_global, etat_conformite, org_id, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, NOW(), NOW())
            ON CONFLICT (id) DO NOTHING
            "#,
        )
        .bind(&id)
        .bind(&audit.url)
        .bind(&data)
        .bind(audit.taux_global)
        .bind(&audit.etat_conformite)
        .bind(org_id)
        .execute(&self.pool)
        .await?;

        if written.rows_affected() == 0 {
            return match self.get_audit_for_org(org_id, &id).await? {
                None => Err(StorageError::NotFound(id)),
                Some(existing) => {
                    if serde_json::to_value(existing)? == data {
                        Ok(id)
                    } else {
                        Err(StorageError::Conflict(id))
                    }
                }
            };
        }

        Ok(id)
    }

    async fn save_audit_for_org_and_compte(
        &self,
        org_id: Uuid,
        compte_id: Option<Uuid>,
        audit: &AuditResult,
    ) -> Result<String, StorageError> {
        let audit_uuid =
            Uuid::parse_str(&audit.audit_id).map_err(|_| StorageError::InvalidAuditId)?;
        let id = audit_uuid.to_string();
        let data = serde_json::to_value(audit)?;
        let mut tx = self.pool.begin().await?;
        let written = sqlx::query(
            "INSERT INTO audits (id, url, data, taux_global, etat_conformite, org_id, compte_id, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $7, NOW(), NOW()) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id).bind(&audit.url).bind(&data).bind(audit.taux_global)
        .bind(&audit.etat_conformite).bind(org_id).bind(compte_id)
        .execute(&mut *tx).await
        .map_err(|e| compte_fk_error(e, compte_id))?;
        if written.rows_affected() == 0 {
            let existing: Option<(Option<Uuid>, sqlx::types::Json<Value>)> = sqlx::query_as(
                "SELECT compte_id, data FROM audits WHERE id = $1 AND org_id = $2 FOR UPDATE",
            )
            .bind(&id)
            .bind(org_id)
            .fetch_optional(&mut *tx)
            .await?;
            return match existing {
                None => Err(StorageError::NotFound(id)),
                Some((stored_compte, sqlx::types::Json(stored_data)))
                    if stored_compte == compte_id && stored_data == data =>
                {
                    tx.commit().await?;
                    Ok(id)
                }
                Some(_) => Err(StorageError::Conflict(id)),
            };
        }
        tx.commit().await?;
        Ok(id)
    }

    async fn get_audit_for_org(
        &self,
        org_id: Uuid,
        id: &str,
    ) -> Result<Option<AuditResult>, StorageError> {
        let Ok(id) = Uuid::parse_str(id) else {
            return Ok(None);
        };
        let id = id.to_string();
        let row: Option<(sqlx::types::Json<AuditResult>,)> =
            sqlx::query_as("SELECT data FROM audits WHERE id = $1 AND org_id = $2")
                .bind(&id)
                .bind(org_id)
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.map(|(data,)| data.0))
    }

    async fn list_audits_for_org(
        &self,
        org_id: Uuid,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<AuditSummary>, StorageError> {
        let limit = limit.clamp(1, MAX_LIST_PAGE_SIZE);
        let offset = offset.min(i64::MAX as usize);
        let rows: Vec<AuditSummaryDbRow> = sqlx::query_as(
            r#"
            SELECT id, url, taux_global, etat_conformite, created_at
            FROM audits
            WHERE org_id = $1
            ORDER BY created_at DESC, id DESC
            LIMIT $2 OFFSET $3
            "#,
        )
        .bind(org_id)
        .bind(limit as i64)
        .bind(offset as i64)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| AuditSummary {
                id: r.id,
                url: r.url,
                taux_global: r.taux_global,
                etat_conformite: r.etat_conformite,
                created_at: r.created_at,
            })
            .collect())
    }

    async fn delete_audit_for_org(&self, org_id: Uuid, id: &str) -> Result<(), StorageError> {
        let mut tx = self.pool.begin().await?;
        let owner: Option<(Uuid,)> =
            sqlx::query_as("SELECT org_id FROM audits WHERE id = $1 AND org_id = $2 FOR UPDATE")
                .bind(id)
                .bind(org_id)
                .fetch_optional(&mut *tx)
                .await?;
        if owner.is_none() {
            return Err(StorageError::NotFound(id.to_string()));
        }
        // FKs would cascade the children, but doing it explicitly keeps the
        // delete a single auditable transaction and also covers rows written
        // before the FK existed.
        for statement in [
            "DELETE FROM findings WHERE audit_id = $1 AND org_id = $2",
            "DELETE FROM checkpoints WHERE audit_id = $1 AND org_id = $2",
            "DELETE FROM audit_bundle_versions WHERE audit_id = $1 AND org_id = $2",
            "DELETE FROM audit_logs WHERE audit_id = $1 AND org_id = $2",
        ] {
            sqlx::query(statement)
                .bind(id)
                .bind(org_id)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("DELETE FROM audits WHERE id = $1 AND org_id = $2")
            .bind(id)
            .bind(org_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn put_bundle_for_org(
        &self,
        org_id: Uuid,
        bundle: &AuditBundle,
    ) -> Result<(), StorageError> {
        let mut tx = self.pool.begin().await?;

        // Refuse to let another organization take over an existing audit id.
        // Reporting it as NotFound keeps the id's owner private.
        let owner: Option<(Uuid,)> =
            sqlx::query_as("SELECT org_id FROM audits WHERE id = $1 FOR UPDATE")
                .bind(&bundle.audit_id)
                .fetch_optional(&mut *tx)
                .await?;
        if let Some((owner,)) = owner {
            if owner != org_id {
                return Err(StorageError::NotFound(bundle.audit_id.clone()));
            }
        }

        let passed = bundle.summary.passed;
        let failed = bundle.summary.failed;
        let total_checked = passed as f64 + failed as f64;
        let taux_global = if total_checked > 0.0 {
            (passed as f64 / total_checked) * 100.0
        } else {
            0.0
        };
        // A bundle's `audit_complete` covers automatic verdicts only. The
        // server has not verified every human decision and its evidence.
        let etat_conformite = "incomplet";

        let written = sqlx::query(
            r#"
            INSERT INTO audits (id, url, data, taux_global, etat_conformite, schema_version, audit_id, config, org_id, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, NOW(), NOW())
            ON CONFLICT (id) DO UPDATE SET
                url = EXCLUDED.url,
                data = EXCLUDED.data,
                taux_global = EXCLUDED.taux_global,
                etat_conformite = EXCLUDED.etat_conformite,
                audit_id = EXCLUDED.audit_id,
                schema_version = EXCLUDED.schema_version,
                config = EXCLUDED.config,
                updated_at = NOW()
            WHERE audits.org_id = EXCLUDED.org_id
            "#,
        )
        .bind(&bundle.audit_id)
        .bind(&bundle.url)
        .bind(serde_json::to_value(bundle)?)
        .bind(taux_global)
        .bind(etat_conformite)
        .bind(&bundle.schema_version)
        .bind(&bundle.audit_id)
        .bind(serde_json::to_value(&bundle.config)?)
        .bind(org_id)
        .execute(&mut *tx)
        .await?;
        if written.rows_affected() == 0 {
            return Err(StorageError::NotFound(bundle.audit_id.clone()));
        }

        let finding_ids: Vec<String> = bundle.findings.iter().map(|f| f.id.clone()).collect();
        for finding in &bundle.findings {
            sqlx::query(
                r#"
                INSERT INTO findings (id, audit_id, finding_id, rule, criterion_id, url, target, component_path, status, severity, fingerprint, evidence_kind, evidence_hash, source, details, org_id, created_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, NOW())
                ON CONFLICT (audit_id, finding_id) DO UPDATE SET
                    rule = EXCLUDED.rule,
                    criterion_id = EXCLUDED.criterion_id,
                    url = EXCLUDED.url,
                    target = EXCLUDED.target,
                    component_path = EXCLUDED.component_path,
                    status = EXCLUDED.status,
                    severity = EXCLUDED.severity,
                    fingerprint = EXCLUDED.fingerprint,
                    evidence_kind = EXCLUDED.evidence_kind,
                    evidence_hash = EXCLUDED.evidence_hash,
                    source = EXCLUDED.source,
                    details = EXCLUDED.details
                "#,
            )
            .bind(Uuid::new_v4())
            .bind(&bundle.audit_id)
            .bind(&finding.id)
            .bind(&finding.rule)
            .bind(
                finding
                    .criterion_id
                    .as_ref()
                    .map(|id| id.finding_wire_id().into_owned()),
            )
            .bind(&finding.url)
            .bind(&finding.target)
            .bind(&finding.component_path)
            .bind(format!("{:?}", finding.status))
            .bind(&finding.severity)
            .bind(rgaa_core::FindingFingerprint::from_finding(finding))
            .bind(finding.evidence.iter().map(|e| e.kind.clone()).collect::<Vec<_>>())
            .bind(finding.evidence.iter().map(|e| e.hash.clone()).collect::<Vec<_>>())
            .bind(&finding.source)
            .bind(serde_json::to_value(&finding.details)?)
            .bind(org_id)
            .execute(&mut *tx)
            .await?;
        }
        // A replacement bundle is authoritative: children absent from it must
        // not survive as stale evidence. Done in the same transaction as the
        // upsert so a partial write can never be observed.
        sqlx::query(
            "DELETE FROM findings WHERE audit_id = $1 AND org_id = $2 AND NOT (finding_id = ANY($3))",
        )
        .bind(&bundle.audit_id)
        .bind(org_id)
        .bind(&finding_ids)
        .execute(&mut *tx)
        .await?;

        let checkpoint_ids: Vec<String> = bundle
            .checkpoints
            .iter()
            .map(|c| c.checkpoint_id.clone())
            .collect();
        for checkpoint in &bundle.checkpoints {
            sqlx::query(
                r#"
                INSERT INTO checkpoints (id, audit_id, checkpoint_id, criterion_id, status, evidence, summary, org_id, created_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NOW())
                ON CONFLICT (audit_id, checkpoint_id) DO UPDATE SET
                    criterion_id = EXCLUDED.criterion_id,
                    status = EXCLUDED.status,
                    evidence = EXCLUDED.evidence,
                    summary = EXCLUDED.summary
                "#,
            )
            .bind(Uuid::new_v4())
            .bind(&bundle.audit_id)
            .bind(&checkpoint.checkpoint_id)
            .bind(&checkpoint.criterion_id)
            .bind(format!("{:?}", checkpoint.status))
            .bind(serde_json::to_value(&checkpoint.evidence)?)
            .bind(&checkpoint.summary)
            .bind(org_id)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query(
            "DELETE FROM checkpoints WHERE audit_id = $1 AND org_id = $2 AND NOT (checkpoint_id = ANY($3))",
        )
        .bind(&bundle.audit_id)
        .bind(org_id)
        .bind(&checkpoint_ids)
        .execute(&mut *tx)
        .await?;

        // Bundle versions are history, not children to prune: each upload
        // appends one, keyed by (audit_id, version).
        let _version = sqlx::query_scalar::<_, i32>(
            r#"
            INSERT INTO audit_bundle_versions (id, audit_id, version, bundle_hash, schema_version, org_id, uploaded_at)
            VALUES ($1, $2, COALESCE((SELECT MAX(version) FROM audit_bundle_versions WHERE audit_id = $2 AND org_id = $5), 0) + 1, $3, $4, $5, NOW())
            ON CONFLICT (audit_id, version) DO NOTHING
            RETURNING version
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(&bundle.audit_id)
        .bind(compute_bundle_hash(bundle)?)
        .bind(&bundle.schema_version)
        .bind(org_id)
        .fetch_optional(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(())
    }

    async fn put_bundle_for_org_and_compte(
        &self,
        org_id: Uuid,
        compte_id: Option<Uuid>,
        bundle: &AuditBundle,
    ) -> Result<(), StorageError> {
        // The account FK is composite (org_id, compte_id), so PostgreSQL rejects
        // cross-organization account ids atomically with the bundle transaction.
        let mut tx = self.pool.begin().await?;
        // Same guard as `put_bundle_for_org`: another organization must not
        // reach (or overwrite the children of) an existing audit id.
        let owner: Option<(Uuid,)> =
            sqlx::query_as("SELECT org_id FROM audits WHERE id = $1 FOR UPDATE")
                .bind(&bundle.audit_id)
                .fetch_optional(&mut *tx)
                .await?;
        if owner.is_some_and(|(owner,)| owner != org_id) {
            return Err(StorageError::NotFound(bundle.audit_id.clone()));
        }
        let data = serde_json::to_value(bundle)?;
        let passed = bundle.summary.passed;
        let failed = bundle.summary.failed;
        let total = passed as f64 + failed as f64;
        let taux = if total > 0.0 {
            passed as f64 / total * 100.0
        } else {
            0.0
        };
        let written = sqlx::query("INSERT INTO audits (id, url, data, taux_global, etat_conformite, schema_version, audit_id, config, org_id, compte_id, created_at, updated_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,NOW(),NOW()) ON CONFLICT (id) DO UPDATE SET url=EXCLUDED.url, data=EXCLUDED.data, taux_global=EXCLUDED.taux_global, etat_conformite=EXCLUDED.etat_conformite, audit_id=EXCLUDED.audit_id, schema_version=EXCLUDED.schema_version, config=EXCLUDED.config, updated_at=NOW() WHERE audits.org_id=EXCLUDED.org_id AND audits.compte_id IS NOT DISTINCT FROM EXCLUDED.compte_id")
            .bind(&bundle.audit_id).bind(&bundle.url).bind(data).bind(taux).bind("incomplet")
            .bind(&bundle.schema_version).bind(&bundle.audit_id).bind(serde_json::to_value(&bundle.config)?)
            .bind(org_id).bind(compte_id).execute(&mut *tx).await
            .map_err(|e| compte_fk_error(e, compte_id))?;
        // The owner is this organization (checked above), so a refused upsert
        // means the audit is already attached to another account (or none):
        // reassigning it would split its children from the audit row.
        if written.rows_affected() == 0 {
            return Err(StorageError::Conflict(bundle.audit_id.clone()));
        }
        let finding_ids: Vec<&str> = bundle.findings.iter().map(|f| f.id.as_str()).collect();
        for finding in &bundle.findings {
            sqlx::query("INSERT INTO findings (id,audit_id,finding_id,rule,criterion_id,url,target,component_path,status,severity,fingerprint,evidence_kind,evidence_hash,source,details,org_id,compte_id,created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,NOW()) ON CONFLICT (audit_id,finding_id) DO UPDATE SET rule=EXCLUDED.rule,criterion_id=EXCLUDED.criterion_id,url=EXCLUDED.url,target=EXCLUDED.target,component_path=EXCLUDED.component_path,status=EXCLUDED.status,severity=EXCLUDED.severity,fingerprint=EXCLUDED.fingerprint,evidence_kind=EXCLUDED.evidence_kind,evidence_hash=EXCLUDED.evidence_hash,source=EXCLUDED.source,details=EXCLUDED.details,compte_id=EXCLUDED.compte_id")
                .bind(Uuid::new_v4()).bind(&bundle.audit_id).bind(&finding.id).bind(&finding.rule)
                .bind(finding.criterion_id.as_ref().map(|id| id.finding_wire_id().into_owned()))
                .bind(&finding.url).bind(&finding.target).bind(&finding.component_path)
                .bind(format!("{:?}", finding.status)).bind(&finding.severity)
                .bind(rgaa_core::FindingFingerprint::from_finding(finding))
                .bind(finding.evidence.iter().map(|e| e.kind.clone()).collect::<Vec<_>>())
                .bind(finding.evidence.iter().map(|e| e.hash.clone()).collect::<Vec<_>>())
                .bind(&finding.source).bind(serde_json::to_value(&finding.details)?).bind(org_id).bind(compte_id)
                .execute(&mut *tx).await?;
        }
        sqlx::query("DELETE FROM findings WHERE audit_id=$1 AND org_id=$2 AND compte_id IS NOT DISTINCT FROM $3 AND NOT (finding_id=ANY($4))")
            .bind(&bundle.audit_id).bind(org_id).bind(compte_id).bind(&finding_ids).execute(&mut *tx).await?;
        let checkpoint_ids: Vec<&str> = bundle
            .checkpoints
            .iter()
            .map(|c| c.checkpoint_id.as_str())
            .collect();
        for checkpoint in &bundle.checkpoints {
            sqlx::query("INSERT INTO checkpoints (id,audit_id,checkpoint_id,criterion_id,status,evidence,summary,org_id,compte_id,created_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,NOW()) ON CONFLICT (audit_id,checkpoint_id) DO UPDATE SET criterion_id=EXCLUDED.criterion_id,status=EXCLUDED.status,evidence=EXCLUDED.evidence,summary=EXCLUDED.summary,compte_id=EXCLUDED.compte_id")
                .bind(Uuid::new_v4()).bind(&bundle.audit_id).bind(&checkpoint.checkpoint_id).bind(&checkpoint.criterion_id)
                .bind(format!("{:?}", checkpoint.status)).bind(serde_json::to_value(&checkpoint.evidence)?).bind(&checkpoint.summary)
                .bind(org_id).bind(compte_id).execute(&mut *tx).await?;
        }
        sqlx::query("DELETE FROM checkpoints WHERE audit_id=$1 AND org_id=$2 AND compte_id IS NOT DISTINCT FROM $3 AND NOT (checkpoint_id=ANY($4))")
            .bind(&bundle.audit_id).bind(org_id).bind(compte_id).bind(&checkpoint_ids).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO audit_bundle_versions (id,audit_id,version,bundle_hash,schema_version,org_id,compte_id,uploaded_at) VALUES ($1,$2,COALESCE((SELECT MAX(version) FROM audit_bundle_versions WHERE audit_id=$2 AND org_id=$5 AND compte_id IS NOT DISTINCT FROM $6),0)+1,$3,$4,$5,$6,NOW()) ON CONFLICT (audit_id,version) DO NOTHING")
            .bind(Uuid::new_v4()).bind(&bundle.audit_id).bind(compute_bundle_hash(bundle)?).bind(&bundle.schema_version).bind(org_id).bind(compte_id).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO audit_logs (id,audit_id,action,org_id,compte_id,timestamp) VALUES ($1,$2,'bundle_saved',$3,$4,NOW())")
            .bind(Uuid::new_v4()).bind(&bundle.audit_id).bind(org_id).bind(compte_id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn get_bundle_for_org(
        &self,
        org_id: Uuid,
        audit_id: &str,
    ) -> Result<Option<AuditBundle>, StorageError> {
        let row: Option<(Value,)> = sqlx::query_as(
            r#"
            SELECT data FROM audits
            WHERE audit_id = $1 AND org_id = $2
            ORDER BY updated_at DESC LIMIT 1
            "#,
        )
        .bind(audit_id)
        .bind(org_id)
        .fetch_optional(&self.pool)
        .await?;

        row.map(|(data,)| serde_json::from_value(data).map_err(StorageError::from))
            .transpose()
    }
}
