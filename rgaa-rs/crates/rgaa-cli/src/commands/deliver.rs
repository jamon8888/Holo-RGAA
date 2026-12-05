//! Local handoff of deliverables after signed reviewer approval.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use lettre::message::{header::ContentType, Attachment, Mailbox, Message, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{SmtpTransport, Transport};
use rgaa_remediation::{deliverable_hash, ApprovalKey, DeliverableApproval};
use serde::Deserialize;

use crate::CliError;

/// Arguments for the local, approval-gated deliverable handoff.
#[derive(Debug, clap::Args)]
pub struct DeliverArgs {
    /// File to hand off after approval.
    #[clap(long)]
    pub file: PathBuf,
    /// JSON file containing the reviewer's signed approval.
    #[clap(long)]
    pub approval: PathBuf,
    /// Prepare an e-mail delivery (simulation unless --confirm is also given).
    #[clap(long, requires = "to")]
    pub send: bool,
    /// The single recipient of the e-mail.
    #[clap(long, requires = "send")]
    pub to: Option<String>,
    /// Actually send the e-mail. Requires --send.
    #[clap(long, requires = "send")]
    pub confirm: bool,
}

/// Verifies a one-send approval, records it privately, and writes the exact bytes to stdout.
///
/// # Errors
///
/// Returns an error when approval validation, trace creation, or stdout handoff fails.
pub fn run(args: DeliverArgs, trusted_key_file: Option<PathBuf>) -> Result<i32, CliError> {
    if !args.approval.is_file() {
        return Err(CliError::execution(format!(
            "approval file missing or unreadable {}: no delivery performed",
            args.approval.display()
        )));
    }
    let key_path = trusted_key_file.ok_or_else(|| {
        CliError::execution(
            "no trusted approval key path: set RGAA_APPROVAL_KEY_FILE in the process environment",
        )
    })?;
    let key = super::approve::load_key(&key_path)?;
    let state_dir = approval_registry_state_dir()?;
    let registry = approval_registry_path(&key_path, &state_dir)?;
    let trace_dir = Path::new("logs/deliveries");
    let legacy_registry_dir = trace_dir.join(".used-approvals");
    let paths = DeliveryPaths {
        trace_dir,
        registry_dir: &registry,
        legacy_registry_dir: &legacy_registry_dir,
    };
    if args.send {
        let to = validate_recipient(args.to.as_deref().unwrap_or_default())?;
        let config = SmtpConfig::from_process()?;
        return send_email_with_registry(&args, &key, paths, &config, &SmtpMailer, &to);
    }
    let (spool, reservation, _) =
        validate_and_record_with_registry(&args.file, &args.approval, &key, paths)?;
    let mut content = spool
        .reopen()
        .map_err(|e| CliError::execution(format!("failed to read approved spool: {e}")))?;
    let mut stdout = std::io::stdout().lock();
    write_handoff(&mut stdout, &mut content)
        .map_err(|e| CliError::execution(format!("failed to write delivery to stdout: {e}")))?;
    reservation.commit();
    Ok(0)
}

/// Injectable mail transport; implementations must not include credentials in errors.
pub trait Mailer {
    fn send(
        &self,
        config: &SmtpConfig,
        to: &str,
        filename: &str,
        content: &[u8],
    ) -> Result<(), MailerError>;
}

/// Redacted transport failure, so SMTP diagnostics cannot expose credentials.
#[derive(Debug, Clone, Copy)]
pub struct MailerError;

#[derive(Deserialize)]
pub struct SmtpConfig {
    host: String,
    port: u16,
    username: String,
    password: String,
    from: String,
}

impl SmtpConfig {
    fn from_process() -> Result<Self, CliError> {
        if let Some(path) = std::env::var_os("RGAA_SMTP_CONFIG") {
            return Self::from_file(&PathBuf::from(path));
        }

        Self::from_values(
            std::env::var("RGAA_SMTP_HOST").ok(),
            std::env::var("RGAA_SMTP_PORT").ok(),
            std::env::var("RGAA_SMTP_USER").ok(),
            std::env::var("RGAA_SMTP_PASSWORD").ok(),
            std::env::var("RGAA_SMTP_FROM").ok(),
        )
    }

    fn from_values(
        host: Option<String>,
        port: Option<String>,
        username: Option<String>,
        password: Option<String>,
        from: Option<String>,
    ) -> Result<Self, CliError> {
        let (Some(host), Some(port), Some(username), Some(password), Some(from)) =
            (host, port, username, password, from)
        else {
            return Err(CliError::execution(
                "SMTP is not configured: set RGAA_SMTP_HOST, RGAA_SMTP_PORT, RGAA_SMTP_USER, RGAA_SMTP_PASSWORD, and RGAA_SMTP_FROM or RGAA_SMTP_CONFIG",
            ));
        };
        let config = Self {
            host,
            port: port
                .parse()
                .map_err(|_| CliError::invalid_input("invalid SMTP port"))?,
            username,
            password,
            from,
        };
        config.validate()?;
        Ok(config)
    }

