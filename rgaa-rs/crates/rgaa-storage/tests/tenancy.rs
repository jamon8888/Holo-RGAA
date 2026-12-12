//! Tenant isolation at the storage seam.
//!
//! Requires `DATABASE_URL` pointing at a **disposable** database (orgs,
//! bundles and audit rows are created). Run with
//! `DATABASE_URL=... cargo nextest run -p rgaa-storage --test tenancy --run-ignored ignored-only`.

use rgaa_core::{
    AuditBundle, AuditConfig, AuditResult, CheckpointResult, CriterionStatus, Finding,
};
use rgaa_storage::{compute_bundle_hash, PostgresStorage, Repository, Storage, StorageError};

fn bundle(id: &str) -> AuditBundle {
    let mut bundle = AuditBundle::new(id, "https://example.test", AuditConfig::default());

    let mut first = Finding::new("f-1");
    first.rule = "image-alt".to_string();
    first.criterion_id = Some("1.1".parse().unwrap());
    first.url = "https://example.test".to_string();
    first.target = "img".to_string();
    first.status = CriterionStatus::Fail;
    first.source = "axe".to_string();

    let mut second = first.clone();
    second.id = "f-2".to_string();

    bundle.findings = vec![first, second];
    bundle.checkpoints = vec![
        CheckpointResult {
            checkpoint_id: "cp-1".into(),
            criterion_id: "1.1".into(),
            status: CriterionStatus::Fail,
            evidence: Vec::new(),
            summary: "one".into(),
        },
        CheckpointResult {
            checkpoint_id: "cp-2".into(),
            criterion_id: "1.2".into(),
            status: CriterionStatus::Fail,
            evidence: Vec::new(),
            summary: "two".into(),
        },
    ];
    bundle
}

