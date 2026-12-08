//! Chargement sûr des identifiants LLM pour les points d'entrée MCP.
use anyhow::{Context, Result};
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
};

const API_KEY_ENV: &str = "RGAA_LLM_API_KEY";
const KEYRING_SERVICE: &str = "rgaa";
const KEYRING_API_KEY_ITEM: &str = "myia_api_key";
const SYSTEMD_CREDENTIAL_NAME: &str = "llm_api_key";
const SYSTEMD_CREDENTIALS_DIRECTORY_ENV: &str = "CREDENTIALS_DIRECTORY";

const API_KEY_ENVS: &[&str] = &[
    API_KEY_ENV,
    "MYIA_API_KEY",
    "HOLO3_API_KEY",
    "OPENAI_API_KEY",
    "OPENROUTER_API_KEY",
    "GROQ_API_KEY",
    "MISTRAL_API_KEY",
    "DEEPSEEK_API_KEY",
    "TOGETHER_API_KEY",
    "XAI_API_KEY",
    "NVIDIA_API_KEY",
    "OLLAMA_API_KEY",
    "LMSTUDIO_API_KEY",
    "VLLM_API_KEY",
];

/// Loads API key sources into the process environment for the MCP binaries.
///
/// # Errors
///
/// Returns an error when a configured credential or secret file is unsafe or
/// cannot be read. An unavailable system keyring is treated as a fallback.
///
/// # Safety
///
/// Call before starting any other thread or allowing one to access the process
/// environment: this function calls `std::env::set_var`, which is not safe
/// against concurrent reads or writes of the environment.
pub unsafe fn load_mcp_secrets(use_systemd_credential: bool) -> Result<()> {
    (|| -> Result<()> {
        let process_keys: Vec<_> = API_KEY_ENVS
            .iter()
            .filter_map(|name| {
                std::env::var(name)
                    .ok()
                    .filter(|value| usable_key(value))
                    .map(|value| (*name, value))
            })
            .collect();
        load_project_env()?;
        if let Some(dir) = rgaa_license::LicenseCache::default_dir() {
            load_secret_files([
                dir.join("llm.env"),
                dir.join("compte.env"),
                dir.join(".env"),
            ])?;
        }
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            load_secret_files([home.join(".rgaa/env")])?;
        }

        let provider_name = std::env::var("RGAA_LLM_PROVIDER")
            .ok()
            .filter(|value| usable_key(value))
            .or_else(|| {
                if std::env::var("MYIA_API_KEY").is_ok_and(|value| usable_key(&value)) {
                    None
                } else if ["HOLO3_API_KEY", "HOLO3_BASE_URL", "HOLO3_MODEL"]
                    .iter()
                    .any(|name| std::env::var(name).is_ok_and(|v| usable_key(&v)))
                {
                    Some("holo3".to_owned())
                } else {
                    None
                }
            })
            .unwrap_or_else(|| "myia".to_owned())
            .to_ascii_lowercase();
        let native_key_var = rgaa_core::provider::provider(&provider_name)
            .map(|provider| provider.key_var)
            .unwrap_or("MYIA_API_KEY");
        let process_generic = process_keys
            .iter()
            .find(|(name, _)| *name == API_KEY_ENV)
            .map(|(_, value)| value.clone());
        let process_native = process_keys
            .iter()
            .find(|(name, _)| *name == native_key_var)
            .map(|(_, value)| value.clone());
        let process_key = process_generic.or(process_native);
        let file_key = std::env::var(API_KEY_ENV)
            .ok()
            .filter(|value| usable_key(value))
            .or_else(|| {
                std::env::var(native_key_var)
                    .ok()
                    .filter(|value| usable_key(value))
            });
        let key = resolve_key(
            process_key,
            || {
                if use_systemd_credential {
                    load_systemd_api_key()
                } else {
                    Ok(None)
                }
            },
            || {
                if provider_name == "myia" {
                    read_keyring_api_key().or_else(|| {
                        tracing::info!(
                            source = "system keyring",
                            "no API key found or keyring unavailable; trying secret files"
                        );
                        None
                    })
                } else {
                    None
                }
            },
            file_key,
        )?;
        if let Some(key) = key {
            std::env::set_var(API_KEY_ENV, key);
        }
        Ok(())
    })()
}

