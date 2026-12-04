use std::io::Write;
use std::path::{Path, PathBuf};

const MAX_DOCUMENT_BYTES: u64 = 2 * 1024 * 1024;
const DOCUMENT_EXTENSIONS: &[&str] = &["html", "htm", "jsx", "tsx", "js", "ts", "mjs", "vue"];

pub(crate) fn validate_inline_document(
    path: &str,
    content: &str,
) -> Result<(), crate::server::McpFailure> {
    let supported = Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            DOCUMENT_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        });
    if !supported || content.len() as u64 > MAX_DOCUMENT_BYTES {
        return Err(crate::server::McpFailure::invalid(format!(
            "inline source {path:?} must be a supported document under {MAX_DOCUMENT_BYTES} bytes"
        )));
    }
    Ok(())
}

pub(crate) fn document_path(path: &str) -> Result<PathBuf, crate::server::McpFailure> {
    let allowed = match std::env::var_os(super::source_map::ALLOWED_ROOTS_ENV) {
        Some(raw) => std::env::split_paths(&raw)
            .filter_map(|root| root.canonicalize().ok())
            .collect::<Vec<_>>(),
        None => std::env::current_dir()
            .ok()
            .and_then(|root| root.canonicalize().ok())
            .into_iter()
            .collect(),
    };
    if allowed.is_empty() {
        return Err(crate::server::McpFailure::invalid(
            "no import directory is allowed",
        ));
    }
    document_path_within(path, &allowed)
}

fn document_path_within(
    path: &str,
    allowed: &[PathBuf],
) -> Result<PathBuf, crate::server::McpFailure> {
    let resolved = file_path_within(path, allowed)?;
    if !resolved
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            DOCUMENT_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
    {
        return Err(crate::server::McpFailure::invalid(format!(
            "source file {path:?} has an unsupported document type"
        )));
    }
    Ok(resolved)
}

pub(crate) fn file_path(path: &str) -> Result<PathBuf, crate::server::McpFailure> {
    file_path_under(path, super::source_map::ALLOWED_ROOTS_ENV)
}

#[cfg(feature = "dev-explore")]
pub(crate) fn directory_path(path: &str) -> Result<PathBuf, crate::server::McpFailure> {
    let allowed = match std::env::var_os("RGAA_OUTPUT_DIR") {
        Some(raw) => std::env::split_paths(&raw)
            .filter_map(|root| root.canonicalize().ok())
            .collect::<Vec<_>>(),
        None => std::env::current_dir()
            .ok()
            .and_then(|root| root.canonicalize().ok())
            .into_iter()
            .collect(),
    };
    let supplied = Path::new(path);
    let unresolved = if supplied.is_absolute() {
        supplied.to_path_buf()
    } else {
        allowed
            .first()
            .map(|root| root.join(supplied))
            .ok_or_else(|| crate::server::McpFailure::invalid("no output directory is allowed"))?
    };
    let mut ancestor = unresolved.as_path();
    let mut missing = Vec::new();
    while !ancestor.exists() {
        missing.push(
            ancestor
                .file_name()
                .ok_or_else(|| crate::server::McpFailure::invalid("invalid output directory"))?
                .to_os_string(),
        );
        ancestor = ancestor
            .parent()
            .ok_or_else(|| crate::server::McpFailure::invalid("invalid output directory"))?;
    }
    let mut candidate = ancestor.canonicalize().map_err(|error| {
        crate::server::McpFailure::invalid(format!("output directory {path:?}: {error}"))
    })?;
    for part in missing.into_iter().rev() {
        candidate.push(part);
    }
    if !allowed.iter().any(|root| candidate.starts_with(root))
        || (unresolved.exists() && !candidate.is_dir())
    {
        return Err(crate::server::McpFailure::invalid(format!(
            "output directory {path:?} resolves outside the configured output directory"
        )));
    }
    Ok(candidate)
}

pub(crate) struct ConfinedOutput {
    root: cap_std::fs::Dir,
    relative: PathBuf,
}

impl ConfinedOutput {
    pub(crate) fn write(&self, bytes: &[u8]) -> Result<(), String> {
        use cap_std::fs::OpenOptions;
        let mut options = OpenOptions::new();
        options.write(true).create(true);
        let mut file = self
            .root
            .open_with(&self.relative, &options)
            .map_err(|e| e.to_string())?;
        let metadata = file.metadata().map_err(|e| e.to_string())?;
        if !metadata.is_file() || has_multiple_links_open(&file, &metadata) {
            return Err("output target must be a regular file with one link".into());
        }
        file.set_len(0).map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())
    }
}