fn audit(id: &str) -> AuditResult {
    AuditResult {
        audit_id: id.to_owned(),
        url: "https://example.test".to_owned(),
        navigateur_audit: None,
        pages: Vec::new(),
        site_criteria: Vec::new(),
        total_criteria: 0,
        passed: 0,
        failed: 0,
        na: 0,
        overall_compliance: 0.0,
        taux_global: 0.0,
        coverage_percent: 0.0,
        automatic_verdict_coverage_percent: 0.0,
        test_evidence_coverage_percent: 0.0,
        verified_compliance_percent: 0.0,
        etat_conformite: "inconnu".to_owned(),
        duration_ms: 0,
        audit_complete: false,
        audit_type: rgaa_core::AuditType::Complet,
        domain_observations: Vec::new(),
    }
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing at a disposable PostgreSQL database"]
async fn audit_save_is_idempotent_conflict_safe_and_tenant_scoped() {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL to a disposable database");
    let storage = PostgresStorage::new(&url)
        .await
        .expect("connect and provision schema");
    let repo = Repository::new(storage.pool());
    let suffix = uuid::Uuid::new_v4();
    let org_a = repo
        .create_organization(&format!("audit-contract-a-{suffix}"), "free")
        .await
        .expect("org A");
    let org_b = repo
        .create_organization(&format!("audit-contract-b-{suffix}"), "free")
        .await
        .expect("org B");
    let id = uuid::Uuid::new_v4().to_string();
    let original = audit(&id);

    assert_eq!(
        storage
            .save_audit_for_org(org_a.id, &original)
            .await
            .unwrap(),
        id
    );
    assert_eq!(
        storage
            .save_audit_for_org(org_a.id, &original)
            .await
            .unwrap(),
        id
    );
    let mut changed = original.clone();
    changed.taux_global = 100.0;
    assert!(matches!(
        storage.save_audit_for_org(org_a.id, &changed).await,
        Err(StorageError::Conflict(_))
    ));
    assert!(storage
        .get_audit_for_org(org_b.id, &id)
        .await
        .expect("foreign read")
        .is_none());
    assert!(matches!(
        storage.save_audit_for_org(org_b.id, &original).await,
        Err(StorageError::NotFound(_))
    ));
    storage
        .delete_audit_for_org(org_a.id, &id)
        .await
        .expect("cleanup audit");
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a disposable PostgreSQL database"]
async fn org_isolation_stale_children_hash_and_cascade() {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL to a disposable database");
    assert!(sqlx::migrate!("./migrations")
        .migrations
        .iter()
        .any(|migration| migration.version == 4 && migration.no_tx));

    let storage = PostgresStorage::new(&url)
        .await
        .expect("connect and provision schema");
    let repo = Repository::new(storage.pool());
    let org_a = repo
        .create_organization("tenant-a-test", "free")
        .await
        .expect("org A");
    let org_b = repo
        .create_organization("tenant-b-test", "free")
        .await
        .expect("org B");
    let audit_id = format!("tenant-text-id-{}", uuid::Uuid::new_v4());

    let mut payload = bundle(&audit_id);
    storage
        .put_bundle_for_org(org_a.id, &payload)
        .await
        .expect("write in org A");

    // Cross-org read is indistinguishable from a missing row.
    assert!(storage
        .get_bundle_for_org(org_b.id, &audit_id)
        .await
        .expect("read in org B")
        .is_none());
    assert!(storage
        .get_bundle_for_org(org_a.id, &audit_id)
        .await
        .expect("read in org A")
        .is_some());

    // Cross-org write cannot take over the id.
    assert!(storage
        .put_bundle_for_org(org_b.id, &payload)
        .await
        .is_err());

    // Full-content hash is stored, not the old partial DefaultHasher value.
    let hashes: Vec<String> = sqlx::query_scalar(
        "SELECT bundle_hash FROM audit_bundle_versions WHERE audit_id = $1 ORDER BY version",
    )
    .bind(&audit_id)
    .fetch_all(storage.pool())
    .await
    .expect("hashes");
    assert_eq!(
        hashes.first().map(String::as_str),
        Some(compute_bundle_hash(&payload).expect("hash").as_str())
    );

    // Replacing a bundle removes children absent from the new one, in the
    // same transaction as the upsert.
    payload.findings.pop();
    payload.checkpoints.pop();
    storage
        .put_bundle_for_org(org_a.id, &payload)
        .await
        .expect("replace bundle");
    let findings = repo
        .list_findings_for_org(org_a.id, &audit_id, None, None, None, 100, 0)
        .await
        .expect("findings after replacement");
    assert_eq!(findings.len(), 1);
    assert!(findings.iter().all(|f| f.org_id == org_a.id));
    let checkpoints: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM checkpoints WHERE audit_id = $1")
            .bind(&audit_id)
            .fetch_one(storage.pool())
            .await
            .expect("checkpoints after replacement");
    assert_eq!(checkpoints, 1, "replacement prunes removed checkpoints");

    // Deleting as the wrong org is a NotFound and removes nothing.
    assert!(storage
        .delete_audit_for_org(org_b.id, &audit_id)
        .await
        .is_err());
    storage
        .delete_audit_for_org(org_a.id, &audit_id)
        .await
        .expect("delete as owner");
    assert!(storage
        .get_bundle_for_org(org_a.id, &audit_id)
        .await
        .expect("read after delete")
        .is_none());
    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM findings WHERE audit_id = $1")
        .bind(&audit_id)
        .fetch_one(storage.pool())
        .await
        .expect("orphan check");
    assert_eq!(remaining, 0, "cascade must not leave stale children");
    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM checkpoints WHERE audit_id = $1")
        .bind(&audit_id)
        .fetch_one(storage.pool())
        .await
        .expect("checkpoint orphan check");
    assert_eq!(remaining, 0, "cascade must not leave stale checkpoints");
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a disposable PostgreSQL database"]
async fn account_scoped_bundle_replacement_prunes_removed_children() {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL to a disposable database");
    let storage = PostgresStorage::new(&url)
        .await
        .expect("connect and migrate schema");
    let repo = Repository::new(storage.pool());
    let org = repo
        .create_organization("account-bundle-replace", "free")
        .await
        .expect("org");
    let account = uuid::Uuid::new_v4();
    sqlx::query(
        "INSERT INTO comptes_clients (id, org_id, nom, statut) VALUES ($1, $2, 'client', 'client')",
    )
    .bind(account)
    .bind(org.id)
    .execute(storage.pool())
    .await
    .expect("account");
    let id = format!("account-replace-{}", uuid::Uuid::new_v4());
    let mut payload = bundle(&id);
    storage
        .put_bundle_for_org_and_compte(org.id, Some(account), &payload)
        .await
        .expect("initial bundle");
    payload.findings.pop();
    payload.checkpoints.pop();
    payload.checkpoints[0].criterion_id = "9.9".into();
    storage
        .put_bundle_for_org_and_compte(org.id, Some(account), &payload)
        .await
        .expect("replacement bundle");
    let criterion: String = sqlx::query_scalar(
        "SELECT criterion_id FROM checkpoints WHERE audit_id=$1 AND checkpoint_id='cp-1'",
    )
    .bind(&id)
    .fetch_one(storage.pool())
    .await
    .expect("checkpoint criterion");
    assert_eq!(criterion, "9.9", "replacement refreshes the criterion");
    let findings: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM findings WHERE audit_id=$1 AND org_id=$2 AND compte_id=$3",
    )
    .bind(&id)
    .bind(org.id)
    .bind(account)
    .fetch_one(storage.pool())
    .await
    .expect("findings");
    let checkpoints: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM checkpoints WHERE audit_id=$1 AND org_id=$2 AND compte_id=$3",
    )
    .bind(&id)
    .bind(org.id)
    .bind(account)
    .fetch_one(storage.pool())
    .await
    .expect("checkpoints");
    assert_eq!((findings, checkpoints), (1, 1));
    sqlx::query("DELETE FROM audit_logs WHERE audit_id=$1 AND org_id=$2")
        .bind(&id)
        .bind(org.id)
        .execute(storage.pool())
        .await
        .expect("cleanup logs");
    sqlx::query("DELETE FROM audit_bundle_versions WHERE audit_id=$1 AND org_id=$2")
        .bind(&id)
        .bind(org.id)
        .execute(storage.pool())
        .await
        .expect("cleanup bundles");
    sqlx::query("DELETE FROM audits WHERE id=$1 AND org_id=$2")
        .bind(&id)
        .bind(org.id)
        .execute(storage.pool())
        .await
        .expect("cleanup audit");
    sqlx::query("DELETE FROM organizations WHERE id=$1")
        .bind(org.id)
        .execute(storage.pool())
        .await
        .expect("cleanup");
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a disposable PostgreSQL database"]
async fn account_scoped_writes_refuse_foreign_orgs_foreign_accounts_and_reassignment() {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL to a disposable database");
    let storage = PostgresStorage::new(&url)
        .await
        .expect("connect and migrate schema");
    let repo = Repository::new(storage.pool());
    let org_a = repo
        .create_organization("acct-guard-a", "free")
        .await
        .expect("org A");
    let org_b = repo
        .create_organization("acct-guard-b", "free")
        .await
        .expect("org B");
    let mut accounts = Vec::new();
    for org in [&org_a, &org_b, &org_a] {
        let id = uuid::Uuid::new_v4();
        sqlx::query(
            "INSERT INTO comptes_clients (id, org_id, nom, statut) VALUES ($1, $2, 'client', 'client')",
        )
        .bind(id)
        .bind(org.id)
        .execute(storage.pool())
        .await
        .expect("account");
        accounts.push(id);
    }
    let (acct_a, acct_b, acct_a2) = (accounts[0], accounts[1], accounts[2]);

    // Idempotent audit retries must preserve the requested account association.
    let audit_id = uuid::Uuid::new_v4().to_string();
    let account_audit = audit(&audit_id);
    storage
        .save_audit_for_org_and_compte(org_a.id, Some(acct_a), &account_audit)
        .await
        .expect("initial account-scoped audit");
    storage
        .save_audit_for_org_and_compte(org_a.id, Some(acct_a), &account_audit)
        .await
        .expect("same-account retry");
    assert!(matches!(
        storage
            .save_audit_for_org_and_compte(org_a.id, None, &account_audit)
            .await,
        Err(StorageError::Conflict(_))
    ));
    assert!(matches!(
        storage
            .save_audit_for_org_and_compte(org_a.id, Some(acct_a2), &account_audit)
            .await,
        Err(StorageError::Conflict(_))
    ));

    let id = format!("account-guard-{}", uuid::Uuid::new_v4());
    let payload = bundle(&id);
    storage
        .put_bundle_for_org_and_compte(org_a.id, Some(acct_a), &payload)
        .await
        .expect("owner writes");

    // Another organization cannot overwrite the audit or its children.
    let mut hostile = bundle(&id);
    hostile.findings[0].rule = "hostile-rule".into();
    assert!(matches!(
        storage
            .put_bundle_for_org_and_compte(org_b.id, Some(acct_b), &hostile)
            .await,
        Err(StorageError::NotFound(_))
    ));
    let rule: String =
        sqlx::query_scalar("SELECT rule FROM findings WHERE audit_id=$1 AND finding_id='f-1'")
            .bind(&id)
            .fetch_one(storage.pool())
            .await
            .expect("rule");
    assert_eq!(rule, "image-alt", "foreign write must not touch children");

    // Same org, another account: refused, nothing moves.
    assert!(matches!(
        storage
            .put_bundle_for_org_and_compte(org_a.id, Some(acct_a2), &payload)
            .await,
        Err(StorageError::Conflict(_))
    ));
    let moved: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM findings WHERE audit_id=$1 AND compte_id IS DISTINCT FROM $2",
    )
    .bind(&id)
    .bind(acct_a)
    .fetch_one(storage.pool())
    .await
    .expect("moved");
    assert_eq!(moved, 0);

    // A replacement refreshes the audit row, not only its JSON.
    let mut replacement = bundle(&id);
    replacement.url = "https://replacement.test".into();
    storage
        .put_bundle_for_org_and_compte(org_a.id, Some(acct_a), &replacement)
        .await
        .expect("replacement");
    let url: String = sqlx::query_scalar("SELECT url FROM audits WHERE id=$1")
        .bind(&id)
        .fetch_one(storage.pool())
        .await
        .expect("url");
    assert_eq!(url, "https://replacement.test");

    // A foreign account is a NotFound, not a database error, for both writers.
    let fresh = format!("account-guard-{}", uuid::Uuid::new_v4());
    assert!(matches!(
        storage
            .put_bundle_for_org_and_compte(org_a.id, Some(acct_b), &bundle(&fresh))
            .await,
        Err(StorageError::NotFound(_))
    ));
    assert!(matches!(
        storage
            .save_audit_for_org_and_compte(
                org_a.id,
                Some(acct_b),
                &audit(&uuid::Uuid::new_v4().to_string())
            )
            .await,
        Err(StorageError::NotFound(_))
    ));

    // Deleting the organizations cascades the accounts and their artifacts.
    for org in [org_a.id, org_b.id] {
        sqlx::query("DELETE FROM audit_logs WHERE org_id=$1")
            .bind(org)
            .execute(storage.pool())
            .await
            .expect("logs");
        sqlx::query("DELETE FROM audit_bundle_versions WHERE org_id=$1")
            .bind(org)
            .execute(storage.pool())
            .await
            .expect("versions");
        sqlx::query("DELETE FROM audits WHERE org_id=$1")
            .bind(org)
            .execute(storage.pool())
            .await
            .expect("audits");
        sqlx::query("DELETE FROM organizations WHERE id=$1")
            .bind(org)
            .execute(storage.pool())
            .await
            .expect("org");
    }
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a disposable PostgreSQL database"]
async fn account_purge_cascades_capture_dom_bundle_and_derivatives() {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL to a disposable database");
    let storage = PostgresStorage::new(&url)
        .await
        .expect("connect and provision schema");
    let repo = Repository::new(storage.pool());
    let org = repo
        .create_organization("account-purge-test", "free")
        .await
        .expect("organization");
    let account = uuid::Uuid::new_v4();
    let survivor = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO comptes_clients (id, org_id, nom, statut) VALUES ($1, $2, 'purged', 'client'), ($3, $2, 'survivor', 'client')")
        .bind(account)
        .bind(org.id)
        .bind(survivor)
        .execute(storage.pool())
        .await
        .expect("accounts");

    let audit_id = format!("account-purge-{}", uuid::Uuid::new_v4());
    let survivor_audit_id = format!("account-survivor-{}", uuid::Uuid::new_v4());
    for (id, compte_id) in [(&audit_id, account), (&survivor_audit_id, survivor)] {
        sqlx::query(
            "INSERT INTO audits (id, url, data, taux_global, etat_conformite, org_id, compte_id) \
             VALUES ($1, 'https://example.test', '{\"capture\":\"png\",\"dom\":\"html\"}', 0, 'inconnu', $2, $3)",
        )
        .bind(id)
        .bind(org.id)
        .bind(compte_id)
        .execute(storage.pool())
        .await
        .expect("audit with capture and DOM");
    }
    sqlx::query(
        "INSERT INTO findings (id, audit_id, finding_id, rule, url, target, status, fingerprint, source, org_id, compte_id) \
         VALUES ($1, $2, 'finding', 'image-alt', 'https://example.test', 'img', 'fail', 'hash', 'axe', $3, $4)",
    )
    .bind(uuid::Uuid::new_v4())
    .bind(&audit_id)
    .bind(org.id)
    .bind(account)
    .execute(storage.pool())
    .await
    .expect("finding");
    sqlx::query(
        "INSERT INTO audit_bundle_versions (id, audit_id, version, bundle_hash, schema_version, org_id, compte_id) \
         VALUES ($1, $2, 1, 'bundle-hash', '1', $3, $4)",
    )
    .bind(uuid::Uuid::new_v4())
    .bind(&audit_id)
    .bind(org.id)
    .bind(account)
    .execute(storage.pool())
    .await
    .expect("bundle");
    sqlx::query(
        "INSERT INTO checkpoints (id, audit_id, checkpoint_id, criterion_id, status, summary, org_id, compte_id) \
         VALUES ($1, $2, 'checkpoint', '1.1', 'fail', 'summary', $3, $4)",
    )
    .bind(uuid::Uuid::new_v4())
    .bind(&audit_id)
    .bind(org.id)
    .bind(account)
    .execute(storage.pool())
    .await
    .expect("checkpoint");
    sqlx::query(
        "INSERT INTO audit_logs (id, audit_id, action, org_id, compte_id) \
         VALUES ($1, $2, 'captured', $3, $4)",
    )
    .bind(format!("purge-log-{}", uuid::Uuid::new_v4()))
    .bind(&audit_id)
    .bind(org.id)
    .bind(account)
    .execute(storage.pool())
    .await
    .expect("audit log");
    sqlx::query(
        "INSERT INTO audit_batches (batch_id, record, org_id, created_at, expires_at, compte_id) \
         VALUES ($1, '{}', $2, now(), now(), $3)",
    )
    .bind(format!("purge-batch-{}", uuid::Uuid::new_v4()))
    .bind(org.id)
    .bind(account)
    .execute(storage.pool())
    .await
    .expect("audit batch");

    sqlx::query("DELETE FROM comptes_clients WHERE org_id = $1 AND id = $2")
        .bind(org.id)
        .bind(account)
        .execute(storage.pool())
        .await
        .expect("purge account");
    for query in [
        "SELECT count(*) FROM audits WHERE org_id = $1 AND compte_id = $2",
        "SELECT count(*) FROM findings WHERE org_id = $1 AND compte_id = $2",
        "SELECT count(*) FROM checkpoints WHERE org_id = $1 AND compte_id = $2",
        "SELECT count(*) FROM audit_bundle_versions WHERE org_id = $1 AND compte_id = $2",
        "SELECT count(*) FROM audit_logs WHERE org_id = $1 AND compte_id = $2",
        "SELECT count(*) FROM audit_batches WHERE org_id = $1 AND compte_id = $2",
    ] {
        let count: i64 = sqlx::query_scalar(query)
            .bind(org.id)
            .bind(account)
            .fetch_one(storage.pool())
            .await
            .expect("purged rows");
        assert_eq!(count, 0, "purge left account artifacts");
    }
    let survivor_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audits WHERE org_id = $1 AND compte_id = $2")
            .bind(org.id)
            .bind(survivor)
            .fetch_one(storage.pool())
            .await
            .expect("survivor audit");
    assert_eq!(survivor_count, 1, "purge crossed account boundary");

    // audits.org_id has no ON DELETE CASCADE (003_tenancy.sql), so the surviving audit must go first.
    sqlx::query("DELETE FROM audits WHERE org_id = $1")
        .bind(org.id)
        .execute(storage.pool())
        .await
        .expect("cleanup audits");
    sqlx::query("DELETE FROM organizations WHERE id = $1")
        .bind(org.id)
        .execute(storage.pool())
        .await
        .expect("cleanup organization");
}