    fn from_file(path: &Path) -> Result<Self, CliError> {
        #[cfg(unix)]
        {
            let mut file = std::fs::File::open(path).map_err(|_| {
                CliError::execution("SMTP configuration file is missing or unreadable")
            })?;
            let metadata = file.metadata().map_err(|_| {
                CliError::execution("SMTP configuration file is missing or unreadable")
            })?;
            if !metadata.is_file() {
                return Err(CliError::execution(
                    "SMTP configuration file is missing or unreadable",
                ));
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if metadata.permissions().mode() & 0o777 != 0o600 {
                    return Err(CliError::execution(
                        "SMTP configuration file must be private (mode 0600)",
                    ));
                }
            }
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).map_err(|_| {
                CliError::execution("SMTP configuration file is missing or unreadable")
            })?;
            let config: Self = serde_json::from_slice(&bytes)
                .map_err(|_| CliError::invalid_input("invalid SMTP configuration"))?;
            config.validate()?;
            Ok(config)
        }
        #[cfg(not(unix))]
        {
            let _ = path;
            Err(CliError::execution(
                "SMTP config files require verifiable Unix permissions; use process environment variables",
            ))
        }
    }

    fn validate(&self) -> Result<(), CliError> {
        if self.host.is_empty()
            || self.port == 0
            || self.username.is_empty()
            || self.password.is_empty()
        {
            return Err(CliError::invalid_input("incomplete SMTP configuration"));
        }
        parse_mailbox(&self.from)
            .map(|_| ())
            .map_err(|_| CliError::invalid_input("invalid SMTP sender address"))
    }
}

struct SmtpMailer;

impl Mailer for SmtpMailer {
    fn send(
        &self,
        config: &SmtpConfig,
        to: &str,
        filename: &str,
        content: &[u8],
    ) -> Result<(), MailerError> {
        if filename.is_empty() || filename.bytes().any(|byte| byte.is_ascii_control()) {
            return Err(MailerError);
        }
        let from = parse_mailbox(&config.from).map_err(|_| MailerError)?;
        let to = parse_mailbox(to).map_err(|_| MailerError)?;
        let attachment = Attachment::new(filename.to_owned()).body(
            content.to_vec(),
            ContentType::parse("application/octet-stream").map_err(|_| MailerError)?,
        );
        let message = Message::builder()
            .from(from)
            .to(to)
            .subject("Livrable approuvé")
            .multipart(
                MultiPart::mixed()
                    .singlepart(SinglePart::plain(
                        "Veuillez trouver le livrable approuvé en pièce jointe.".to_owned(),
                    ))
                    .singlepart(attachment),
            )
            .map_err(|_| MailerError)?;
        let transport = SmtpTransport::starttls_relay(&config.host)
            .map_err(|_| MailerError)?
            .port(config.port)
            .credentials(Credentials::new(
                config.username.clone(),
                config.password.clone(),
            ))
            .build();
        transport.send(&message).map_err(|_| MailerError)?;
        Ok(())
    }
}

fn parse_mailbox(value: &str) -> Result<Mailbox, lettre::address::AddressError> {
    value.parse::<Mailbox>()
}

fn validate_recipient(value: &str) -> Result<String, CliError> {
    if value.len() > 254
        || value.is_empty()
        || value.bytes().any(|byte| byte.is_ascii_control())
        || value.bytes().any(|byte| byte.is_ascii_whitespace())
        || value.contains(',')
        || value.contains(';')
    {
        return Err(CliError::invalid_input(
            "recipient must be one valid e-mail address",
        ));
    }
    let mailbox = parse_mailbox(value)
        .map_err(|_| CliError::invalid_input("recipient must be one valid e-mail address"))?;
    if mailbox.name.is_some() {
        return Err(CliError::invalid_input(
            "recipient must be one valid e-mail address",
        ));
    }
    Ok(mailbox.email.to_string())
}

#[cfg(test)]
fn send_email(
    args: &DeliverArgs,
    key: &ApprovalKey,
    trace_dir: &Path,
    config: &SmtpConfig,
    mailer: &impl Mailer,
    to: &str,
) -> Result<i32, CliError> {
    let registry = trace_dir.join(".used-approvals");
    send_email_with_registry(
        args,
        key,
        DeliveryPaths {
            trace_dir,
            registry_dir: &registry,
            legacy_registry_dir: &registry,
        },
        config,
        mailer,
        to,
    )
}

