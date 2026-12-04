//! Dev-only `rgaa_explore` MCP tool.
//!
//! Returns exploration hints, never findings, verdicts or evidence. Kept
//! behind the `dev-explore` feature and off by default so it cannot become
//! part of the audited MCP surface by accident.

use rgaa_explore::{ExploreOptions, ObservationKind};
use schemars::JsonSchema;
use serde::Deserialize;
use std::path::PathBuf;
use std::str::FromStr;

/// Input for the exploratory study tool.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ExploreRequest {
    /// Public http(s) URL to study.
    pub url: String,
    /// Path to the pinned Obscura binary (defaults to `RGAA_OBSCURA_BIN`).
    pub executable_path: Option<String>,
    /// Observations to capture: snapshot, screenshot, console, errors.
    pub include: Option<Vec<String>>,
    /// Per-command timeout in milliseconds (capped at 60000).
    pub timeout_ms: Option<u64>,
    /// Maximum characters kept per textual observation.
    pub max_output: Option<usize>,
    /// Leave the browser session open and report its run directory.
    pub keep_open: Option<bool>,
    /// Allow localhost/private-network URLs (off by default).
    pub allow_private_network: Option<bool>,
    /// Directory for persistent screenshots.
    pub artifact_dir: Option<String>,
    /// Optional `[width, height]` viewport.
    pub viewport: Option<Vec<u32>>,
    /// Isolated agent-browser namespace.
    pub namespace: Option<String>,
    /// Isolated agent-browser session name.
    pub session: Option<String>,
}

impl ExploreRequest {
    /// Convert the MCP request into runner options.
    ///
    /// # Errors
    ///
    /// Returns a message when the URL, observation names or viewport are
    /// invalid, the executable differs from the configured Obscura binary, or
    /// no configured Obscura binary is available.
    pub fn into_options(self) -> Result<ExploreOptions, String> {
        self.into_options_with_binary(std::env::var("RGAA_OBSCURA_BIN").ok())
    }

    fn into_options_with_binary(
        self,
        configured_binary: Option<String>,
    ) -> Result<ExploreOptions, String> {
        let executable_path = configured_binary
            .filter(|path| !path.is_empty())
            .filter(|path| {
                self.executable_path
                    .as_ref()
                    .is_none_or(|requested| requested == path)
            })
            .map(PathBuf::from)
            .ok_or_else(|| "use the configured RGAA_OBSCURA_BIN executable".to_owned())?;

        let mut options = ExploreOptions {
            url: self.url,
            executable_path,
            keep_open: self.keep_open.unwrap_or(false),
            allow_private_network: self.allow_private_network.unwrap_or(false),
            artifact_dir: self
                .artifact_dir
                .as_deref()
                .map(super::path_guard::directory_path)
                .transpose()
                .map_err(|_| "artifact_dir must be inside RGAA_OUTPUT_DIR".to_owned())?,
            namespace: self.namespace,
            session: self.session,
            ..ExploreOptions::default()
        };
        if let Some(timeout_ms) = self.timeout_ms {
            options.timeout_ms = timeout_ms;
        }
        if let Some(max_output) = self.max_output {
            options.max_output = max_output;
        }
        if let Some(requested) = self.include {
            if requested.is_empty() {
                return Err("include must not be empty".to_owned());
            }
            options.include = requested
                .into_iter()
                .map(|name| ObservationKind::from_str(&name))
                .collect::<Result<Vec<_>, _>>()?;
        }
        if let Some(viewport) = self.viewport {
            if viewport.len() != 2 {
                return Err("viewport must be [width, height]".to_owned());
            }
            options.viewport = Some((viewport[0], viewport[1]));
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_keep_the_session_closed_and_private_network_off() {
        let options = ExploreRequest {
            url: "https://example.com".to_owned(),
            executable_path: Some("/tmp/obscura".to_owned()),
            ..ExploreRequest::default()
        }
        .into_options_with_binary(Some("/tmp/obscura".to_owned()))
        .expect("options");
        assert!(!options.keep_open);
        assert!(!options.allow_private_network);
        assert!(options.viewport.is_none());
        let different_binary = ExploreRequest {
            url: "https://example.com".to_owned(),
            executable_path: Some("/tmp/arbitrary-program".to_owned()),
            ..ExploreRequest::default()
        };
        assert!(different_binary
            .into_options_with_binary(Some("/tmp/obscura".to_owned()))
            .is_err());
    }

    #[test]
    fn public_conversion_reads_configured_binary_from_environment() {
        let prior = std::env::var_os("RGAA_OBSCURA_BIN");
        std::env::set_var("RGAA_OBSCURA_BIN", "/tmp/configured-obscura");
        let options = ExploreRequest {
            url: "https://example.com".to_owned(),
            ..ExploreRequest::default()
        }
        .into_options()
        .expect("configured binary");
        assert_eq!(
            options.executable_path,
            PathBuf::from("/tmp/configured-obscura")
        );
        match prior {
            Some(value) => std::env::set_var("RGAA_OBSCURA_BIN", value),
            None => std::env::remove_var("RGAA_OBSCURA_BIN"),
        }
    }

    #[test]
    fn rejects_bad_viewport_and_unknown_observation() {
        let base = || ExploreRequest {
            url: "https://example.com".to_owned(),
            executable_path: Some("/tmp/obscura".to_owned()),
            ..ExploreRequest::default()
        };
        let mut bad_viewport = base();
        bad_viewport.viewport = Some(vec![1920]);
        assert!(bad_viewport
            .into_options_with_binary(Some("/tmp/obscura".to_owned()))
            .is_err());

        let mut bad_include = base();
        bad_include.include = Some(vec!["verdict".to_owned()]);
        assert!(bad_include
            .into_options_with_binary(Some("/tmp/obscura".to_owned()))
            .is_err());
    }
}