pub(crate) fn output_file_path(
    path: &str,
) -> Result<(PathBuf, ConfinedOutput), crate::server::McpFailure> {
    let roots = std::env::var_os("RGAA_OUTPUT_DIR")
        .map(|raw| {
            std::env::split_paths(&raw)
                .filter_map(|root| root.canonicalize().ok())
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| {
            std::env::current_dir()
                .ok()
                .and_then(|root| root.canonicalize().ok())
                .into_iter()
                .collect()
        });
    let root = roots
        .first()
        .ok_or_else(|| crate::server::McpFailure::invalid("no output directory is allowed"))?;
    output_file_within(path, root)
}

fn output_file_within(
    path: &str,
    root: &Path,
) -> Result<(PathBuf, ConfinedOutput), crate::server::McpFailure> {
    let root_dir = cap_std::fs::Dir::open_ambient_dir(root, cap_std::ambient_authority())
        .map_err(|e| crate::server::McpFailure::invalid(format!("output directory: {e}")))?;
    let resolved = output_file_path_within(path, root)?;
    let relative = resolved
        .strip_prefix(root)
        .map_err(|_| crate::server::McpFailure::invalid("output file is outside output directory"))?
        .to_path_buf();
    Ok((
        resolved,
        ConfinedOutput {
            root: root_dir,
            relative,
        },
    ))
}

fn output_file_path_within(path: &str, root: &Path) -> Result<PathBuf, crate::server::McpFailure> {
    let supplied = Path::new(path);
    let candidate = if supplied.is_absolute() {
        supplied.to_path_buf()
    } else {
        root.join(supplied)
    };
    let parent = candidate
        .parent()
        .and_then(|parent| parent.canonicalize().ok())
        .ok_or_else(|| crate::server::McpFailure::invalid("output file parent must exist"))?;
    let resolved = parent.join(
        candidate
            .file_name()
            .filter(|name| !name.is_empty())
            .ok_or_else(|| crate::server::McpFailure::invalid("output file name is required"))?,
    );
    let existing_target_is_outside = match std::fs::symlink_metadata(&resolved) {
        Ok(metadata) => {
            metadata.file_type().is_symlink()
                || !metadata.is_file()
                || has_multiple_links(&resolved, &metadata)
                || !resolved
                    .canonicalize()
                    .is_ok_and(|file| file.starts_with(root))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    };
    if !parent.starts_with(root) || existing_target_is_outside {
        return Err(crate::server::McpFailure::invalid(format!(
            "output file {path:?} resolves outside the configured output directory"
        )));
    }
    Ok(resolved)
}

#[cfg(unix)]
fn has_multiple_links(_: &Path, metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    metadata.nlink() > 1
}

#[cfg(windows)]
fn has_multiple_links(path: &Path, _: &std::fs::Metadata) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    let Ok(file) = std::fs::File::open(path) else {
        return true;
    };
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns a valid open handle and information is a writable output struct.
    unsafe {
        GetFileInformationByHandle(file.as_raw_handle() as _, &mut information) == 0
            || information.nNumberOfLinks > 1
    }
}

#[cfg(not(any(unix, windows)))]
fn has_multiple_links(_: &Path, _: &std::fs::Metadata) -> bool {
    true
}

#[cfg(unix)]
fn has_multiple_links_open(_: &cap_std::fs::File, metadata: &cap_std::fs::Metadata) -> bool {
    use cap_std::fs::MetadataExt;
    metadata.nlink() > 1
}

#[cfg(windows)]
fn has_multiple_links_open(file: &cap_std::fs::File, _: &cap_std::fs::Metadata) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns a valid open handle and information is a writable output struct.
    unsafe {
        GetFileInformationByHandle(file.as_raw_handle() as _, &mut information) == 0
            || information.nNumberOfLinks > 1
    }
}

#[cfg(not(any(unix, windows)))]
fn has_multiple_links_open(_: &cap_std::fs::File, _: &cap_std::fs::Metadata) -> bool {
    true
}

fn file_path_under(path: &str, variable: &str) -> Result<PathBuf, crate::server::McpFailure> {
    let allowed = match std::env::var_os(variable) {
        Some(raw) => std::env::split_paths(&raw)
            .filter_map(|root| root.canonicalize().ok())
            .collect::<Vec<_>>(),
        None => std::env::current_dir()
            .ok()
            .and_then(|root| root.canonicalize().ok())
            .into_iter()
            .collect(),
    };
    file_path_within(path, &allowed)
}

