use rgaa_mcp::{
    LazyObscuraBridge, LocalAuditStorage, ObscuraAnalyzeService, ObscuraGuidedService,
    OrchestrationService, RegistryAnalysisService, RemediationServiceImpl, ToolServer,
};
use rmcp::{transport::io::stdio, ServiceExt};
use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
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
    rgaa_mcp::secrets::load_mcp_secrets(false)?;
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
        Arc::new(LocalAuditStorage::from_home()),
        Arc::new(RegistryAnalysisService::with_bridge(bridge)),
    );
    service.serve(stdio()).await?.waiting().await?;
    Ok(())
}
