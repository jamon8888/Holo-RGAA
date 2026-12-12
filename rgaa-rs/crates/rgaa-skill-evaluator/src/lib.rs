//! SkillEvaluator integration for RGAA plugins (ADR 0006).
//!
//! This crate provides the Rust integration for NVIDIA SkillEvaluator, allowing
//! evaluation of RGAA plugin skills across three tiers:
//! - Tier 1: Static quality/schema/security checks (CI-blocking)
//! - Tier 2: Skill overlap analysis across plugin catalog
//! - Tier 3: Sandbox evaluation with MCP servers (requires model provider)

mod catalog;
mod harness;
mod python;
mod tier1;
mod tier2;
mod tier3;

pub use catalog::{CatalogSkill, ModelSpec, PluginCatalog, PluginKind, SkillSpec};
pub use harness::{EvaluationConfig, SkillEvaluatorHarness};
pub use python::PythonRunner;
pub use tier1::{
    check_json_schema as check_json_schema_public, run_tier1, Tier1Check, Tier1Result,
    TIER1_QUALITY_THRESHOLD,
};
pub use tier2::{run_tier2, OverlapSeverity, OverlapType, SkillOverlap, Tier2Result};
pub use tier3::{run_tier3, SandboxStatus, TaskResult, Tier3Result};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use thiserror::Error;

/// SkillEvaluator version pinned per ADR 0006
pub const SKILL_EVALUATOR_VERSION: &str = "1.4.0";

/// SkillEvaluator runner configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillEvaluatorConfig {
    /// Path to SkillEvaluator Python package or binary
    pub evaluator_path: Option<PathBuf>,
    /// Python interpreter to use
    pub python_path: PathBuf,
    /// Working directory for evaluation
    pub work_dir: PathBuf,
    /// Tier to run (1, 2, or 3)
    pub tier: u8,
    /// Path to plugin skills directory
    pub skills_dir: PathBuf,
    /// Path to SkillEvaluator catalog for Tier 2
    pub catalog_path: Option<PathBuf>,
    /// Path to MCP servers config for Tier 3
    pub mcp_servers_path: Option<PathBuf>,
    /// SkillEvaluator version to use (pinned per ADR 0006)
    pub version: String,
    /// Whether to fail CI on Tier 1 failures
    pub fail_on_tier1: bool,
    /// Timeout for evaluation in seconds
    pub timeout_seconds: u64,
}

impl Default for SkillEvaluatorConfig {
    fn default() -> Self {
        Self {
            evaluator_path: None,
            python_path: PathBuf::from("python3"),
            work_dir: PathBuf::from("."),
            tier: 1,
            skills_dir: PathBuf::from("skills"),
            catalog_path: None,
            mcp_servers_path: None,
            version: SKILL_EVALUATOR_VERSION.to_string(),
            fail_on_tier1: true,
            timeout_seconds: 300,
        }
    }
}

/// Evaluation result for a single skill
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillEvaluationResult {
    /// Skill identifier
    pub skill_id: String,
    /// Path to skill directory
    pub skill_path: PathBuf,
    /// Tier 1 results (if run)
    pub tier1: Option<Tier1Result>,
    /// Tier 2 results (if run)
    pub tier2: Option<Tier2Result>,
    /// Tier 3 results (if run)
    pub tier3: Option<Tier3Result>,
    /// Overall pass/fail
    pub passed: bool,
    /// Error message if any
    pub error: Option<String>,
}

/// Errors that can occur during SkillEvaluator operations
#[derive(Debug, Error)]
pub enum SkillEvaluatorError {
    #[error("Python execution failed: {0}")]
    PythonError(String),
    #[error("SkillEvaluator not found: {0}")]
    NotFound(String),
    #[error("Configuration error: {0}")]
    Config(String),
    #[error("Tier {tier} evaluation failed: {reason}")]
    TierFailed { tier: u8, reason: String },
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("Path error: {0}")]
    Path(String),
    #[error("Anyhow error: {0}")]
    Anyhow(#[from] anyhow::Error),
}

/// Result type for SkillEvaluator operations
pub type SkillEvaluatorResult<T> = Result<T, SkillEvaluatorError>;

