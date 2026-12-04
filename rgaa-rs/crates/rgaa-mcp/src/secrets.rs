use std::{error::Error, io, path::PathBuf};

fn load_secret_files(paths: impl IntoIterator<Item = PathBuf>) -> Result<(), Box<dyn Error>> {
    for path in paths {
        if !path.exists() {
            continue;
        }
        let metadata = std::fs::metadata(&path)?;
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} is not a regular file", path.display()),
            )
            .into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o077 != 0 {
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
        dotenvy::from_path(path)?;
    }
    Ok(())
}

fn load_project_env() -> Result<(), Box<dyn Error>> {
    if let Some(path) = std::env::current_dir()?
        .ancestors()
        .map(|dir| dir.join(".env"))
        .find(|path| path.is_file())
    {
        load_secret_files([path])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn loads_multiple_files_with_first_file_priority() {
        const KEY: &str = "RGAA_MCP_TEST_SECRET_FILE_ORDER";
        const ENV_KEY: &str = "RGAA_MCP_TEST_SECRET_ENV_PRIORITY";
        std::env::remove_var(KEY);
        std::env::set_var(ENV_KEY, "process-fake-value");

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after UNIX epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("rgaa-mcp-secrets-{unique}"));
        fs::create_dir(&dir).expect("create test directory");
        let llm = dir.join("llm.env");
        let compte = dir.join("compte.env");
        fs::write(
            &llm,
            format!("{KEY}=first-fake-value\n{ENV_KEY}=file-fake-value\n"),
        )
        .expect("write llm fixture");
        fs::write(
            &compte,
            format!("{KEY}=second-fake-value\n{ENV_KEY}=later-fake-value\n"),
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
        assert_eq!(std::env::var(ENV_KEY).as_deref(), Ok("process-fake-value"));
        std::env::remove_var(KEY);
        std::env::remove_var(ENV_KEY);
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
