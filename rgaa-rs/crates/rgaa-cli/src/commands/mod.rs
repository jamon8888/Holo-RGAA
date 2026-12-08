pub mod analyze;
pub mod approve;
pub mod deliver;
#[cfg(feature = "dev-explore")]
pub mod explore;
pub mod export;
pub mod igt;
pub mod leviers;
pub mod metrics;
pub mod models;
pub mod plugins;
pub mod policy;
pub mod report;
pub mod review;
pub mod status;
pub mod verify;

use clap::Subcommand;

pub use export::ExportCommand;

/// Common CLI arguments shared across all audit commands.
#[derive(Debug, Clone, clap::Args)]
pub struct CommonArgs {
    /// Path to the configuration file.
    #[clap(long)]
    pub config: Option<std::path::PathBuf>,
    /// Path to write output to (defaults to stdout).
    #[clap(long)]
    pub output: Option<std::path::PathBuf>,
    /// Output format (json, markdown, sarif, junit).
    #[clap(long)]
    pub format: Option<String>,
    /// Path to a JSON-lines file for verbose, queryable audit-progress logs
    /// (phase transitions, per-page pass/fail/NA counts, errors). Defaults to
    /// `logs/rgaa-audit-<unix-timestamp>.jsonl` when unset. Tail it live with
    /// `tail -f <path> | jq` while the audit runs.
    #[clap(long)]
    pub log_file: Option<std::path::PathBuf>,
}

/// Available audit commands.
#[derive(Debug, Subcommand)]
pub enum AuditCommand {
    /// Run an RGAA audit against a URL.
    Analyze(analyze::AnalyzeArgs),
    /// Run a guided accessibility test.
    Igt(igt::IgtArgs),
    /// Turn a proposal id and hash into an approval token (the human reviewer's step).
    Approve(approve::ApproveArgs),
    /// Verify remediation proposals.
    Verify(verify::VerifyArgs),
    /// Render an audit bundle as a report.
    Report(report::ReportArgs),
    /// Record a human review in a saved audit JSON.
    Review(review::ReviewArgs),
    /// Check compliance against the configured policy.
    Policy(policy::PolicyArgs),
}

impl AuditCommand {
    /// Returns the [`CommonArgs`] flattened into whichever variant this is,
    /// so `main` can read `--log-file` before dispatching to the handler.
    pub fn common(&self) -> &CommonArgs {
        match self {
            AuditCommand::Analyze(args) => &args.common,
            AuditCommand::Igt(args) => &args.common,
            AuditCommand::Approve(args) => &args.common,
            AuditCommand::Verify(args) => &args.common,
            AuditCommand::Report(args) => &args.common,
            AuditCommand::Review(args) => &args.common,
            AuditCommand::Policy(args) => &args.common,
        }
    }
}

/// Dispatches an export command to the appropriate handler.
pub async fn dispatch_export(command: export::ExportCommand) -> Result<i32, crate::CliError> {
    export::dispatch(command).await
}

/// Dispatches a command to the appropriate handler.
///
/// # Arguments
///
/// * `command` - The audit command to execute.
///
/// # Returns
///
/// Exit code (0 for success, non-zero for failure).
///
/// # Errors
///
/// Returns `CliError` if the command fails.
pub async fn dispatch(command: AuditCommand) -> Result<i32, crate::CliError> {
    match command {
        AuditCommand::Analyze(args) => analyze::run(args).await,
        AuditCommand::Igt(args) => igt::run(args).await,
        AuditCommand::Approve(args) => approve::run(args),
        AuditCommand::Verify(args) => verify::run(args),
        AuditCommand::Report(args) => report::run(args),
        AuditCommand::Review(args) => review::run(args),
        AuditCommand::Policy(args) => policy::run(args),
    }
}

/// [`dispatch`] behind the licence gate: refuses with
/// [`crate::CliError::License`] (exit code 4) before any work starts, and
/// prints the offline-grace warning to stderr when there is one.
pub async fn dispatch_licensed(
    command: AuditCommand,
    gate: &rgaa_license::LicenseGate,
) -> Result<i32, crate::CliError> {
    let feature = crate::license::feature_for(&command);
    if let Some(warning) = crate::license::admit(gate, feature, chrono::Utc::now())? {
        eprintln!("{warning}");
    }
    dispatch(command).await
}

pub(crate) fn parse_format(value: Option<String>) -> Result<crate::ReportFormat, crate::CliError> {
    match value {
        Some(format) => format
            .parse()
            .map_err(|error: String| crate::CliError::invalid_input(error)),
        None => Ok(crate::ReportFormat::default()),
    }
}

pub(crate) fn write_output(
    output: &Option<std::path::PathBuf>,
    content: &str,
) -> Result<(), crate::CliError> {
    match output {
        Some(path) => std::fs::write(path, content).map_err(|error| {
            crate::CliError::execution(format!("failed to write output: {error}"))
        }),
        None => {
            println!("{content}");
            Ok(())
        }
    }
}
