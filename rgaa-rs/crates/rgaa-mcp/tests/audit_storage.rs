//! ADR 0009, tranche 1 (#622): an audit run through `audit_url` is stored
//! under its own id and `get_audit_result` reads it back; when it cannot be
//! stored, the response says so instead of handing out a dead id.

use rgaa_core::{AuditType, CrawlConfig};
use rgaa_mcp::server::{
    AuditOrchestrationService, AuditStorageService, LocalAuditStorage, NoOpStorageService,
    RemediationServiceImpl,
};
use rgaa_mcp::{
    AuditUrlInput, GetAuditInput, LazyObscuraBridge, ListAuditsInput, ObscuraAnalyzeService,
    ObscuraGuidedService, ToolServer,
};
use rmcp::handler::server::wrapper::Parameters;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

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
                domain_observations: Vec::new(),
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
    let storage = Arc::new(LocalAuditStorage::new(directory.path().join("audits.db")));
    let server = server(storage.clone());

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
    let listed = storage
        .list_audits(50, 0)
        .await
        .expect("list stored audits");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, AUDIT_ID);
    let listed = server
        .list_audits(Parameters(ListAuditsInput {
            limit: 1,
            offset: 0,
        }))
        .await
        .expect("MCP list tool")
        .0;
    assert_eq!(listed.len(), 1);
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

#[tokio::test]
async fn instance_backend_uses_the_same_save_get_and_paginated_list_contract() {
    let audit = FixedAudit
        .run_audit(
            "https://example.test/",
            &CrawlConfig::default(),
            AuditType::Complet,
        )
        .await
        .expect("fixture audit");
    let summary = serde_json::json!([{
        "id": AUDIT_ID,
        "url": audit.url,
        "taux_global": audit.taux_global,
        "etat_conformite": audit.etat_conformite,
        "created_at": "2026-12-06T00:00:00Z"
    }]);
    let get_body = serde_json::to_string(&audit).expect("audit JSON");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind fake API");
    let address = listener.local_addr().expect("listener address");
    let server = tokio::spawn(async move {
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut request = Vec::new();
            let mut chunk = [0_u8; 4096];
            let (header_end, content_length) = loop {
                let read = stream.read(&mut chunk).await.expect("read request");
                assert_ne!(read, 0, "client closed before sending headers");
                request.extend_from_slice(&chunk[..read]);
                if let Some(end) = request.windows(4).position(|window| window == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&request[..end]);
                    let length = headers
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().expect("content length"))
                        })
                        .unwrap_or(0);
                    break (end + 4, length);
                }
            };
            while request.len() < header_end + content_length {
                let read = stream.read(&mut chunk).await.expect("read request body");
                assert_ne!(read, 0, "client closed before sending body");
                request.extend_from_slice(&chunk[..read]);
            }
            let headers = String::from_utf8_lossy(&request[..header_end]);
            assert!(headers
                .to_ascii_lowercase()
                .contains("authorization: bearer fake-instance-secret"));
            let first_line = headers.lines().next().expect("request line");
            let body = if first_line.starts_with("GET /v1/audits?") {
                summary.to_string()
            } else if first_line.starts_with("GET /v1/audits/") {
                get_body.clone()
            } else {
                "{}".to_owned()
            };
            let status = if first_line.starts_with("POST ") {
                "201 Created"
            } else {
                "200 OK"
            };
            let response = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            stream
                .write_all(response.as_bytes())
                .await
                .expect("write response");
        }
    });

    let storage = rgaa_mcp::server::InstanceAuditStorage::new(
        &format!("http://{address}"),
        "fake-instance-secret".to_owned(),
    )
    .expect("configure instance storage");
    storage.save_audit(&audit).await.expect("save");
    let fetched = storage
        .get_audit(AUDIT_ID)
        .await
        .expect("get")
        .expect("present");
    assert_eq!(fetched, audit);
    let listed = storage.list_audits(50, 7).await.expect("paginated list");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, AUDIT_ID);
    server.await.expect("fake API task");

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind refusing API");
    let address = listener.local_addr().expect("listener address");
    let refusing_server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        let mut request = [0_u8; 4096];
        let _ = stream.read(&mut request).await.expect("read");
        stream
            .write_all(
                b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await
            .expect("write refusal");
    });
    let storage = rgaa_mcp::server::InstanceAuditStorage::new(
        &format!("http://{address}"),
        "another-fake-secret".to_owned(),
    )
    .expect("configure refusing API");
    let error = storage
        .save_audit(&audit)
        .await
        .expect_err("unauthorized write");
    assert_eq!(error, "authentication_or_license_refused");
    assert!(!error.contains("another-fake-secret"));
    refusing_server.await.expect("refusing API task");
}
