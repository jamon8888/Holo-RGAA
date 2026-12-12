use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "rgaa", version, about = "RGAA accessibility audit CLI + TUI")]
struct Cli {
    #[command(subcommand)]
    command: Option<TopCommand>,
    #[arg(long, global = true)]
    pub debug: bool,
}

#[derive(Debug, Subcommand)]
enum TopCommand {
    /// Launch the interactive TUI
    Tui,
    /// Audit a URL (headless + agentic evaluation)
    Audit {
        /// Target URL to audit
        url: Option<String>,
        /// Export results to file (format detected from extension: .json, .html, .pdf)
        #[arg(short, long)]
        export: Option<PathBuf>,
        /// Domains to audit (repeat or pass comma-separated values)
        #[arg(long, value_enum, value_delimiter = ',', default_value = "a11y")]
        domains: Vec<AuditDomainArg>,
    },
    /// View audit history
    History {
        /// Number of results to show (default: 20)
        #[arg(default_value = "20")]
        limit: usize,
    },
    /// Manage configuration
    Config {
        #[command(subcommand)]
        sub: Option<ConfigCommand>,
    },
    /// Manage the RGAA licence (activate, status, deactivate)
    #[command(alias = "license")]
    Licence {
        #[command(subcommand)]
        sub: LicenceCommand,
    },
    /// Show how to install rgaa (delegates to install.sh)
    Install,
    /// Serve the MCP tool server (HTTP + SSE, or `--stdio`)
    McpServer(rgaa_mcp_http::McpServerArgs),
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum AuditDomainArg {
    A11y,
    Seo,
}

impl From<AuditDomainArg> for rgaa_core::AuditDomain {
    fn from(domain: AuditDomainArg) -> Self {
        match domain {
            AuditDomainArg::A11y => Self::A11y,
            AuditDomainArg::Seo => Self::Seo,
        }
    }
}

#[derive(Debug, Subcommand)]
enum ConfigCommand {
    Show,
    Set {
        #[command(subcommand)]
        what: ConfigSetTarget,
    },
}

#[derive(Debug, Subcommand)]
enum LicenceCommand {
    /// Verify a licence key and store it in ~/.config/rgaa/license.toml
    Activate {
        /// The licence key (v4.public.…)
        #[arg(conflicts_with = "file", required_unless_present = "file")]
        token: Option<String>,
        /// Read the key from a file instead of the command line
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Show tier, status, expiry, grace baseline and quota
    Status,
    /// Remove the stored licence (back to the Free tier)
    Deactivate,
}

#[derive(Debug, Subcommand)]
enum ConfigSetTarget {
    ApiKey { key: String },
    BaseUrl { url: String },
}

fn main() {
    // Loads `.env` from the working directory (or any parent) so a local
    // checkout is configured by that one file. Variables already present in
    // the real environment always win, so a container or systemd unit keeps
    // precedence over a stray `.env`. Deliberately in the binary only: a
    // library must never reach for the filesystem behind its caller.
    // MCP loads its permission-checked configuration before Clap reads env-backed flags.
    let is_mcp_server = std::env::args_os().any(|argument| argument == "mcp-server");
    let is_help = std::env::args_os().any(|argument| {
        matches!(
            argument.to_str(),
            Some("--help" | "-h" | "--version" | "-V")
        )
    });
    if is_mcp_server && !is_help {
        // SAFETY: this runs synchronously before Tokio creates worker threads.
        if let Err(error) = unsafe { rgaa_mcp_http::load_mcp_secrets() } {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
    if !is_mcp_server {
        let _ = dotenvy::dotenv();
    }
    // Then the user-wide file `install.sh` creates, for runs started outside a
    // project (Claude Desktop spawns rgaa-mcp with no useful cwd). Never
    // overrides a variable already set.
    if !is_mcp_server {
        if let Some(dir) = rgaa_license::LicenseCache::default_dir() {
            let _ = dotenvy::from_path(dir.join(".env"));
        }
    }
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap_or_else(|error| {
            eprintln!("could not start Tokio runtime: {error}");
            std::process::exit(1);
        })
        .block_on(run());
}

async fn run() {
    let cli = Cli::parse();

    if cli.debug {
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .init();
    }

    match cli.command {
        None | Some(TopCommand::Tui) => {
            if let Err(e) = rgaa_tui::tui::run().await {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
        }
        Some(TopCommand::Audit {
            url,
            export,
            domains,
        }) => {
            if let Err(e) = rgaa_tui::commands::audit(
                url,
                export,
                domains.into_iter().map(Into::into).collect(),
            )
            .await
            {
                let code = e
                    .downcast_ref::<rgaa_cli::CliError>()
                    .map_or(1, rgaa_cli::CliError::exit_code);
                eprintln!("Error: {e}");
                std::process::exit(code);
            }
        }
        Some(TopCommand::History { limit }) => {
            if let Err(e) = rgaa_tui::commands::history(limit).await {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
        }
        Some(TopCommand::Config { sub }) => {
            let result = match sub {
                None | Some(ConfigCommand::Show) => rgaa_tui::commands::config_show().await,
                Some(ConfigCommand::Set { what }) => match what {
                    ConfigSetTarget::ApiKey { key } => {
                        rgaa_tui::commands::config_set_api_key(key).await
                    }
                    ConfigSetTarget::BaseUrl { url } => {
                        rgaa_tui::commands::config_set_base_url(url).await
                    }
                },
            };
            if let Err(e) = result {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
        }
        Some(TopCommand::Licence { sub }) => {
            let result = match sub {
                LicenceCommand::Activate { token, file } => {
                    rgaa_tui::licence::cmd_activate(token, file)
                }
                LicenceCommand::Status => rgaa_tui::licence::cmd_status(),
                LicenceCommand::Deactivate => rgaa_tui::licence::cmd_deactivate(),
            };
            if let Err(e) = result {
                // Already French, user-facing copy: no "Error:" prefix.
                eprintln!("{e:#}");
                std::process::exit(1);
            }
        }
        Some(TopCommand::Install) => {
            if let Err(e) = rgaa_tui::commands::install().await {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
        }
        Some(TopCommand::McpServer(args)) => {
            // No `std::process::exit` on the success path: the server only
            // returns here once its graceful shutdown has drained, and
            // falling off the end of `main` is what makes SIGTERM exit 0.
            if let Err(e) = rgaa_mcp_http::run(args).await {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
        }
    }
}
