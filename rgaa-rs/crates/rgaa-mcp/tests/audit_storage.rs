//! ADR 0009, tranche 1 (#622): an audit run through `audit_url` is stored
//! under its own id and `get_audit_result` reads it back; when it cannot be
//! stored, the response says so instead of handing out a dead id.

use rgaa_core::{AuditType, CrawlConfig};
use rgaa_mcp::server::{
    AuditOrchestrationService, AuditStorageService, LocalAuditStorage, NoOpStorageService,
    RemediationServiceImpl,
};
use rgaa_mcp::{
    AuditUrlInput, GetAuditInput, LazyObscuraBridge, ObscuraAnalyzeService, ObscuraGuidedService,
    ToolServer,
};
use rmcp::handler::server::wrapper::Parameters;
use std::sync::Arc;

const AUDIT_ID: &str = "pipeline-audit-622";

/// Stands in for the crawl: returns a finished audit with a pipeline id.
struct FixedAudit;

impl AuditOrchestrationService for FixedAudit {
    fn run_audit(
        &self,
        url: &str,
        _config: &CrawlConfig,
        audit_type: AuditType,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<rgaa_core::AuditResult, String>> + Send + '_>,
    > {
        let url = url.to_owned();
        Box::pin(async move {
            Ok(rgaa_core::AuditResult {
                audit_id: AUDIT_ID.to_owned(),
                navigateur_audit: None,
                url,
                pages: Vec::new(),
                site_criteria: Vec::new(),
                total_criteria: 0,
                passed: 0,
                failed: 0,
                na: 0,
                overall_compliance: 62.5,
                taux_global: 62.5,
                coverage_percent: 0.0,
                automatic_verdict_coverage_percent: 0.0,
                test_evidence_coverage_percent: 0.0,
                verified_compliance_percent: 0.0,
                etat_conformite: "partielle".to_owned(),
                duration_ms: 1,
                audit_complete: false,
                audit_type,
            })
        })
    }
}

fn server(storage: Arc<dyn AuditStorageService>) -> ToolServer {
    // Never started: no tool here touches the browser.
    let bridge = Arc::new(LazyObscuraBridge::new(
        rgaa_obscura::ObscuraBridge::with_binary_path("/nonexistent/obscura-binary".into()),
    ));
    ToolServer::new(
        Arc::new(ObscuraAnalyzeService::new(Arc::clone(&bridge))),
        Arc::new(RemediationServiceImpl::default()),
        Arc::new(ObscuraGuidedService::new(bridge)),
        Arc::new(FixedAudit),
        storage,
    )
    .with_license(Arc::new(rgaa_license::LicenseGate::unrestricted()))
}

fn audit_input() -> AuditUrlInput {
    AuditUrlInput {
        url: "https://example.test/".into(),
        audit_type: AuditType::Complet,
        config: None,
        timeout_ms: None,
    }
}

#[tokio::test]
async fn an_audit_run_by_audit_url_is_read_back_by_its_id() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let server = server(Arc::new(LocalAuditStorage::new(
        directory.path().join("audits.db"),
    )));

    let summary = server
        .audit_url(Parameters(audit_input()))
        .await
        .expect("audit")
        .0;
    assert_eq!(
        summary.audit_id, AUDIT_ID,
        "the pipeline id, not a second one"
    );
    assert!(summary.stored, "{:?}", summary.storage_error);
    assert_eq!(summary.storage_error, None);

    let stored = server
        .get_audit_result(Parameters(GetAuditInput {
            audit_id: summary.audit_id.clone(),
        }))
        .await
        .expect("read back")
        .0
        .expect("the stored audit, not null");
    let stored = serde_json::to_value(stored).expect("serialize");
    assert_eq!(stored["audit_id"], AUDIT_ID);
    assert_eq!(stored["taux_global"], 62.5);
}

#[tokio::test]
async fn an_audit_that_cannot_be_stored_says_why_and_keeps_its_result() {
    let directory = tempfile::tempdir().expect("temporary directory");
    // A directory where the database file should be: SQLite cannot open it.
    let not_a_file = directory.path().join("audits.db");
    std::fs::create_dir(&not_a_file).expect("directory in the way");
    for storage in [
        Arc::new(NoOpStorageService) as Arc<dyn AuditStorageService>,
        Arc::new(LocalAuditStorage::new(not_a_file.clone())),
    ] {
        let summary = server(storage)
            .audit_url(Parameters(audit_input()))
            .await
            .expect("the audit itself still succeeds")
            .0;
        assert!(!summary.stored);
        assert!(
            summary
                .storage_error
                .as_deref()
                .is_some_and(|e| !e.is_empty()),
            "a reason is given"
        );
        assert_eq!(summary.taux_global, 62.5, "the result is not lost");
    }
}
