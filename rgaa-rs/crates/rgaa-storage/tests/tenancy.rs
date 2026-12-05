//! Tenant isolation at the storage seam.
//!
//! Requires `DATABASE_URL` pointing at a **disposable** database (orgs,
//! bundles and audit rows are created). Run with
//! `DATABASE_URL=... cargo nextest run -p rgaa-storage --test tenancy --run-ignored ignored-only`.

use rgaa_core::{AuditBundle, AuditConfig, CheckpointResult, CriterionStatus, Finding};
use rgaa_storage::{compute_bundle_hash, PostgresStorage, Repository, Storage};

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