fn send_email_with_registry(
    args: &DeliverArgs,
    key: &ApprovalKey,
    paths: DeliveryPaths<'_>,
    config: &SmtpConfig,
    mailer: &impl Mailer,
    to: &str,
) -> Result<i32, CliError> {
    let (spool, reservation, approval) =
        validate_and_record_with_registry(&args.file, &args.approval, key, paths)?;
    if !args.confirm {
        println!(
            "Simulation : envoi de {} à {} via {}:{}",
            args.file.display(),
            to,
            config.host,
            config.port
        );
        record_send_status(paths.trace_dir, "simulation", to, &args.file)?;
        return Ok(0);
    }

    let id = args
        .file
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| CliError::invalid_input("deliverable name must be valid UTF-8"))?;
    let mut bytes = Vec::new();
    spool
        .reopen()
        .and_then(|mut file| file.read_to_end(&mut bytes))
        .map_err(|_| {
            CliError::execution("approved spool could not be read; no delivery performed")
        })?;
    approval.ensure_sendable(id, &bytes, key).map_err(|_| {
        CliError::execution("deliverable approval is no longer valid; no delivery performed")
    })?;

    if mailer.send(config, to, id, &bytes).is_err() {
        record_send_status(paths.trace_dir, "échec", to, &args.file)?;
        return Err(CliError::execution(
            "SMTP delivery failed; approval was not consumed",
        ));
    }
    reservation.commit();
    record_send_status(paths.trace_dir, "envoyé", to, &args.file)?;
    Ok(0)
}

fn approval_registry_state_dir() -> Result<PathBuf, CliError> {
    let state_dir = std::env::var_os("XDG_STATE_HOME")
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|home| PathBuf::from(home).join(".local/state").into_os_string())
        })
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .ok_or_else(|| CliError::execution("no writable approval registry location configured"))?;
    Ok(PathBuf::from(state_dir))
}

fn approval_registry_path(key_path: &Path, state_dir: &Path) -> Result<PathBuf, CliError> {
    let key_bytes = std::fs::read(key_path)
        .map_err(|_| CliError::execution("failed to read approval key for registry identity"))?;
    approval_registry_path_for_key(&key_bytes, state_dir)
}

fn approval_registry_path_for_key(key: &[u8], state_dir: &Path) -> Result<PathBuf, CliError> {
    if !state_dir.is_absolute() {
        return Err(CliError::execution(
            "approval registry location must be an absolute path",
        ));
    }
    let app_dir = state_dir.join("rgaa-cli");
    ensure_private_directory(&app_dir).map_err(|e| {
        CliError::execution(format!("failed to create private approval registry: {e}"))
    })?;
    let registry_dir = app_dir.join(".used-approvals");
    ensure_private_directory(&registry_dir).map_err(|e| {
        CliError::execution(format!("failed to create private approval registry: {e}"))
    })?;
    Ok(registry_dir.join(deliverable_hash(key)))
}

#[derive(Clone, Copy)]
struct DeliveryPaths<'a> {
    trace_dir: &'a Path,
    registry_dir: &'a Path,
    legacy_registry_dir: &'a Path,
}

fn reserve_approval_marker(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn record_send_status(
    trace_dir: &Path,
    status: &str,
    to: &str,
    file: &Path,
) -> Result<(), CliError> {
    let recipient_ref = deliverable_hash(to.as_bytes());
    let trace = serde_json::json!({
        "event": "email_delivery",
        "timestamp": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Nanos, true),
        "status": status,
        "recipient_ref": recipient_ref,
        "deliverable": file.file_name().and_then(|name| name.to_str()).unwrap_or("unknown"),
    });
    let line = serde_json::to_vec(&trace)
        .map_err(|_| CliError::execution("failed to serialize delivery trace"))?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let path = trace_dir.join(trace_file_name(
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default(),
        &recipient_ref,
    ));
    let mut trace_file = options
        .open(&path)
        .map_err(|_| CliError::execution("failed to create delivery status trace"))?;
    trace_file
        .write_all(&line)
        .and_then(|()| trace_file.write_all(b"\n"))
        .map_err(|_| CliError::execution("failed to write delivery status trace"))
}

fn write_handoff(output: &mut impl Write, content: &mut impl Read) -> std::io::Result<()> {
    // shortcut: stdout locks are process-local; callers must serialize deliver processes sharing a pipe.
    std::io::copy(content, output)?;
    output.flush()
}

#[cfg(test)]
fn validate_and_record(
    file: &Path,
    approval_file: &Path,
    key: &ApprovalKey,
    trace_dir: &Path,
) -> Result<
    (
        tempfile::NamedTempFile,
        ApprovalReservation,
        DeliverableApproval,
    ),
    CliError,
> {
    let registry = trace_dir.join(".used-approvals");
    validate_and_record_with_registry(
        file,
        approval_file,
        key,
        DeliveryPaths {
            trace_dir,
            registry_dir: &registry,
            legacy_registry_dir: &registry,
        },
    )
}

fn validate_and_record_with_registry(
    file: &Path,
    approval_file: &Path,
    key: &ApprovalKey,
    paths: DeliveryPaths<'_>,
) -> Result<
    (
        tempfile::NamedTempFile,
        ApprovalReservation,
        DeliverableApproval,
    ),
    CliError,