fn usable_key(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty() && !(value.starts_with("${") && value.ends_with('}'))
}

#[cfg(unix)]
fn same_file_identity(left: &std::fs::Metadata, right: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    left.dev() == right.dev() && left.ino() == right.ino()
}

fn resolve_key(
    process_key: Option<String>,
    credential: impl FnOnce() -> Result<Option<String>>,
    keyring: impl FnOnce() -> Option<String>,
    file_key: Option<String>,
) -> Result<Option<String>> {
    if process_key.as_deref().is_some_and(usable_key) {
        return Ok(process_key);
    }
    if let Some(key) = credential()?.filter(|key| usable_key(key)) {
        return Ok(Some(key));
    }
    Ok(keyring()
        .filter(|key| usable_key(key))
        .or_else(|| file_key.filter(|key| usable_key(key))))
}

fn load_systemd_api_key() -> Result<Option<String>> {
    let Some(directory) = std::env::var_os(SYSTEMD_CREDENTIALS_DIRECTORY_ENV)
        .filter(|directory| !directory.is_empty())
    else {
        return Ok(None);
    };
    let credential =
        read_systemd_credential(&PathBuf::from(directory).join(SYSTEMD_CREDENTIAL_NAME))?;
    if credential.is_none() {
        tracing::info!(
            source = "systemd credential",
            "credential llm_api_key is unavailable; trying the system keyring"
        );
    }
    Ok(credential)
}

fn read_systemd_credential(path: &Path) -> Result<Option<String>> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("inspecting {}", path.display())),
    };
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is not a regular credential file", path.display()),
        )
        .into());
    }
    let mut file =
        std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let opened_metadata = file
        .metadata()
        .with_context(|| format!("inspecting {}", path.display()))?;
    let path_metadata = std::fs::symlink_metadata(path)
        .with_context(|| format!("inspecting {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if path_metadata.file_type().is_symlink()
            || !same_file_identity(&metadata, &opened_metadata)
            || !same_file_identity(&path_metadata, &opened_metadata)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} changed while opening", path.display()),
            )
            .into());
        }
        if opened_metadata.permissions().mode() & 0o044 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("{} is readable by group or other users", path.display()),
            )
            .into());
        }
    }
    // shortcut: Windows credential ACLs and path replacement races are not checked; add native ACL and handle identity checks when supported.
    if !opened_metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is not a regular credential file", path.display()),
        )
        .into());
    }
    let mut value = String::new();
    file.read_to_string(&mut value)
        .with_context(|| format!("reading {}", path.display()))?;
    let value = value.trim();
    Ok((!value.is_empty()).then(|| value.to_owned()))
}

fn read_keyring_api_key() -> Option<String> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_API_KEY_ITEM)
        .ok()?
        .get_password()
        .ok()
        .filter(|key| !key.trim().is_empty())
}

