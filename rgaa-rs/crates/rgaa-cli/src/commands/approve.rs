use std::path::PathBuf;

#[cfg(any(windows, test))]
fn parse_whoami_sid(output: &str) -> Option<&str> {
    let output = output.trim().strip_prefix('"')?;
    let bytes = output.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'"' {
            index += 1;
        } else if bytes.get(index + 1) == Some(&b'"') {
            index += 2;
        } else {
            if bytes.get(index + 1) != Some(&b',') || bytes.get(index + 2) != Some(&b'"') {
                return None;
            }
            let sid_start = index + 3;
            let sid_end = output[sid_start..].find('"')? + sid_start;
            let sid = &output[sid_start..sid_end];
            let mut parts = sid.strip_prefix("S-")?.split('-');
            if parts.all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
                && sid_end + 1 == bytes.len()
            {
                return Some(sid);
            }
            return None;
        }
    }
    None
}

#[cfg(any(windows, test))]
fn validate_system_directory_length(
    length: u32,
    capacity: usize,
    api_error: std::io::Error,
) -> Result<usize, CliError> {
    let length = length as usize;
    if length == 0 {
        return Err(CliError::execution(format!(
            "could not locate Windows system directory: {api_error}"
        )));
    }
    // A short buffer is not an API failure: the last OS error is unrelated.
    if length >= capacity {
        return Err(CliError::execution(format!(
            "Windows system directory buffer too small (returned length {length}, capacity {capacity})"
        )));
    }
    Ok(length)
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
}

#[cfg(windows)]
fn windows_system_directory() -> Result<PathBuf, CliError> {
    use std::os::windows::ffi::OsStringExt;

    let mut buffer = vec![0u16; 32_768];
    // SAFETY: the API writes at most `buffer.len()` UTF-16 units into this live writable buffer.
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) };
    // Read the OS error right after the call; the validator takes it so tests stay deterministic.
    let length =
        validate_system_directory_length(length, buffer.len(), std::io::Error::last_os_error())?;
    Ok(PathBuf::from(std::ffi::OsString::from_wide(
        &buffer[..length],
    )))
}

#[cfg(windows)]
const SDDL_REVISION_1: u32 = 1;
#[cfg(windows)]
const SE_FILE_OBJECT: u32 = 1;
#[cfg(windows)]
const DACL_SECURITY_INFORMATION: u32 = 0x0000_0004;
#[cfg(windows)]
const PROTECTED_DACL_SECURITY_INFORMATION: u32 = 0x8000_0000;

