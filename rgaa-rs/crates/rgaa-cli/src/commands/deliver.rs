use std::path::{Path, PathBuf};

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

/// Verifies, records the handoff, then writes the exact approved bytes to stdout.
pub fn run(args: DeliverArgs) -> Result<i32, CliError> {
    if !args.approval.is_file() {
        return Err(CliError::execution(format!(
            "approbation absente ou illisible {}: aucun envoi effectué",
            args.approval.display()
        )));
    }
    let key = super::approve::load_key(&super::approve::key_path()?)?;
    let bytes = validate_and_record(&args.file, &args.approval, &key, Path::new("logs"))?;
    use std::io::Write;
    std::io::stdout()
        .lock()
        .write_all(&bytes)
        .map_err(|e| CliError::execution(format!("échec de la remise sur stdout: {e}")))?;
    Ok(0)
}

fn validate_and_record(
    file: &Path,
    approval_file: &Path,
    key: &ApprovalKey,
    trace_dir: &Path,
) -> Result<Vec<u8>, CliError> {
    let bytes = std::fs::read(file)
        .map_err(|e| CliError::execution(format!("livrable illisible {}: {e}", file.display())))?;
    let approval_bytes = std::fs::read(approval_file).map_err(|e| {
        CliError::execution(format!(
            "approbation absente ou illisible {}: aucun envoi effectué ({e})",
            approval_file.display()
        ))
    })?;
    let approval: DeliverableApproval = serde_json::from_slice(&approval_bytes).map_err(|e| {
        CliError::execution(format!("approbation invalide: aucun envoi effectué ({e})"))
    })?;
    let id = file
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| CliError::invalid_input("le nom du livrable doit être en UTF-8"))?;
    if approval.deliverable_id != id {
        return Err(CliError::execution(format!(
            "approbation d'un autre livrable (attendu {id:?}): aucun envoi effectué"
        )));
    }
    approval.ensure_sendable(id, &bytes, key).map_err(|e| {
        CliError::execution(format!("livrable non approuvé: {e}; aucun envoi effectué"))
    })?;

    let timestamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Nanos, true);
    let trace = serde_json::json!({
        "timestamp": timestamp,
        "deliverable_id": id,
        "deliverable_hash": deliverable_hash(&bytes),
        "approver": approval.reviewer,
    });
    std::fs::create_dir_all(trace_dir)
        .map_err(|e| CliError::execution(format!("impossible de créer la trace d'envoi: {e}")))?;
    let trace_path = trace_dir.join(format!(
        "rgaa-delivery-{}.jsonl",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    let line = serde_json::to_vec(&trace)
        .map_err(|e| CliError::execution(format!("impossible de sérialiser la trace: {e}")))?;
    use std::io::Write;
    let mut trace_file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&trace_path)
        .map_err(|e| {
            CliError::execution(format!(
                "impossible d'écrire la trace {}: {e}",
                trace_path.display()
            ))
        })?;
    trace_file
        .write_all(&line)
        .and_then(|()| trace_file.write_all(b"\n"))
        .map_err(|e| {
            CliError::execution(format!(
                "impossible d'écrire la trace {}: {e}",
                trace_path.display()
            ))
        })?;
    Ok(bytes)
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
        std::fs::read_dir(dir).map_or(0, |entries| entries.count())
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
        assert!(error.to_string().contains("aucun envoi effectué"));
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
    fn approved_handoff_records_the_reviewer_and_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let key = ApprovalKey::new(vec![7; 32]);
        let file = dir.path().join("rapport.html");
        let approval = dir.path().join("approval.json");
        let traces = dir.path().join("traces");
        let bytes = b"version approuvee";
        std::fs::write(&file, bytes).unwrap();
        std::fs::write(&approval, signed("rapport.html", bytes, &key)).unwrap();

        assert_eq!(
            validate_and_record(&file, &approval, &key, &traces).unwrap(),
            bytes
        );
        assert_eq!(trace_count(&traces), 1);
        let trace_path = std::fs::read_dir(traces)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let trace: serde_json::Value =
            serde_json::from_slice(&std::fs::read(trace_path).unwrap()).unwrap();
        assert_eq!(trace["approver"], "relectrice@example.test");
        assert_eq!(trace["deliverable_hash"], deliverable_hash(bytes));
        assert!(trace["timestamp"].as_str().is_some());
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
        assert!(result.unwrap_err().to_string().contains("autre livrable"));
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