/// SkillEvaluator harness for running evaluations
pub struct SkillEvaluator {
    config: SkillEvaluatorConfig,
}

impl SkillEvaluator {
    /// Create a new SkillEvaluator with the given configuration
    pub fn new(config: SkillEvaluatorConfig) -> Self {
        Self { config }
    }

    /// Create a SkillEvaluator with default configuration
    pub fn default() -> Self {
        Self::new(SkillEvaluatorConfig::default())
    }

    /// Get the current configuration
    pub fn config(&self) -> &SkillEvaluatorConfig {
        &self.config
    }

    /// Run evaluation for all skills in the skills directory
    pub async fn evaluate_all(&self) -> SkillEvaluatorResult<Vec<SkillEvaluationResult>> {
        let mut results = Vec::new();

        // Discover skill directories
        let skill_dirs = self.discover_skills().await?;

        for skill_dir in skill_dirs {
            let result = self.evaluate_skill(&skill_dir).await?;
            results.push(result);
        }

        Ok(results)
    }

    /// Run evaluation for a single skill
    pub async fn evaluate_skill(
        &self,
        skill_dir: &PathBuf,
    ) -> SkillEvaluatorResult<SkillEvaluationResult> {
        let skill_id = skill_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string();

        let mut result = SkillEvaluationResult {
            skill_id: skill_id.clone(),
            skill_path: skill_dir.clone(),
            tier1: None,
            tier2: None,
            tier3: None,
            passed: true,
            error: None,
        };

        // Run Tier 1 (always run if tier >= 1)
        if self.config.tier >= 1 {
            match run_tier1(skill_dir).await {
                Ok(tier1_result) => {
                    let tier1_passed = tier1_result.quality_passed;
                    result.tier1 = Some(tier1_result);
                    if !tier1_passed && self.config.fail_on_tier1 {
                        result.passed = false;
                        result.error = Some("Tier 1 quality threshold not met".to_string());
                    }
                }
                Err(e) => {
                    result.passed = false;
                    result.error = Some(format!("Tier 1 evaluation failed: {}", e));
                }
            }
        }

        // Run Tier 2 (if tier >= 2)
        if self.config.tier >= 2 && result.passed {
            if let Some(catalog_path) = &self.config.catalog_path {
                match run_tier2(skill_dir, catalog_path).await {
                    Ok(tier2_result) => {
                        result.tier2 = Some(tier2_result);
                    }
                    Err(e) => {
                        result.error = Some(format!("Tier 2 evaluation failed: {}", e));
                    }
                }
            }
        }

        // Run Tier 3 (if tier >= 3)
        if self.config.tier >= 3 && result.passed {
            if let Some(mcp_path) = &self.config.mcp_servers_path {
                match run_tier3(skill_dir, Some(mcp_path.as_path())).await {
                    Ok(tier3_result) => {
                        result.tier3 = Some(tier3_result);
                    }
                    Err(e) => {
                        result.error = Some(format!("Tier 3 evaluation failed: {}", e));
                    }
                }
            }
        }

        Ok(result)
    }

    /// Discover skill directories in the skills directory
    async fn discover_skills(&self) -> SkillEvaluatorResult<Vec<PathBuf>> {
        let mut skills = Vec::new();

        if !self.config.skills_dir.exists() {
            return Ok(skills);
        }

        let entries =
            std::fs::read_dir(&self.config.skills_dir).map_err(SkillEvaluatorError::Io)?;

        for entry in entries {
            let entry = entry.map_err(SkillEvaluatorError::Io)?;
            let path = entry.path();
            if path.is_dir() && path.join("SKILL.md").exists() {
                skills.push(path);
            }
        }

        Ok(skills)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tier1_quality_threshold() {
        assert_eq!(TIER1_QUALITY_THRESHOLD, 70);
    }

    #[test]
    fn default_config() {
        let config = SkillEvaluatorConfig::default();
        assert_eq!(config.tier, 1);
        assert_eq!(config.version, SKILL_EVALUATOR_VERSION);
    }

    #[test]
    fn skill_evaluator_creation() {
        let evaluator = SkillEvaluator::default();
        assert_eq!(evaluator.config().tier, 1);
    }
}
