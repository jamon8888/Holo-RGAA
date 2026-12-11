//! Spider crawler integration for RGAA.
//!
//! Provides a Rig `PortableTool` that crawls a website and returns discovered
//! pages as `PageSummary` structs for LLM-based page selection.

mod egress;
pub mod error;
pub mod inventory;
mod robots;
pub mod spider_tool;
pub mod types;

pub use egress::{forbidden_domain, is_forbidden_ip, public_http_url, PublicResolver};
pub use error::SpiderError;
pub use inventory::{inventory, measure_coverage, Asset, AssetCoverage, AssetInventory, AssetKind};
pub use robots::{Decision, RobotsTxt};
pub use spider_tool::SpiderTool;
pub use types::{CrawlSiteArgs, CrawlSiteOutput, CrawlStats, PageSummary};
