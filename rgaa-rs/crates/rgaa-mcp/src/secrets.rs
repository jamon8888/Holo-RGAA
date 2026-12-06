use anyhow::{Context, Result};
use std::{
    io,
    path::{Path, PathBuf},
};

pub(super) fn load_secret_files(paths: impl IntoIterator<Item = PathBuf>) -> Result<()> {
    for path in paths {
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(error).with_context(|| format!("inspecting {}", path.display()))
            }
        };
        if !metadata.is_file() || metadata.file_type().is_symlink() {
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
            use std::os::unix::fs::MetadataExt;
            if path_metadata.file_type().is_symlink()
                || path_metadata.dev() != opened_metadata.dev()
                || path_metadata.ino() != opened_metadata.ino()
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("{} changed while opening", path.display()),
                )
                .into());
            }
        }
        #[cfg(not(unix))]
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
            let parent = path.parent().unwrap_or_else(|| Path::new("."));
            let parent_metadata = std::fs::metadata(parent)
                .with_context(|| format!("inspecting secret directory {}", parent.display()))?;
            if parent_metadata.permissions().mode() & 0o022 != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "{} is writable by group or other users; run chmod 700 on the directory",
                        parent.display()
                    ),
                )
                .into());
            }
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
            if std::env::var_os(&key).is_some_and(|existing| {
                existing
                    .to_str()
                    .is_some_and(|value| !value.trim().is_empty())
            }) {
                continue;
            }
            std::env::set_var(key, value);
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