> {
    let DeliveryPaths {
        trace_dir,
        registry_dir,
        legacy_registry_dir,
    } = paths;
    let mut source = std::fs::File::open(file).map_err(|e| {
        CliError::execution(format!("deliverable unreadable {}: {e}", file.display()))
    })?;
    let approval_bytes = std::fs::read(approval_file).map_err(|e| {
        CliError::execution(format!(
            "approval file missing or unreadable {}: no delivery performed ({e})",
            approval_file.display()
        ))
    })?;
    let approval: DeliverableApproval = serde_json::from_slice(&approval_bytes).map_err(|e| {
        CliError::invalid_input(format!("invalid approval: no delivery performed ({e})"))
    })?;
    let id = file
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| CliError::invalid_input("deliverable name must be valid UTF-8"))?;
    if approval.deliverable_id != id {
        return Err(CliError::execution(format!(
            "approval for a different deliverable (expected {id:?}): no delivery performed"
        )));
    }
    let mut spool = tempfile::NamedTempFile::new().map_err(|e| {
        CliError::execution(format!("failed to create private delivery spool: {e}"))
    })?;
    std::io::copy(&mut source, spool.as_file_mut())
        .map_err(|e| CliError::execution(format!("failed to spool deliverable: {e}")))?;
    let mut spool_reader = spool
        .reopen()
        .map_err(|e| CliError::execution(format!("failed to read delivery spool: {e}")))?;
    approval
        .ensure_sendable_reader(id, &mut spool_reader, key)
        .map_err(|e| {
            CliError::execution(format!(
                "deliverable not approved: {e}; no delivery performed"
            ))
        })?;

    let approval_ref = deliverable_hash(approval.signature.as_bytes());
    ensure_private_directory(trace_dir).map_err(|e| {
        CliError::execution(format!(
            "failed to create private delivery trace directory: {e}"
        ))
    })?;
    let consumed_dir = registry_dir;
    ensure_private_directory(consumed_dir).map_err(|e| {
        CliError::execution(format!("failed to create private approval registry: {e}"))
    })?;
    if legacy_registry_dir != registry_dir {
        ensure_private_directory(legacy_registry_dir).map_err(|e| {
            CliError::execution(format!("failed to create legacy approval registry: {e}"))
        })?;
    }
    let marker_path = consumed_dir.join(&approval_ref);
    reserve_approval_marker(&marker_path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            CliError::execution("approval already used: no delivery performed")
        } else {
            CliError::execution(format!("failed to reserve one-time approval: {e}"))
        }
    })?;
    let legacy_marker_path = if legacy_registry_dir != registry_dir {
        let path = legacy_registry_dir.join(&approval_ref);
        match reserve_approval_marker(&path) {
            Ok(_) => Some(path),
            Err(error) => {
                let cleanup = std::fs::remove_file(&marker_path).err();
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    return Err(CliError::execution(format!(
                        "approval already used: no delivery performed{}",
                        cleanup.map_or_else(String::new, |e| format!(
                            "; failed to release new registry reservation: {e}"
                        ))
                    )));
                }
                return Err(CliError::execution(format!(
                    "failed to reserve legacy one-time approval: {error}{}",
                    cleanup.map_or_else(String::new, |e| format!(
                        "; failed to release new registry reservation: {e}"
                    ))
                )));
            }
        }
    } else {
        None
    };
    let reservation = ApprovalReservation {
        marker_path,
        legacy_marker_path,
        consumed: false,
    };

    let timestamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Nanos, true);
    let trace = serde_json::json!({
        "event": "handoff_authorized",
        "timestamp": timestamp,
        "deliverable_hash": approval.deliverable_hash,
        "approver_ref": approval_ref,
    });
    let trace_path = trace_dir.join(trace_file_name(
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default(),
        &approval_ref,
    ));
    let line = serde_json::to_vec(&trace)
        .map_err(|e| CliError::execution(format!("failed to serialize delivery trace: {e}")))?;
    let mut trace_options = std::fs::OpenOptions::new();
    trace_options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        trace_options.mode(0o600);
    }
    let mut trace_file = trace_options.open(&trace_path).map_err(|e| {
        CliError::execution(format!(
            "failed to create delivery trace {}: {e}",
            trace_path.display()
        ))
    })?;
    let write_result = trace_file
        .write_all(&line)
        .and_then(|()| trace_file.write_all(b"\n"));
    if let Err(error) = write_result {
        drop(trace_file);
        let cleanup = std::fs::remove_file(&trace_path).err();
        return Err(CliError::execution(format!(
            "failed to write delivery trace {}: {error}{}",
            trace_path.display(),
            cleanup.map_or_else(String::new, |e| format!(
                "; failed to remove partial trace: {e}"
            ))
        )));
    }
    Ok((spool, reservation, approval))
}

#[derive(Debug)]
struct ApprovalReservation {
    marker_path: PathBuf,
    legacy_marker_path: Option<PathBuf>,
    consumed: bool,
}

impl ApprovalReservation {
    fn commit(mut self) {
        self.consumed = true;
    }
}

