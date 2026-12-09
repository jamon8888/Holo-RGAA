use std::io::Write as _;
use std::path::Path;

use rgaa_core::AuditBundle;
use rgaa_report::{CabinetBrand, ReportFormat};

use crate::commands::{parse_format, write_output, CommonArgs};
use crate::CliError;

/// CLI arguments for the report command.
///
/// Renders an audit bundle as a formatted report (JSON, Markdown, SARIF, JUnit, or HTML).
///
/// # Examples
///
/// ```bash
/// # Generate HTML report from a bundle file
/// rgaa audit report --input bundle.json --format html --output report.html
///
/// # Generate JSON report
/// rgaa audit report --input bundle.json --format json
///
/// # White-label PDF with the agency identity (or set RGAA_COMPTE_MARQUE)
/// rgaa audit report --input bundle.json --marque marque.toml --pdf report.pdf
/// ```
#[derive(Debug, clap::Args)]
pub struct ReportArgs {
    /// Common CLI arguments shared across all commands.
    #[clap(flatten)]
    pub common: CommonArgs,
    /// Path to the audit bundle JSON file.
    #[clap(long, value_name = "BUNDLE", help = "Path to audit bundle JSON file")]
    pub input: std::path::PathBuf,
    /// Agency identity applied to HTML and PDF (default: `RGAA_COMPTE_MARQUE`).
    #[clap(long, value_name = "MARQUE_TOML")]
    pub marque: Option<std::path::PathBuf>,
    /// Print the report to this PDF with Chromium (`RGAA_CHROMIUM`, default `chromium`).
    #[clap(long, value_name = "PDF", conflicts_with_all = ["format", "output"])]
    pub pdf: Option<std::path::PathBuf>,
}

/// Executes the report command.
///
/// Loads an audit bundle, validates it, and renders it in the specified format.
///
/// # Errors
///
/// Returns `CliError` if the bundle is invalid or rendering fails.
pub fn run(args: ReportArgs) -> Result<i32, CliError> {
    let bundle = load_bundle(&args)?;
    let format = match args.pdf {
        Some(_) => ReportFormat::Html,
        None => parse_format(args.common.format)?,
    };
    let branded = matches!(format, ReportFormat::Html);
    if args.marque.is_some() && !branded {
        return Err(CliError::invalid_input(
            "--marque s'applique au HTML (--format html) et au PDF (--pdf)",
        ));
    }
    let brand = args
        .marque
        .or_else(|| {
            std::env::var_os("RGAA_COMPTE_MARQUE")
                .filter(|path| !path.is_empty())
                .map(Into::into)
        })
        .filter(|_| branded)
        .map(|path| CabinetBrand::charger(&path))
        .transpose()
        .map_err(|error| CliError::invalid_input(error.to_string()))?;
    let rendered = rgaa_report::render_with_brand(&bundle, format, brand.as_ref())
        .map_err(|error| CliError::execution(error.to_string()))?;
    match args.pdf {
        Some(pdf) => print_pdf(&rendered, &pdf)?,
        None => write_output(&args.common.output, &rendered)?,
    }
    Ok(0)
}

fn print_pdf(html: &str, pdf: &Path) -> Result<(), CliError> {
    let io = |error: std::io::Error| CliError::execution(format!("failed to write HTML: {error}"));
    let mut source = tempfile::Builder::new()
        .suffix(".html")
        .tempfile()
        .map_err(io)?;
    source.write_all(html.as_bytes()).map_err(io)?;
    let chromium = std::env::var("RGAA_CHROMIUM").unwrap_or_else(|_| "chromium".into());
    rgaa_report::pdf::print_to_pdf_chromium(&chromium, source.path(), pdf)
        .map_err(|error| CliError::execution(error.to_string()))
}

fn load_bundle(args: &ReportArgs) -> Result<AuditBundle, CliError> {
    // There is no storage-backed loader: `--audit-id` used to advertise one
    // that only ever returned "not yet implemented". `--input` is now a
    // required clap argument, so this seam only exists for the library API.
    load_from_file(&args.input)
}

fn load_from_file(path: &Path) -> Result<AuditBundle, CliError> {
    let raw = std::fs::read_to_string(path)
        .map_err(|error| CliError::execution(format!("failed to read bundle: {error}")))?;
    // `audit analyze --format json` writes an `AuditResult`, not a bundle;
    // accept it too so its output can be rendered without another audit.
    let bundle: AuditBundle = match serde_json::from_str(&raw) {
        Ok(bundle) => bundle,
        Err(bundle_error) => match serde_json::from_str::<rgaa_core::AuditResult>(&raw) {
            Ok(result) => AuditBundle::try_from(result)
                .map_err(|error| CliError::invalid_input(error.to_string()))?,
            Err(_) => {
                return Err(CliError::invalid_input(format!(
                    "invalid audit bundle: {bundle_error}"
                )))
            }
        },
    };
    bundle
        .validate()
        .map_err(|error| CliError::invalid_input(error.to_string()))?;
    Ok(bundle)
}

/// Loads an audit bundle from a JSON file.
///
/// # Arguments
///
/// * `path` - Path to the JSON file.
///
/// # Returns
///
/// The parsed `AuditBundle`.
///
/// # Errors
///
/// Returns `CliError` if the file cannot be read or parsed.
pub fn load_bundle_from_path(path: &Path) -> Result<AuditBundle, CliError> {
    load_from_file(path)
}