#[cfg(windows)]
#[link(name = "advapi32")]
unsafe extern "system" {
    #[link_name = "ConvertStringSecurityDescriptorToSecurityDescriptorW"]
    fn convert_string_security_descriptor_to_security_descriptor_w(
        descriptor: *const u16,
        revision: u32,
        security_descriptor: *mut *mut std::ffi::c_void,
        size: *mut u32,
    ) -> i32;
    #[link_name = "GetSecurityDescriptorDacl"]
    fn get_security_descriptor_dacl(
        security_descriptor: *mut std::ffi::c_void,
        dacl_present: *mut i32,
        dacl: *mut *mut std::ffi::c_void,
        dacl_defaulted: *mut i32,
    ) -> i32;
    #[link_name = "SetSecurityInfo"]
    fn set_security_info(
        handle: std::os::windows::io::RawHandle,
        object_type: u32,
        security_info: u32,
        owner: *mut std::ffi::c_void,
        group: *mut std::ffi::c_void,
        dacl: *mut std::ffi::c_void,
        sacl: *mut std::ffi::c_void,
    ) -> u32;
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    #[link_name = "LocalFree"]
    fn local_free(memory: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
}

#[cfg(windows)]
fn apply_restricted_acl(path: &std::path::Path, sid: &str) -> Result<(), CliError> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;

    const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

    let io = |error| CliError::execution(format!("{}: {error}", path.display()));
    // SetSecurityInfo skips existing descendants on handles opened with MAXIMUM_ALLOWED.
    let file = std::fs::OpenOptions::new()
        .access_mode(MAXIMUM_ALLOWED)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .map_err(io)?;
    let is_directory = file.metadata().map_err(io)?.is_dir();
    let inheritance = if is_directory { "OICI" } else { "" };
    let descriptor = format!("D:P(A;{inheritance};FA;;;{sid})");
    let descriptor: Vec<u16> = descriptor.encode_utf16().chain(Some(0)).collect();
    let mut security_descriptor = std::ptr::null_mut();
    // SAFETY: both pointers reference live writable/terminated buffers with the API's declared types.
    let converted = unsafe {
        convert_string_security_descriptor_to_security_descriptor_w(
            descriptor.as_ptr(),
            SDDL_REVISION_1,
            &mut security_descriptor,
            std::ptr::null_mut(),
        )
    };
    if converted == 0 {
        return Err(CliError::execution(format!(
            "{}: could not build approval key ACL: {}",
            path.display(),
            std::io::Error::last_os_error()
        )));
    }

    let mut dacl_present = 0;
    let mut dacl = std::ptr::null_mut();
    let mut dacl_defaulted = 0;
    // SAFETY: security_descriptor came from the successful converter above; output pointers are valid.
    let dacl_result = unsafe {
        get_security_descriptor_dacl(
            security_descriptor,
            &mut dacl_present,
            &mut dacl,
            &mut dacl_defaulted,
        )
    };
    let result = if dacl_result == 0 {
        Err(std::io::Error::last_os_error())
    } else if dacl_present == 0 || dacl.is_null() {
        Err(std::io::Error::other("security descriptor has no DACL"))
    } else {
        // SAFETY: file owns the open handle and the DACL remains live until LocalFree below.
        let status = unsafe {
            set_security_info(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                dacl,
                std::ptr::null_mut(),
            )
        };
        if status == 0 {
            Ok(())
        } else {
            Err(std::io::Error::from_raw_os_error(status as i32))
        }
    };
    // SAFETY: the converter allocated this descriptor with LocalAlloc, so LocalFree owns it.
    if !unsafe { local_free(security_descriptor) }.is_null() {
        // Read GetLastError before the logging machinery can overwrite it.
        let error = std::io::Error::last_os_error();
        tracing::warn!(%error, "could not free approval key security descriptor");
    }
    result.map_err(|error| {
        CliError::execution(format!("could not restrict approval key ACL: {error}"))
    })
}

#[cfg(windows)]
fn restrict_acl(path: &std::path::Path) -> Result<(), CliError> {
    use std::process::Command;

    let system32 = windows_system_directory()?;
    let whoami = Command::new(system32.join("whoami.exe"))
        .args(["/user", "/fo", "csv", "/nh"])
        .output()
        .map_err(|error| {
            CliError::execution(format!("could not identify current user: {error}"))
        })?;
    if !whoami.status.success() {
        return Err(CliError::execution("could not identify current user"));
    }
    let output = String::from_utf8_lossy(&whoami.stdout);
    let sid = parse_whoami_sid(&output)
        .ok_or_else(|| CliError::execution("could not read current user SID"))?;
    apply_restricted_acl(path, sid)
}

use rgaa_remediation::{ApprovalKey, PatchProposal};

use crate::commands::{write_output, CommonArgs};
use crate::CliError;

/// Environment variable that overrides where the approval key lives.
const KEY_FILE_ENV: &str = "RGAA_APPROVAL_KEY_FILE";