pub(super) fn load_secret_files(paths: impl IntoIterator<Item = PathBuf>) -> Result<()> {
    for path in paths {
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(error).with_context(|| format!("inspecting {}", path.display()))
            }
        };
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} is not a regular file", path.display()),
            )
            .into());
        }
        let file =
            std::fs::File::open(&path).with_context(|| format!("opening {}", path.display()))?;
        let opened_metadata = file
            .metadata()
            .with_context(|| format!("inspecting {}", path.display()))?;
        let path_metadata = std::fs::symlink_metadata(&path)
            .with_context(|| format!("inspecting {}", path.display()))?;
        #[cfg(unix)]
        {
            if path_metadata.file_type().is_symlink()
                || !same_file_identity(&metadata, &opened_metadata)
                || !same_file_identity(&path_metadata, &opened_metadata)
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("{} changed while opening", path.display()),
                )
                .into());
            }
        }
        #[cfg(not(unix))]
        // shortcut: Windows path replacement races are not identity-checked; add native handle identity checks when Windows secret files are supported.
        if path_metadata.file_type().is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} is not a regular file", path.display()),
            )
            .into());
        }
        if !opened_metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} is not a regular file", path.display()),
            )
            .into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let parent = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            check_secret_directories(parent)?;
            if opened_metadata.permissions().mode() & 0o077 != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "{} is readable by group or other users; run chmod 600",
                        path.display()
                    ),
                )
                .into());
            }
        }
        let mut values = dotenvy::from_read_iter(file);
        for value in &mut values {
            let (key, value) = value.map_err(|error| match error {
                dotenvy::Error::LineParse(_, line) => {
                    anyhow::anyhow!("invalid dotenv syntax at {}:{line}", path.display())
                }
                error => anyhow::anyhow!("could not parse {}: {error}", path.display()),
            })?;
            if value.trim().is_empty() {
                continue;
            }
            if std::env::var(&key).is_ok_and(|existing| usable_key(&existing)) {
                continue;
            }
            std::env::set_var(key, value);
        }
    }
    Ok(())
}

#[cfg(unix)]
fn check_secret_directories(path: &Path) -> Result<()> {
    let absolute_path = if path.is_absolute() {
        std::borrow::Cow::Borrowed(path)
    } else {
        std::borrow::Cow::Owned(std::env::current_dir()?.join(path))
    };
    use std::os::unix::fs::PermissionsExt;
    for directory in absolute_path.ancestors() {
        let metadata = std::fs::metadata(directory)
            .with_context(|| format!("inspecting secret directory {}", directory.display()))?;
        let mode = metadata.permissions().mode();
        if mode & 0o022 != 0 && mode & 0o1000 == 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "{} is writable by group or other users; secure the secret directory path",
                    directory.display()
                ),
            )
            .into());
        }
    }
    Ok(())
}

