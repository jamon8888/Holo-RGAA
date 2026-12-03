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
        None => Vec::new(),
    };
    let candidate = Path::new(path).canonicalize().map_err(|error| {
        crate::server::McpFailure::invalid(format!("output directory {path:?}: {error}"))
    })?;
    if !candidate.is_dir() || !allowed.iter().any(|root| candidate.starts_with(root)) {
        return Err(crate::server::McpFailure::invalid(format!(
            "output directory {path:?} resolves outside the configured output directory"
        )));
    }
    Ok(candidate)
}

pub(crate) fn output_file_path(path: &str) -> Result<PathBuf, crate::server::McpFailure> {
    let roots = std::env::var_os("RGAA_OUTPUT_DIR")
        .map(|raw| {
            std::env::split_paths(&raw)
                .filter_map(|root| root.canonicalize().ok())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let root = roots
        .first()
        .ok_or_else(|| crate::server::McpFailure::invalid("no output directory is allowed"))?;
    output_file_path_within(path, root)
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
        Ok(_) => !resolved
            .canonicalize()
            .is_ok_and(|file| file.starts_with(root)),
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
    if !metadata.is_file() || metadata.len() > MAX_DOCUMENT_BYTES {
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
        assert!(file_path_within("../outside/outside.html", &allowed).is_err());
        assert!(document_path_within("large.html", &allowed).is_err());
        std::fs::write(root.join("unsupported.pdf"), b"x").unwrap();
        assert!(document_path_within("unsupported.pdf", &allowed).is_err());
        assert!(validate_inline_document("notes.pdf", "text").is_err());
        assert!(validate_inline_document(
            "large.html",
            &"x".repeat(MAX_DOCUMENT_BYTES as usize + 1)
        )
        .is_err());
        assert!(output_file_path_within("../outside/result.png", &allowed[0]).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.join("outside.html"), root.join("linked.html"))
                .unwrap();
            assert!(file_path_within("linked.html", &allowed).is_err());
            std::os::unix::fs::symlink(&outside, root.join("output-link")).unwrap();
            assert!(output_file_path_within("output-link/result.png", &allowed[0]).is_err());
            std::os::unix::fs::symlink(
                outside.join("not-created.png"),
                root.join("broken-output-link.png"),
            )
            .unwrap();
            assert!(output_file_path_within("broken-output-link.png", &allowed[0]).is_err());
        }
        let _ = std::fs::remove_dir_all(root);
        let _ = std::fs::remove_dir_all(outside);
    }
}