fn check_key_parent(path: &std::path::Path) -> Result<(), CliError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    let metadata = std::fs::symlink_metadata(parent).map_err(|e| {
        CliError::execution(format!(
            "{}: cannot inspect approval key directory: {e}",
            parent.display()
        ))
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(CliError::execution(format!(
            "{}: approval key parent must be a directory, not a symbolic link",
            parent.display()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // SAFETY: getuid reads the real user ID and has no pointer arguments or side effects.
        if metadata.uid() != unsafe { libc::getuid() } {
            return Err(CliError::execution(format!(
                "{}: approval key directory must be owned by the current user",
                parent.display()
            )));
        }
        if metadata.permissions().mode() & 0o022 != 0 {
            return Err(CliError::execution(format!(
                "{}: approval key directory is writable by group or others; restrict it with `chmod 700 {}`",
                parent.display(),
                parent.display()
            )));
        }
    }
    #[cfg(not(unix))]
    let _ = metadata;
    #[cfg(windows)]
    restrict_acl(parent)?;
    Ok(())
}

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
    check_key_parent(path)?;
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
    #[cfg(windows)]
    restrict_acl(path)?;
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
pub(crate) fn load_or_create_key(path: &std::path::Path) -> Result<ApprovalKey, CliError> {
    let io = |e: std::io::Error| CliError::execution(format!("{}: {e}", path.display()));
    if path.exists() {
        // Preserve partial keys for manual recovery; load_key rejects them without replacing the secret.
        return load_key(path);
    }
    let mut bytes = vec![0u8; 32];
    getrandom::getrandom(&mut bytes)
        .map_err(|e| CliError::execution(format!("no randomness: {e}")))?;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = std::fs::DirBuilder::new();
            builder
                .recursive(true)
                .mode(0o700)
                .create(dir)
                .map_err(io)?;
        }
        #[cfg(not(unix))]
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    check_key_parent(path)?;
    write_key_atomically(path, &bytes).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            CliError::execution(format!("{}: approval key already exists", path.display()))
        } else {
            io(error)
        }
    })?;
    Ok(ApprovalKey::new(bytes))
}

fn write_key_atomically(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    write_key_atomically_with(path, bytes, |file, bytes| {
        std::io::Write::write_all(file, bytes)
    })
}

