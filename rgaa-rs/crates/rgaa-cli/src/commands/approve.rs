use std::path::PathBuf;

use rgaa_remediation::{ApprovalKey, PatchProposal};

use crate::commands::{write_output, CommonArgs};
use crate::CliError;

/// Environment variable that overrides where the approval key lives.
const KEY_FILE_ENV: &str = "RGAA_APPROVAL_KEY_FILE";

/// Arguments for `approve`: the human step that turns a proposal into an approval token.
#[derive(Debug, clap::Args)]
pub struct ApproveArgs {
    /// Shared CLI options.
    #[clap(flatten)]
    pub common: CommonArgs,
    /// Proposal id, as printed by `verify`.
    #[clap(long)]
    pub proposal: String,
    /// Proposal hash, as printed by `verify` (checked: the hash must look like one).
    #[clap(long)]
    pub hash: String,
}

pub(crate) fn key_path() -> Result<PathBuf, CliError> {
    if let Some(p) = std::env::var_os(KEY_FILE_ENV).filter(|p| !p.is_empty()) {
        return Ok(PathBuf::from(p));
    }
    default_key_path()
}

pub(crate) fn default_key_path() -> Result<PathBuf, CliError> {
    rgaa_license::LicenseCache::default_dir()
        .map(|d| d.join("approval.key"))
        .ok_or_else(|| CliError::execution("no config directory: set RGAA_APPROVAL_KEY_FILE to a private file path, e.g. ~/.config/rgaa/approval.key"))
}

pub(crate) fn load_key(path: &std::path::Path) -> Result<ApprovalKey, CliError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|e| {
        CliError::execution(format!(
            "{}: approval impossible without an existing key: {e}",
            path.display()
        ))
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(CliError::execution(format!(
            "{}: approval key must be a regular file, not a symbolic link",
            path.display()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(CliError::execution(format!(
                "{}: approval key permissions allow group or other access; correct with `chmod 600 {}`",
                path.display(),
                path.display()
            )));
        }
    }
    let bytes = std::fs::read(path).map_err(|e| {
        CliError::execution(format!(
            "{}: approval impossible without an existing key: {e}",
            path.display()
        ))
    })?;
    if bytes.len() < 32 {
        return Err(CliError::execution(format!(
            "{}: key too short",
            path.display()
        )));
    }
    Ok(ApprovalKey::new(bytes))
}

/// Loads the reviewer's key, creating it (32 random bytes, mode 0600) on first use.
fn load_or_create_key(path: &std::path::Path) -> Result<ApprovalKey, CliError> {
    let io = |e: std::io::Error| CliError::execution(format!("{}: {e}", path.display()));
    if path.exists() {
        return load_key(path);
    }
    let mut bytes = vec![0u8; 32];
    getrandom::getrandom(&mut bytes)
        .map_err(|e| CliError::execution(format!("no randomness: {e}")))?;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    // shortcut: Windows creation inherits the parent DACL, which may grant other users access; add current-user-only ACL creation when a supported Windows ACL API is available.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    std::io::Write::write_all(&mut opts.open(path).map_err(io)?, &bytes).map_err(io)?;
    Ok(ApprovalKey::new(bytes))
}

pub fn run(args: ApproveArgs) -> Result<i32, CliError> {
    if args.proposal.trim().is_empty() {
        return Err(CliError::invalid_input("proposal id must not be empty"));
    }
    if !args.hash.starts_with("rgaa-proposal-v2-") {
        return Err(CliError::invalid_input(
            "hash must be a v2 proposal hash (rgaa-proposal-v2-...)",
        ));
    }
    let key = load_or_create_key(&key_path()?)?;
    let token = token_for(&args.proposal, &args.hash, &key);
    write_output(&args.common.output, &format!("token={token}\n"))?;
    Ok(0)
}

fn token_for(proposal_id: &str, proposal_hash: &str, key: &ApprovalKey) -> String {
    PatchProposal::token_for(proposal_id, proposal_hash, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_is_created_once_and_private() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("approval.key");
        let a = load_or_create_key(&path).unwrap();
        let b = load_or_create_key(&path).unwrap();
        assert_eq!(a, b);
        assert_eq!(load_key(&path).unwrap(), a);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn refuses_group_or_other_readable_key_without_exposing_its_contents() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("approval.key");
        let secret = b"this key must never appear in the error";
        std::fs::write(&path, [secret.as_slice(), &[0; 8]].concat()).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();

        let error = load_key(&path).unwrap_err().to_string();
        assert!(error.contains("chmod 600"));
        assert!(!error.contains(std::str::from_utf8(secret).unwrap()));
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symbolic_link_key() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target.key");
        let link = dir.path().join("approval.key");
        std::fs::write(&target, [7u8; 32]).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let error = load_key(&link).unwrap_err().to_string();
        assert!(error.contains("symbolic link"));
        assert!(!error.contains(&format!("{:?}", [7u8; 32])));
    }

    #[test]
    fn token_matches_the_library_token() {
        let p = PatchProposal::new(
            "p",
            vec!["f".into()],
            "d",
            vec!["x".into()],
            "w",
            vec![],
            vec![],
            "e",
        );
        let key = ApprovalKey::new(vec![7u8; 32]);
        assert_eq!(
            token_for(&p.proposal_id, &p.proposal_hash, &key),
            p.approval_token(&key)
        );
    }
}