fn file_path_within(path: &str, allowed: &[PathBuf]) -> Result<PathBuf, crate::server::McpFailure> {
    if allowed.is_empty() {
        return Err(crate::server::McpFailure::invalid(
            "no import directory is allowed",
        ));
    }
    let supplied = Path::new(path);
    let candidate = if supplied.is_absolute() {
        supplied.to_path_buf()
    } else {
        allowed[0].join(supplied)
    };
    let resolved = candidate.canonicalize().map_err(|error| {
        crate::server::McpFailure::invalid(format!("source file {path:?}: {error}"))
    })?;
    if !allowed.iter().any(|root| resolved.starts_with(root)) {
        return Err(crate::server::McpFailure::invalid(format!(
            "source file {path:?} resolves outside the import directory"
        )));
    }
    let metadata = std::fs::metadata(&resolved)
        .map_err(|error| crate::server::McpFailure::invalid(error.to_string()))?;
    if !metadata.is_file()
        || has_multiple_links(&resolved, &metadata)
        || metadata.len() > MAX_DOCUMENT_BYTES
    {
        return Err(crate::server::McpFailure::invalid(format!(
            "file {path:?} is not a regular file under {MAX_DOCUMENT_BYTES} bytes"
        )));
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_traversal_and_oversized_documents() {
        let root = std::env::temp_dir().join(format!("rgaa-path-guard-{}", std::process::id()));
        let outside = root.with_extension("outside");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("outside.html"), "ok").unwrap();
        let huge = root.join("large.html");
        std::fs::write(&huge, vec![b'x'; MAX_DOCUMENT_BYTES as usize + 1]).unwrap();
        let allowed = vec![root.canonicalize().unwrap()];
        let traversal = format!(
            "../{}/outside.html",
            outside.file_name().unwrap().to_string_lossy()
        );
        assert!(file_path_within(&traversal, &allowed).is_err());
        assert!(document_path_within("large.html", &allowed).is_err());
        std::fs::write(root.join("unsupported.pdf"), b"x").unwrap();
        assert!(document_path_within("unsupported.pdf", &allowed).is_err());
        assert!(validate_inline_document("notes.pdf", "text").is_err());
        assert!(validate_inline_document(
            "large.html",
            &"x".repeat(MAX_DOCUMENT_BYTES as usize + 1)
        )
        .is_err());
        let traversal = format!(
            "../{}/result.png",
            outside.file_name().unwrap().to_string_lossy()
        );
        assert!(output_file_path_within(&traversal, &allowed[0]).is_err());
        let (normal_path, normal_output) = output_file_within("normal.png", &allowed[0]).unwrap();
        normal_output.write(b"png").unwrap();
        assert_eq!(std::fs::read(normal_path).unwrap(), b"png");
        assert!(output_file_within(&traversal, &allowed[0]).is_err());
        assert!(
            output_file_within(outside.join("absolute.png").to_str().unwrap(), &allowed[0])
                .is_err()
        );
        std::fs::create_dir_all(root.join("race/sub")).unwrap();
        std::fs::create_dir_all(outside.join("sub")).unwrap();
        let race = output_file_within("race/sub/escape.png", &allowed[0])
            .unwrap()
            .1;
        std::fs::rename(root.join("race"), root.join("moved-race")).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.join("outside.html"), root.join("linked.html"))
                .unwrap();
            assert!(file_path_within("linked.html", &allowed).is_err());
            std::fs::hard_link(outside.join("outside.html"), root.join("hard-linked.html"))
                .unwrap();
            assert!(file_path_within("hard-linked.html", &allowed).is_err());
            std::fs::hard_link(
                outside.join("outside.html"),
                root.join("hard-linked-output.png"),
            )
            .unwrap();
            assert!(output_file_path_within("hard-linked-output.png", &allowed[0]).is_err());
            std::os::unix::fs::symlink(&outside, root.join("output-link")).unwrap();
            assert!(output_file_path_within("output-link/result.png", &allowed[0]).is_err());
            std::os::unix::fs::symlink(&outside, root.join("race")).unwrap();
            assert!(race.write(b"escape").is_err());
            assert!(!outside.join("sub/escape.png").exists());
            std::os::unix::fs::symlink(
                outside.join("not-created.png"),
                root.join("broken-output-link.png"),
            )
            .unwrap();
            assert!(output_file_path_within("broken-output-link.png", &allowed[0]).is_err());
        }
        #[cfg(not(unix))]
        assert!(race.write(b"escape").is_err());
        let prior_output = std::env::var_os("RGAA_OUTPUT_DIR");
        std::env::remove_var("RGAA_OUTPUT_DIR");
        let cwd = std::env::current_dir().unwrap().canonicalize().unwrap();
        assert!(output_file_path("Cargo.toml").unwrap().0.starts_with(&cwd));
        assert!(output_file_path("../Cargo.toml").is_err());
        #[cfg(feature = "dev-explore")]
        {
            assert_eq!(directory_path(".").unwrap(), cwd);
            assert!(directory_path("..").is_err());
            std::env::set_var("RGAA_OUTPUT_DIR", &root);
            assert_eq!(
                directory_path(&root.join("new/nested").to_string_lossy()).unwrap(),
                root.join("new/nested")
            );
        }
        if let Some(value) = prior_output {
            std::env::set_var("RGAA_OUTPUT_DIR", value);
        }
        let _ = std::fs::remove_dir_all(root);
        let _ = std::fs::remove_dir_all(outside);
    }
}