fn write_key_atomically_with(
    path: &std::path::Path,
    bytes: &[u8],
    write: impl FnOnce(&mut std::fs::File, &[u8]) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    // The parent ACL is restricted before this private temporary file is created.
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    write(temp.as_file_mut(), bytes)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(path)
        .map(|_| ())
        .map_err(|error| error.error)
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

    fn private_tempdir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        dir
    }

    #[test]
    fn parses_the_sid_field_from_whoami_csv() {
        assert_eq!(
            parse_whoami_sid("\"DOMAIN\\User, Name\",\"S-1-5-21-42\"\r\n"),
            Some("S-1-5-21-42")
        );
        assert_eq!(
            parse_whoami_sid("\"DOMAIN\\S-1-5-99\",\"S-1-5-21-42\""),
            Some("S-1-5-21-42")
        );
        assert_eq!(parse_whoami_sid("\"User\",\"not-a-sid\""), None);
    }

    #[test]
    fn separates_a_short_system_directory_buffer_from_an_api_failure() {
        assert_eq!(
            validate_system_directory_length(19, 20, std::io::Error::other("unused")).unwrap(),
            19
        );
        for length in [20, 21] {
            assert_eq!(
                validate_system_directory_length(length, 20, std::io::Error::other("unused"))
                    .unwrap_err()
                    .to_string(),
                format!("Windows system directory buffer too small (returned length {length}, capacity 20)")
            );
        }
        let failure = validate_system_directory_length(0, 20, std::io::Error::other("api failed"))
            .unwrap_err()
            .to_string();
        assert_eq!(
            failure,
            "could not locate Windows system directory: api failed"
        );
    }

    #[cfg(windows)]
    #[link(name = "advapi32")]
    unsafe extern "system" {
        #[link_name = "GetAce"]
        fn get_ace(
            acl: *const std::ffi::c_void,
            index: u32,
            ace: *mut *mut std::ffi::c_void,
        ) -> i32;
        #[link_name = "EqualSid"]
        fn equal_sid(a: *const std::ffi::c_void, b: *const std::ffi::c_void) -> i32;
        #[link_name = "ConvertStringSidToSidW"]
        fn convert_string_sid_to_sid_w(sid: *const u16, sid_ptr: *mut *mut std::ffi::c_void)
            -> i32;
    }

    /// Checks the saved SDDL holds a single ACCESS_ALLOWED ACE granting
    /// FILE_ALL_ACCESS to `sid` (with inheritance for directories).
    /// `icacls /save` prints well-known SIDs as SDDL aliases (e.g. `LA` for the
    /// local Administrator), so the trustee is compared with EqualSid, not as text.
    #[cfg(windows)]
    fn assert_sddl_grants_full_control(sddl: &str, sid: &str, is_dir: bool) {
        const FILE_ALL_ACCESS: u32 = 0x001F_01FF;
        const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
        const OBJECT_INHERIT_ACE: u8 = 0x01;
        const CONTAINER_INHERIT_ACE: u8 = 0x02;

        let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() };
        let sddl_wide = wide(sddl);
        let mut descriptor = std::ptr::null_mut();
        // SAFETY: `sddl_wide` is a terminated UTF-16 buffer; the converter writes a LocalAlloc'd descriptor.
        let converted = unsafe {
            convert_string_security_descriptor_to_security_descriptor_w(
                sddl_wide.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(converted, 0, "could not parse saved SDDL: {sddl}");

        let mut dacl_present = 0;
        let mut dacl = std::ptr::null_mut();
        let mut defaulted = 0;
        // SAFETY: `descriptor` came from the successful converter call above; output pointers are valid.
        let dacl_ok = unsafe {
            get_security_descriptor_dacl(descriptor, &mut dacl_present, &mut dacl, &mut defaulted)
        };
        assert_ne!(dacl_ok, 0, "could not read the DACL of: {sddl}");
        assert_ne!(dacl_present, 0, "saved SDDL has no DACL: {sddl}");

        let mut ace = std::ptr::null_mut();
        // SAFETY: `dacl` is a valid ACL; index 0 exists because one ACE was counted already.
        let has_ace = unsafe { get_ace(dacl, 0, &mut ace) };
        assert_ne!(has_ace, 0, "saved DACL has no ACE: {sddl}");

        // SAFETY: `ace` points into the live DACL at an ACCESS_ALLOWED_ACE;
        // the header, mask and trustee SID all lie inside the ACE's declared size.
        let header = ace as *const u8;
        let ace_type = unsafe { *header };
        let ace_flags = unsafe { *header.add(1) };
        let mask = unsafe { std::ptr::read_unaligned(header.add(4) as *const u32) };
        let trustee = unsafe { header.add(8) as *const std::ffi::c_void };
        assert_eq!(
            ace_type, ACCESS_ALLOWED_ACE_TYPE,
            "ACE is not ACCESS_ALLOWED: {sddl}"
        );
        assert_eq!(
            mask, FILE_ALL_ACCESS,
            "ACE does not grant Full Control: {sddl}"
        );
        let expected_flags = if is_dir {
            OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE
        } else {
            0
        };
        assert_eq!(
            ace_flags, expected_flags,
            "unexpected ACE inheritance flags: {sddl}"
        );

        let sid_wide = wide(sid);
        let mut expected_sid = std::ptr::null_mut();
        // SAFETY: `sid_wide` is a terminated UTF-16 buffer; the converter allocates with LocalAlloc.
        let converted =
            unsafe { convert_string_sid_to_sid_w(sid_wide.as_ptr(), &mut expected_sid) };
        assert_ne!(converted, 0, "could not convert SID {sid}");
        // SAFETY: `trustee` points into the live DACL and `expected_sid` is a valid SID.
        let sids_equal = unsafe { equal_sid(trustee, expected_sid) };
        // SAFETY: `expected_sid` was allocated by ConvertStringSidToSidW via LocalAlloc.
        unsafe { local_free(expected_sid) };
        assert_eq!(sids_equal, 1, "ACE trustee does not match {sid}: {sddl}");

        // SAFETY: `descriptor` was allocated by the SDDL converter via LocalAlloc.
        unsafe { local_free(descriptor) };
    }

    #[cfg(windows)]
    #[test]
    fn restricts_existing_key_and_parent_acls() {
        let dir = tempfile::tempdir().expect("create test directory");
        let path = dir.path().join("approval.key");
        std::fs::write(&path, [7u8; 32]).expect("write fixture");

        load_key(&path).expect("load key after ACL restriction");

        let system32 =
            std::path::PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"))
                .join("System32");
        let whoami = std::process::Command::new(system32.join("whoami.exe"))
            .args(["/user", "/fo", "csv", "/nh"])
            .output()
            .expect("run whoami");
        assert!(whoami.status.success());
        let output = String::from_utf8_lossy(&whoami.stdout);
        let sid = parse_whoami_sid(&output).expect("parse current user SID");
        let acl_file = dir.path().join("acl.txt");
        for target in [dir.path(), path.as_path()] {
            let saved = std::process::Command::new(system32.join("icacls.exe"))
                .arg(target)
                .arg("/save")
                .arg(&acl_file)
                .output()
                .expect("save ACL");
            assert!(saved.status.success(), "icacls /save failed");
            let saved = std::fs::read(&acl_file).expect("read saved ACL");
            let saved = saved.strip_prefix(&[0xff, 0xfe]).unwrap_or(&saved);
            let units = saved.chunks_exact(2);
            assert!(units.remainder().is_empty(), "truncated UTF-16 ACL file");
            let units: Vec<u16> = units
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            let saved = String::from_utf16(&units).expect("decode saved ACL as UTF-16LE");
            let sddl = saved
                .lines()
                .find_map(|line| line.find("D:").map(|index| line[index..].trim()))
                .expect("saved ACL has a DACL");
            assert_eq!(
                sddl.matches('(').count(),
                1,
                "unexpected ACL entries: {sddl}"
            );
            assert_sddl_grants_full_control(sddl, sid, target.is_dir());
        }
    }

    #[cfg(windows)]
    #[test]
    fn resolves_the_actual_windows_system_directory() {
        let system32 = windows_system_directory().expect("locate Windows system directory");
        assert!(system32.join("whoami.exe").is_file());
        assert!(system32.join("icacls.exe").is_file());
    }

    #[cfg(windows)]
    #[test]
    fn restricting_the_key_does_not_change_sibling_acls() {
        let dir = tempfile::tempdir().expect("create test directory");
        let icacls = windows_system_directory()
            .expect("locate Windows system directory")
            .join("icacls.exe");
        let granted = std::process::Command::new(&icacls)
            .arg(dir.path())
            .args(["/grant", "*S-1-1-0:(OI)(CI)(R)"])
            .output()
            .expect("add inherited permission to test directory");
        assert!(granted.status.success());

        let sibling = dir.path().join("sibling.txt");
        std::fs::write(&sibling, b"sibling").expect("create sibling");
        let acl = || {
            let output = std::process::Command::new(&icacls)
                .arg(&sibling)
                .output()
                .expect("read sibling ACL");
            assert!(output.status.success());
            output.stdout
        };
        let before = acl();
        let path = dir.path().join("approval.key");
        std::fs::write(&path, [7u8; 32]).expect("write key fixture");
        load_key(&path).expect("restrict key ACL");
        assert_eq!(acl(), before, "the sibling ACL was changed");
    }

    #[test]
    fn key_is_created_once_and_private() {
        let dir = private_tempdir();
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

    #[test]
    fn interrupted_key_write_leaves_no_final_file() {
        let dir = private_tempdir();
        let path = dir.path().join("approval.key");

        let error = write_key_atomically_with(&path, &[7u8; 32], |file, bytes| {
            std::io::Write::write_all(file, &bytes[..8])?;
            Err(std::io::Error::other("simulated interrupted write"))
        })
        .unwrap_err();

        assert_eq!(error.to_string(), "simulated interrupted write");
        assert!(!path.exists());
    }

    #[test]
    fn partial_existing_key_is_preserved_and_rejected() {
        let dir = private_tempdir();
        let path = dir.path().join("approval.key");
        std::fs::write(&path, [7u8; 12]).unwrap();

        assert!(load_or_create_key(&path).is_err());
        assert_eq!(std::fs::read(path).unwrap(), [7u8; 12]);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_group_or_other_readable_key_without_exposing_its_contents() {
        use std::os::unix::fs::PermissionsExt;

        let dir = private_tempdir();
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
    fn refuses_group_or_other_writable_key_parent_and_accepts_private_parent() {
        use std::os::unix::fs::PermissionsExt;

        let dir = private_tempdir();
        let parent = dir.path().join("parent");
        std::fs::create_dir(&parent).unwrap();
        let path = parent.join("approval.key");
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o777)).unwrap();

        let error = load_or_create_key(&path).unwrap_err().to_string();
        assert!(error.contains("writable by group or others"));
        assert!(!path.exists());

        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o700)).unwrap();
        load_or_create_key(&path).unwrap();
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(load_key(&path)
            .unwrap_err()
            .to_string()
            .contains("writable by group or others"));
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(load_key(&path).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn creates_key_parent_with_private_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = private_tempdir();
        let path = dir.path().join("nested").join("approval.key");
        load_or_create_key(&path).unwrap();

        assert_eq!(
            std::fs::metadata(path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symbolic_link_key() {
        let dir = private_tempdir();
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