impl Drop for ApprovalReservation {
    fn drop(&mut self) {
        if !self.consumed {
            let _ = std::fs::remove_file(&self.marker_path);
            if let Some(path) = &self.legacy_marker_path {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

fn ensure_private_directory(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    // shortcut: Windows inherits ACLs without verification; add ACL checks when an allowed API is available.
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let metadata = std::fs::metadata(path)?;
            if !metadata.is_dir() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotADirectory,
                    "path is not a directory",
                ));
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if metadata.permissions().mode() & 0o077 != 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "directory is accessible by other users",
                    ));
                }
            }
            Ok(())
        }
        Err(error) => Err(error),
    }
}

fn trace_file_name(timestamp_nanos: i64, approval_ref: &str) -> String {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!(
        "rgaa-delivery-{timestamp_nanos}-{}-{sequence}-{approval_ref}.jsonl",
        std::process::id()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgaa_remediation::{deliverable_hash, DeliverableDecision};

    fn signed(file_name: &str, bytes: &[u8], key: &ApprovalKey) -> Vec<u8> {
        serde_json::to_vec(
            &DeliverableApproval::sign(
                file_name,
                &deliverable_hash(bytes),
                "relectrice@example.test",
                DeliverableDecision::Approved,
                key,
            )
            .unwrap(),
        )
        .unwrap()
    }

    fn trace_count(dir: &Path) -> usize {
        std::fs::read_dir(dir).map_or(0, |entries| {
            entries
                .flatten()
                .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "jsonl"))
                .count()
        })
    }

    #[test]
    fn refuses_handoff_without_approval() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("rapport.html");
        std::fs::write(&file, b"rapport").unwrap();
        let error = validate_and_record(
            &file,
            &dir.path().join("missing.json"),
            &ApprovalKey::new(vec![7; 32]),
            &dir.path().join("traces"),
        )
        .unwrap_err();
        assert!(error.to_string().contains("no delivery performed"));
        assert_eq!(trace_count(&dir.path().join("traces")), 0);
    }

    #[test]
    fn refuses_handoff_when_the_approved_file_has_changed() {
        let dir = tempfile::tempdir().unwrap();
        let key = ApprovalKey::new(vec![7; 32]);
        let file = dir.path().join("rapport.html");
        let approval = dir.path().join("approval.json");
        std::fs::write(&file, b"version approuvee").unwrap();
        std::fs::write(
            &approval,
            signed("rapport.html", b"version approuvee", &key),
        )
        .unwrap();
        std::fs::write(&file, b"version modifiee").unwrap();

        let result = validate_and_record(&file, &approval, &key, &dir.path().join("traces"));
        assert!(result.is_err());
        assert_eq!(trace_count(&dir.path().join("traces")), 0);
    }

    #[test]
    fn approved_handoff_records_a_private_trace_and_consumes_the_approval() {
        let dir = tempfile::tempdir().unwrap();
        let key = ApprovalKey::new(vec![7; 32]);
        let file = dir.path().join("rapport.html");
        let approval = dir.path().join("approval.json");
        let traces = dir.path().join("traces");
        let bytes = b"version approuvee";
        std::fs::write(&file, bytes).unwrap();
        std::fs::write(&approval, signed("rapport.html", bytes, &key)).unwrap();

        let (spool, reservation, _) = validate_and_record(&file, &approval, &key, &traces).unwrap();
        assert_eq!(std::fs::read(spool.path()).unwrap(), bytes);
        let mut content = spool.reopen().unwrap();
        let mut output = Vec::new();
        write_handoff(&mut output, &mut content).unwrap();
        assert_eq!(output, bytes);
        reservation.commit();
        assert_eq!(trace_count(&traces), 1);
        let trace_path = std::fs::read_dir(&traces)
            .unwrap()
            .flatten()
            .find(|entry| entry.path().extension().is_some_and(|ext| ext == "jsonl"))
            .unwrap()
            .path();
        let trace: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&trace_path).unwrap()).unwrap();
        assert_eq!(trace["event"], "handoff_authorized");
        assert!(trace["approver_ref"].as_str().is_some());
        assert!(!trace.to_string().contains("relectrice@example.test"));
        assert_eq!(trace["deliverable_hash"], deliverable_hash(bytes));
        chrono::DateTime::parse_from_rfc3339(trace["timestamp"].as_str().unwrap()).unwrap();
        assert!(validate_and_record(&file, &approval, &key, &traces)
            .unwrap_err()
            .to_string()
            .contains("already used"));
        assert_eq!(trace_count(&traces), 1);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&traces).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                std::fs::metadata(traces.join(".used-approvals"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
            assert_eq!(
                std::fs::metadata(&trace_path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn stable_registry_rejects_replay_from_another_working_directory() {
        let dir = tempfile::tempdir().unwrap();
        let key_bytes = vec![7; 32];
        let key = ApprovalKey::new(key_bytes.clone());
        let file = dir.path().join("rapport.html");
        let approval = dir.path().join("approval.json");
        let bytes = b"version approuvee";
        std::fs::write(&file, bytes).unwrap();
        let signed_approval = signed("rapport.html", bytes, &key);
        std::fs::write(&approval, &signed_approval).unwrap();
        let state_dir = dir.path().join("state");
        let key_path = dir.path().join("approval.key");
        let copied_key_path = dir.path().join("copied/approval.key");
        std::fs::write(&key_path, &key_bytes).unwrap();
        std::fs::create_dir_all(copied_key_path.parent().unwrap()).unwrap();
        std::fs::write(&copied_key_path, &key_bytes).unwrap();
        let registry = approval_registry_path(&key_path, &state_dir).unwrap();
        let copied_key_registry = approval_registry_path(&copied_key_path, &state_dir).unwrap();
        assert_eq!(registry, copied_key_registry);
        let trace_a = dir.path().join("cwd-a/logs/deliveries");
        let trace_b = dir.path().join("cwd-b/logs/deliveries");

        let (_, reservation, _) = validate_and_record_with_registry(
            &file,
            &approval,
            &key,
            DeliveryPaths {
                trace_dir: &trace_a,
                registry_dir: &registry,
                legacy_registry_dir: &trace_a.join(".used-approvals"),
            },
        )
        .unwrap();
        reservation.commit();
        let old_cli_error = validate_and_record(&file, &approval, &key, &trace_a).unwrap_err();
        assert!(old_cli_error.to_string().contains("already used"));
        let error = validate_and_record_with_registry(
            &file,
            &approval,
            &key,
            DeliveryPaths {
                trace_dir: &trace_b,
                registry_dir: &registry,
                legacy_registry_dir: &trace_b.join(".used-approvals"),
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains("already used"));
    }

    #[test]
    fn registry_identity_is_stable_for_the_same_key_and_uses_a_bounded_name() {
        let dir = tempfile::tempdir().unwrap();
        let state_dir = dir.path().join("state");

        let first_key = dir.path().join("key");
        let copy_key = dir.path().join("copy/key");
        let other_key = dir.path().join("other/key");
        std::fs::write(&first_key, [7; 32]).unwrap();
        std::fs::create_dir_all(copy_key.parent().unwrap()).unwrap();
        std::fs::write(&copy_key, [7; 32]).unwrap();
        std::fs::create_dir_all(other_key.parent().unwrap()).unwrap();
        std::fs::write(&other_key, [8; 32]).unwrap();

        let first = approval_registry_path(&first_key, &state_dir).unwrap();
        let copy = approval_registry_path(&copy_key, &state_dir).unwrap();
        let other = approval_registry_path(&other_key, &state_dir).unwrap();

        assert_eq!(first, copy);
        assert_ne!(first, other);
        assert!(first.file_name().unwrap().len() <= 100);
    }

    #[cfg(unix)]
    #[test]
    fn registry_path_supports_non_utf8_key_names_and_read_only_key_directories() {
        use std::os::unix::ffi::OsStringExt;
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let key_dir = dir.path().join("read-only");
        std::fs::create_dir(&key_dir).unwrap();
        let key_path = key_dir.join(std::ffi::OsString::from_vec(b"key-\xff".to_vec()));
        std::fs::write(&key_path, [7; 32]).unwrap();
        std::fs::set_permissions(&key_dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        let state_dir = dir.path().join("state");

        let registry = approval_registry_path(&key_path, &state_dir).unwrap();

        assert!(registry.starts_with(&state_dir));
        assert!(registry.file_name().unwrap().len() <= 100);
        std::fs::set_permissions(&key_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn stable_registry_honors_a_consumed_approval_at_the_legacy_path() {
        let dir = tempfile::tempdir().unwrap();
        let key = ApprovalKey::new(vec![7; 32]);
        let file = dir.path().join("rapport.html");
        let approval = dir.path().join("approval.json");
        let bytes = b"version approuvee";
        std::fs::write(&file, bytes).unwrap();
        let approval_bytes = signed("rapport.html", bytes, &key);
        let parsed: DeliverableApproval = serde_json::from_slice(&approval_bytes).unwrap();
        std::fs::write(&approval, approval_bytes).unwrap();
        let trace_dir = dir.path().join("cwd/logs/deliveries");
        let legacy_registry = trace_dir.join(".used-approvals");
        ensure_private_directory(&legacy_registry).unwrap();
        std::fs::write(
            legacy_registry.join(deliverable_hash(parsed.signature.as_bytes())),
            [],
        )
        .unwrap();

        let error = validate_and_record_with_registry(
            &file,
            &approval,
            &key,
            DeliveryPaths {
                trace_dir: &trace_dir,
                registry_dir: &dir.path().join("stable-registry"),
                legacy_registry_dir: &legacy_registry,
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains("already used"));
    }

    #[test]
    fn refuses_an_approval_for_another_deliverable_id() {
        let dir = tempfile::tempdir().unwrap();
        let key = ApprovalKey::new(vec![7; 32]);
        let file = dir.path().join("rapport.html");
        let approval = dir.path().join("approval.json");
        std::fs::write(&file, b"rapport").unwrap();
        std::fs::write(&approval, signed("autre.html", b"rapport", &key)).unwrap();

        let result = validate_and_record(&file, &approval, &key, &dir.path().join("traces"));
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("different deliverable"));
    }

    #[test]
    fn stdout_flush_failures_are_returned_to_the_caller() {
        struct FlushFails(Vec<u8>);

        impl std::io::Write for FlushFails {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.extend_from_slice(bytes);
                Ok(bytes.len())
            }

            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::Error::other("injected flush failure"))
            }
        }

        let mut output = FlushFails(Vec::new());
        let mut content = std::io::Cursor::new(b"approved bytes");
        assert!(write_handoff(&mut output, &mut content).is_err());
        assert_eq!(output.0, b"approved bytes");
    }

    #[test]
    fn failed_handoff_releases_the_approval_reservation() {
        struct FlushFails;

        impl std::io::Write for FlushFails {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                Ok(bytes.len())
            }

            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::Error::other("injected flush failure"))
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let key = ApprovalKey::new(vec![7; 32]);
        let file = dir.path().join("rapport.html");
        let approval = dir.path().join("approval.json");
        let traces = dir.path().join("traces");
        let bytes = b"rapport";
        std::fs::write(&file, bytes).unwrap();
        std::fs::write(&approval, signed("rapport.html", bytes, &key)).unwrap();
        let (_spool, reservation, _) =
            validate_and_record(&file, &approval, &key, &traces).unwrap();
        let mut content = std::io::Cursor::new(bytes);
        assert!(write_handoff(&mut FlushFails, &mut content).is_err());
        drop(reservation);

        let (retry_spool, retry_reservation, _) =
            validate_and_record(&file, &approval, &key, &traces).unwrap();
        assert_eq!(std::fs::read(retry_spool.path()).unwrap(), bytes);
        drop(retry_reservation);
    }

    #[test]
    fn trace_names_remain_distinct_when_timestamps_match() {
        assert_ne!(
            trace_file_name(0, "approval-a"),
            trace_file_name(0, "approval-b")
        );
    }

    struct FakeMailer {
        calls: std::cell::Cell<usize>,
        sent: std::cell::RefCell<Vec<u8>>,
        fail: bool,
    }

    impl Mailer for FakeMailer {
        fn send(
            &self,
            _config: &SmtpConfig,
            _to: &str,
            _filename: &str,
            content: &[u8],
        ) -> Result<(), MailerError> {
            self.calls.set(self.calls.get() + 1);
            self.sent.borrow_mut().extend_from_slice(content);
            if self.fail {
                Err(MailerError)
            } else {
                Ok(())
            }
        }
    }

    fn smtp_config() -> SmtpConfig {
        SmtpConfig {
            host: "smtp.example.test".into(),
            port: 587,
            username: "agent@example.test".into(),
            password: "secret-mail-password".into(),
            from: "sender@example.test".into(),
        }
    }

    fn fake_mailer(fail: bool) -> FakeMailer {
        FakeMailer {
            calls: std::cell::Cell::new(0),
            sent: std::cell::RefCell::new(Vec::new()),
            fail,
        }
    }

    fn send_args(file: PathBuf, approval: PathBuf, confirm: bool) -> DeliverArgs {
        DeliverArgs {
            file,
            approval,
            send: true,
            to: Some("client@example.test".into()),
            confirm,
        }
    }

    #[test]
    fn simulation_does_not_send_or_consume_the_approval() {
        let dir = tempfile::tempdir().unwrap();
        let key = ApprovalKey::new(vec![7; 32]);
        let file = dir.path().join("rapport.html");
        let approval = dir.path().join("approval.json");
        let traces = dir.path().join("traces");
        let bytes = b"rapport approuve";
        std::fs::write(&file, bytes).unwrap();
        std::fs::write(&approval, signed("rapport.html", bytes, &key)).unwrap();
        let mailer = fake_mailer(false);

        send_email(
            &send_args(file.clone(), approval.clone(), false),
            &key,
            &traces,
            &smtp_config(),
            &mailer,
            "client@example.test",
        )
        .unwrap();

        assert_eq!(mailer.calls.get(), 0);
        assert!(mailer.sent.borrow().is_empty());
        assert!(validate_and_record(&file, &approval, &key, &traces).is_ok());
        let status = std::fs::read_dir(&traces)
            .unwrap()
            .flatten()
            .find_map(|entry| {
                let bytes = std::fs::read(entry.path()).ok()?;
                let trace: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
                (trace["event"] == "email_delivery").then_some(trace)
            })
            .unwrap();
        assert_eq!(status["status"], "simulation");
        assert!(status["recipient_ref"].as_str().is_some());
        assert!(!status.to_string().contains("client@example.test"));
    }

    #[test]
    fn confirm_sends_the_spooled_approved_bytes_once_and_consumes_approval() {
        let dir = tempfile::tempdir().unwrap();
        let key = ApprovalKey::new(vec![7; 32]);
        let file = dir.path().join("rapport.html");
        let approval = dir.path().join("approval.json");
        let traces = dir.path().join("traces");
        let bytes = b"rapport approuve";
        std::fs::write(&file, bytes).unwrap();
        std::fs::write(&approval, signed("rapport.html", bytes, &key)).unwrap();
        let mailer = fake_mailer(false);

        send_email(
            &send_args(file.clone(), approval.clone(), true),
            &key,
            &traces,
            &smtp_config(),
            &mailer,
            "client@example.test",
        )
        .unwrap();

        assert_eq!(mailer.calls.get(), 1);
        assert_eq!(&*mailer.sent.borrow(), bytes);
        assert!(validate_and_record(&file, &approval, &key, &traces)
            .unwrap_err()
            .to_string()
            .contains("already used"));
    }

    #[test]
    fn mail_failure_does_not_consume_approval_or_expose_the_secret() {
        let dir = tempfile::tempdir().unwrap();
        let key = ApprovalKey::new(vec![7; 32]);
        let file = dir.path().join("rapport.html");
        let approval = dir.path().join("approval.json");
        let traces = dir.path().join("traces");
        let bytes = b"rapport approuve";
        std::fs::write(&file, bytes).unwrap();
        std::fs::write(&approval, signed("rapport.html", bytes, &key)).unwrap();
        let mailer = fake_mailer(true);
        let error = send_email(
            &send_args(file.clone(), approval.clone(), true),
            &key,
            &traces,
            &smtp_config(),
            &mailer,
            "client@example.test",
        )
        .unwrap_err()
        .to_string();

        assert_eq!(mailer.calls.get(), 1);
        assert!(!error.contains("secret-mail-password"));
        assert!(validate_and_record(&file, &approval, &key, &traces).is_ok());
        let trace_text = std::fs::read_dir(&traces)
            .unwrap()
            .flatten()
            .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
            .collect::<String>();
        assert!(trace_text.contains("échec"));
        assert!(!trace_text.contains("secret-mail-password"));
        assert!(!trace_text.contains("client@example.test"));
    }

    #[test]
    fn recipient_rejects_crlf_and_multiple_addresses() {
        assert!(validate_recipient("client@example.test\r\nBcc: attacker@example.test").is_err());
        assert!(validate_recipient("one@example.test,two@example.test").is_err());
    }

    #[test]
    fn invalid_or_changed_deliverables_never_reach_the_mailer() {
        let dir = tempfile::tempdir().unwrap();
        let key = ApprovalKey::new(vec![7; 32]);
        let file = dir.path().join("rapport.html");
        let approval = dir.path().join("approval.json");
        let traces = dir.path().join("traces");
        std::fs::write(&file, b"version modifiee").unwrap();
        std::fs::write(
            &approval,
            signed("rapport.html", b"version approuvee", &key),
        )
        .unwrap();
        let mailer = fake_mailer(false);
        let error = send_email(
            &send_args(file.clone(), approval.clone(), true),
            &key,
            &traces,
            &smtp_config(),
            &mailer,
            "client@example.test",
        )
        .unwrap_err();
        assert!(error.to_string().contains("not approved"));
        assert_eq!(mailer.calls.get(), 0);

        std::fs::write(&file, b"version approuvee").unwrap();
        let result = send_email(
            &send_args(file, approval, true),
            &key,
            &traces,
            &smtp_config(),
            &mailer,
            "client@example.test",
        );
        assert!(result.is_ok());
        assert_eq!(mailer.calls.get(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn smtp_config_file_must_not_be_readable_by_others() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("smtp.json");
        std::fs::write(
            &path,
            br#"{"host":"smtp.example.test","port":587,"username":"user","password":"secret-mail-password","from":"sender@example.test"}"#,
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let error = SmtpConfig::from_file(&path).err().unwrap().to_string();
        assert!(error.contains("mode 0600"));
        assert!(!error.contains("secret-mail-password"));
    }

    #[test]
    fn missing_smtp_configuration_fails_without_echoing_a_secret() {
        let error = SmtpConfig::from_values(
            None,
            Some("587".into()),
            Some("user".into()),
            Some("secret-mail-password".into()),
            Some("sender@example.test".into()),
        )
        .err()
        .unwrap()
        .to_string();
        assert!(error.contains("SMTP is not configured"));
        assert!(!error.contains("secret-mail-password"));
    }

    #[test]
    fn only_review_tools_may_hold_deliverable_approval_signing() {
        fn rust_sources(dir: &Path, output: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    rust_sources(&path, output);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    output.push(std::fs::read_to_string(path).unwrap());
                }
            }
        }

        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        for name in ["rgaa-mcp", "rgaa-mcp-http"] {
            let mut sources = Vec::new();
            rust_sources(&crates.join(name).join("src"), &mut sources);
            for source in sources {
                assert!(!source.contains("DeliverableApproval::sign"));
                assert!(!source.contains("ApprovalKey"));
            }
        }
    }
}
