//! MCP facade for the local RGAA engine and the configured agency account API.

pub mod groups;
pub mod license;
pub mod secrets;
pub mod server;
pub mod tools;

pub use license::{
    capture_license_outcome, denial_error_data, denial_error_data_for_tool, tool_license,
    upgrade_url_from_env, LicenseOutcome, ToolLicense, UPGRADE_URL_ENV,
};
pub use server::*;
pub use tools::*;
