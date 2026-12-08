use clap::Parser;
use rgaa_mcp_http::McpServerArgs;

/// Standalone entry point for the same server `rgaa mcp-server` starts.
#[derive(Debug, Parser)]
#[command(name = "rgaa-mcp-http", version, about = "MCP HTTP/SSE transport")]
struct Cli {
    #[command(flatten)]
    args: McpServerArgs,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if !std::env::args_os().any(|argument| {
        matches!(
            argument.to_str(),
            Some("--help" | "-h" | "--version" | "-V")
        )
    }) {
        // SAFETY: this runs synchronously before the Tokio runtime is built, so no worker thread exists yet.
        unsafe { rgaa_mcp_http::load_mcp_secrets()? };
    }
    let cli = Cli::parse();
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run(cli.args))?;
    Ok(())
}

async fn run(args: McpServerArgs) -> Result<(), rgaa_mcp_http::ServeError> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();

    rgaa_mcp_http::run(args).await
}