pub(super) fn load_project_env() -> Result<()> {
    for dir in std::env::current_dir()?.ancestors() {
        let path = dir.join(".env");
        match std::fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() => return load_secret_files([path]),
            Ok(_) => continue,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(error).with_context(|| format!("inspecting {}", path.display()))
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[cfg(unix)]
    #[test]
    fn reads_a_private_systemd_credential_without_trailing_newlines() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after UNIX epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("rgaa-mcp-private-credential-{unique}"));
        fs::write(&path, "synthetic-test-secret\n").expect("write synthetic credential");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
            .expect("secure synthetic credential");

        assert_eq!(
            read_systemd_credential(&path)
                .expect("read private credential")
                .as_deref(),
            Some("synthetic-test-secret")
        );
        fs::remove_file(path).expect("remove synthetic credential");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_systemd_credential_readable_by_others() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after UNIX epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("rgaa-mcp-credential-{unique}"));
        fs::write(&path, "synthetic-test-secret\n").expect("write synthetic credential");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644))
            .expect("make credential readable by others");

        let error = read_systemd_credential(&path).expect_err("insecure credential must fail");
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(!format!("{error:#}").contains("synthetic-test-secret"));
        fs::remove_file(path).expect("remove synthetic credential");
    }

    #[test]
    fn placeholder_values_are_not_credentials() {
        assert!(!usable_key("${user_config.llm_api_key}"));
        assert!(!usable_key("  "));
        assert!(usable_key("synthetic-fake-key"));
    }

    #[test]
    fn resolves_process_systemd_keyring_and_file_priority_without_backend() {
        assert_eq!(
            resolve_key(
                Some("process-fake".into()),
                || panic!("process key must win"),
                || panic!("process key must win"),
                Some("file-fake".into())
            )
            .expect("resolve process key")
            .as_deref(),
            Some("process-fake")
        );
        assert_eq!(
            resolve_key(
                None,
                || Ok(Some("systemd-fake".into())),
                || panic!("systemd key must win"),
                Some("file-fake".into())
            )
            .expect("resolve systemd key")
            .as_deref(),
            Some("systemd-fake")
        );
        assert_eq!(
            resolve_key(
                None,
                || Ok(None),
                || Some("keyring-fake".into()),
                Some("file-fake".into())
            )
            .expect("resolve fake keyring")
            .as_deref(),
            Some("keyring-fake")
        );
    }

    #[test]
    fn loads_multiple_files_with_first_file_priority() {
        const KEY: &str = "RGAA_MCP_TEST_SECRET_FILE_ORDER";
        const ENV_KEY: &str = "RGAA_MCP_TEST_SECRET_ENV_PRIORITY";
        const BLANK_FILE_KEY: &str = "RGAA_MCP_TEST_SECRET_BLANK_FILE";
        std::env::remove_var(KEY);
        std::env::set_var(ENV_KEY, " ");

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after UNIX epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("rgaa-mcp-secrets-{unique}"));
        fs::create_dir(&dir).expect("create test directory");
        #[cfg(unix)]
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
            .expect("secure test directory");
        let llm = dir.join("llm.env");
        let compte = dir.join("compte.env");
        fs::write(
            &llm,
            format!("{KEY}=first-fake-value\n{ENV_KEY}=file-fake-value\n{BLANK_FILE_KEY}=\n"),
        )
        .expect("write llm fixture");
        fs::write(
            &compte,
            format!(
                "{KEY}=second-fake-value\n{ENV_KEY}=later-fake-value\n{BLANK_FILE_KEY}=second-fake-value\n"
            ),
        )
        .expect("write account fixture");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&llm, fs::Permissions::from_mode(0o600))
                .expect("secure llm fixture");
            fs::set_permissions(&compte, fs::Permissions::from_mode(0o600))
                .expect("secure account fixture");
        }

        load_secret_files([llm, compte]).expect("load files");

        assert_eq!(std::env::var(KEY).as_deref(), Ok("first-fake-value"));
        assert_eq!(std::env::var(ENV_KEY).as_deref(), Ok("file-fake-value"));
        assert_eq!(
            std::env::var(BLANK_FILE_KEY).as_deref(),
            Ok("second-fake-value")
        );
        std::env::remove_var(KEY);
        std::env::remove_var(ENV_KEY);
        std::env::remove_var(BLANK_FILE_KEY);
        fs::remove_dir_all(dir).expect("remove test directory");
    }

    #[test]
    fn dotenv_parse_errors_do_not_expose_values() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after UNIX epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("rgaa-mcp-malformed-{unique}.env"));
        fs::write(&path, "MYIA_API_KEY='fake-secret-do-not-leak\n").expect("write fixture");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("secure fixture");
        }

        let error = load_secret_files([path.clone()]).expect_err("malformed dotenv must fail");
        assert!(
            !format!("{error:?} {error}").contains("fake-secret-do-not-leak"),
            "dotenv diagnostic exposed its value: {error:?}"
        );
        fs::remove_file(path).expect("remove fixture");
    }

    #[cfg(unix)]
    #[test]
    fn multiline_dotenv_parse_errors_do_not_expose_values() {
        use std::os::unix::fs::PermissionsExt;

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after UNIX epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("rgaa-mcp-multiline-{unique}.env"));
        fs::write(
            &path,
            "MYIA_API_KEY=\"first line\nsecond-secret-do-not-leak\n",
        )
        .expect("write fixture");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("secure fixture");

        let error = load_secret_files([path.clone()]).expect_err("malformed dotenv must fail");
        assert!(
            !format!("{error:?} {error}").contains("second-secret-do-not-leak"),
            "dotenv diagnostic exposed multiline value: {error:?}"
        );
        fs::remove_file(path).expect("remove fixture");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_group_or_other_writable_secret_directory() {
        use std::os::unix::fs::PermissionsExt;

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after UNIX epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("rgaa-mcp-writable-config-{unique}"));
        fs::create_dir(&dir).expect("create test directory");
        let path = dir.join("llm.env");
        fs::write(&path, "RGAA_MCP_FAKE_KEY=fake-value\n").expect("write fixture");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("secure fixture");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o777)).expect("open fixture dir");

        let error = load_secret_files([path.clone()]).expect_err("writable config dir must fail");
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("secure fixture dir");
        fs::remove_dir_all(dir).expect("remove test directory");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_writable_ancestor_of_the_secret_directory() {
        use std::os::unix::fs::PermissionsExt;

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after UNIX epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("rgaa-mcp-ancestor-{unique}"));
        let nested = root.join("private");
        fs::create_dir_all(&nested).expect("create test directories");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o777)).expect("open ancestor");
        fs::set_permissions(&nested, fs::Permissions::from_mode(0o700)).expect("secure parent");
        let path = nested.join("llm.env");
        fs::write(&path, "RGAA_MCP_FAKE_KEY=fake-value\n").expect("write fixture");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("secure fixture");

        let error = load_secret_files([path]).expect_err("writable ancestor must fail");
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).expect("secure ancestor");
        fs::remove_dir_all(root).expect("remove test directories");
    }

    #[cfg(unix)]
    #[test]
    fn loads_a_relative_secret_filename_from_the_current_directory() {
        use std::os::unix::fs::OpenOptionsExt;

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after UNIX epoch")
            .as_nanos();
        let name = format!("rgaa-mcp-relative-{unique}.env");
        let key = format!("RGAA_RELATIVE_TEST_{unique}");
        let path = PathBuf::from(&name);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .expect("create private relative fixture");
        use std::io::Write;
        writeln!(file, "{key}=synthetic").expect("write fixture");

        check_secret_directories(Path::new(".")).expect("check relative parent ancestors");
        load_secret_files([path.clone()]).expect("load relative secret file");
        assert_eq!(std::env::var(&key).as_deref(), Ok("synthetic"));
        std::env::remove_var(key);
        fs::remove_file(path).expect("remove fixture");
    }

    #[cfg(unix)]
    #[test]
    fn reports_secret_file_metadata_errors_instead_of_skipping_them() {
        use std::os::unix::fs::symlink;

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after UNIX epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("rgaa-mcp-loop-{unique}.env"));
        symlink(&path, &path).expect("create self-referential symlink");

        assert!(
            load_secret_files([path.clone()]).is_err(),
            "metadata error for configured secret file must not be ignored"
        );
        fs::remove_file(path).expect("remove test symlink");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinked_secret_files() {
        use std::os::unix::fs::symlink;

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after UNIX epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("rgaa-mcp-symlinked-secret-{unique}"));
        fs::create_dir(&dir).expect("create test directory");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
            .expect("secure test directory");
        let target = dir.join("target.env");
        let link = dir.join("llm.env");
        fs::write(&target, "RGAA_MCP_FAKE_KEY=fake-value\n").expect("write target");
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).expect("secure target");
        symlink(&target, &link).expect("create symlink");

        assert!(
            load_secret_files([link]).is_err(),
            "symlink must be refused"
        );

        fs::remove_dir_all(dir).expect("remove test directory");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_files_readable_by_group_or_other_users() {
        use std::os::unix::fs::PermissionsExt;

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after UNIX epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("rgaa-mcp-insecure-{unique}.env"));
        fs::write(&path, "RGAA_MCP_FAKE_KEY=fake-value\n").expect("write fixture");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("set fixture mode");

        let error = load_secret_files([path.clone()]).expect_err("insecure mode must be refused");
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
        fs::remove_file(path).expect("remove fixture");
    }
}
