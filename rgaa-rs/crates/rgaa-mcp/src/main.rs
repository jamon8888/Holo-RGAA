use rgaa_mcp::{
    LazyObscuraBridge, NoOpStorageService, ObscuraAnalyzeService, ObscuraGuidedService,
    OrchestrationService, RegistryAnalysisService, RemediationServiceImpl, ToolServer,
};
use rmcp::{transport::io::stdio, ServiceExt};
use std::sync::Arc;

mod secrets;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Project settings first; then split user files, with the legacy `.env`
    // last. Existing process environment variables keep priority throughout.
    // Deliberately in the binary only: a library must never read caller files.
    secrets::load_project_env()?;
    if let Some(dir) = rgaa_license::LicenseCache::default_dir() {
        secrets::load_secret_files([
            dir.join("llm.env"),
            dir.join("compte.env"),
            dir.join(".env"),
        ])?;
    }

    // Help and version must not start the stdio server.
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("rgaa-mcp: RGAA MCP server over stdio");
        println!("Usage: rgaa-mcp [--help] [--version]");
        return Ok(());
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("rgaa-mcp {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    // Own CDP port, allocated on the first browser tool call: a failed
    // allocation must not stop browser-free tools from being served.
    let bridge = Arc::new(LazyObscuraBridge::new(
        rgaa_obscura::ObscuraBridge::from_env().with_deferred_ephemeral_port(),
    ));
    let service = ToolServer::new_with_analysis(
        Arc::new(ObscuraAnalyzeService::new(Arc::clone(&bridge))),
        Arc::new(RemediationServiceImpl::default()),
        Arc::new(ObscuraGuidedService::new(Arc::clone(&bridge))),
        Arc::new(OrchestrationService::new()),
        Arc::new(NoOpStorageService),
        Arc::new(RegistryAnalysisService::with_bridge(bridge)),
    );
    service.serve(stdio()).await?.waiting().await?;
    Ok(())
}
