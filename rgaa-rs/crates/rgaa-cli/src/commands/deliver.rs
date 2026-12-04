//! Local handoff of deliverables after signed reviewer approval.

use std::io::Read;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rgaa_remediation::{deliverable_hash, ApprovalKey, DeliverableApproval};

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
    let (spool, reservation) = validate_and_record(
        &args.file,
        &args.approval,
        &key,
        Path::new("logs/deliveries"),
    )?;
    let mut content = spool
        .reopen()
        .map_err(|e| CliError::execution(format!("failed to read approved spool: {e}")))?;
    let mut stdout = std::io::stdout().lock();
    write_handoff(&mut stdout, &mut content)
        .map_err(|e| CliError::execution(format!("failed to write delivery to stdout: {e}")))?;
    reservation.commit();
    Ok(0)
}

fn write_handoff(output: &mut impl Write, content: &mut impl Read) -> std::io::Result<()> {
    // shortcut: stdout locks are process-local; callers must serialize deliver processes sharing a pipe.
    std::io::copy(content, output)?;
    output.flush()
}

fn validate_and_record(
    file: &Path,
    approval_file: &Path,
    key: &ApprovalKey,
    trace_dir: &Path,
) -> Result<(tempfile::NamedTempFile, ApprovalReservation), CliError> {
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
    let consumed_dir = trace_dir.join(".used-approvals");
    ensure_private_directory(&consumed_dir).map_err(|e| {
        CliError::execution(format!("failed to create private approval registry: {e}"))
    })?;
    let mut marker_options = std::fs::OpenOptions::new();
    marker_options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        marker_options.mode(0o600);
    }
    let marker_path = consumed_dir.join(&approval_ref);
    marker_options.open(&marker_path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            CliError::execution("approval already used: no delivery performed")
        } else {
            CliError::execution(format!("failed to reserve one-time approval: {e}"))
        }
    })?;
    let reservation = ApprovalReservation {
        marker_path,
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
    Ok((spool, reservation))
}

#[derive(Debug)]
struct ApprovalReservation {
    marker_path: PathBuf,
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
        }
    }
}

fn ensure_private_directory(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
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

        let (spool, reservation) = validate_and_record(&file, &approval, &key, &traces).unwrap();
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
                Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "injected flush failure",
                ))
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
        let (_spool, reservation) = validate_and_record(&file, &approval, &key, &traces).unwrap();
        let mut content = std::io::Cursor::new(bytes);
        assert!(write_handoff(&mut FlushFails, &mut content).is_err());
        drop(reservation);

        let (retry_spool, retry_reservation) =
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
