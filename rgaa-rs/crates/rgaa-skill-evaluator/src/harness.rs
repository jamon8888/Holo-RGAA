//! SkillEvaluator Harness - orchestrates evaluation harness for skills

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::process::Command as TokioCommand;

/// Configuration for SkillEvaluator runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvaluationConfig {
    /// SkillEvaluator version to use (pinned)
    pub skill_evaluator_version: String,
    /// Path to SkillEvaluator installation or venv
    pub skill_evaluator_path: Option<PathBuf>,
    /// Python interpreter to use
    pub python_path: Option<PathBuf>,
    /// Skill plugins directory to evaluate
    pub skills_dir: PathBuf,
    /// Output directory for evaluation results
    pub output_dir: PathBuf,
    /// Whether to run Tier 1 (static checks)
    pub run_tier1: bool,
    /// Whether to run Tier 2 (catalog overlap)
    pub run_tier2: bool,
    /// Whether to run Tier 3 (sandbox)
    pub run_tier3: bool,
    /// Tier 1 quality threshold (0-100)
    pub tier1_quality_threshold: u8,
    /// Tier 2 overlap threshold
    pub tier2_overlap_threshold: f32,
    /// Tier 3 timeout in seconds
    pub tier3_timeout_secs: u64,
    /// Tier 3 MCP servers configuration
    pub mcp_servers_toml: Option<PathBuf>,
    /// Model provider for Tier 3
    pub model_provider: Option<String>,
    /// Model API key (env var name)
    pub model_api_key_env: Option<String>,
    /// Dry run mode
    pub dry_run: bool,
    /// Fail CI on Tier 1 failures
    pub fail_on_tier1: bool,
    /// Timeout for evaluation in seconds
    pub timeout_seconds: u64,
}

impl Default for EvaluationConfig {
    fn default() -> Self {
        Self {
            skill_evaluator_version: "1.4.0".to_string(),
            skill_evaluator_path: None,
            python_path: Some(PathBuf::from("python3")),
            skills_dir: PathBuf::from("rgaa-rs/plugins/rgaa-consultant/skills"),
            output_dir: PathBuf::from("evals/results"),
            run_tier1: true,
            run_tier2: true,
            run_tier3: false,
            tier1_quality_threshold: 70,
            tier2_overlap_threshold: 0.3,
            tier3_timeout_secs: 300,
            mcp_servers_toml: Some(PathBuf::from("evals/environment/mcp_servers.toml")),
            model_provider: None,
            model_api_key_env: None,
            dry_run: false,
            fail_on_tier1: true,
            timeout_seconds: 300,
        }
    }
}

/// Skill specification for evaluation
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SkillSpec {
    pub id: String,
    pub version: String,
    pub description: String,
    pub tests: Vec<String>,
    pub models: Vec<ModelSpec>,
    pub tools: Vec<String>,
    pub commande: Option<String>,
    pub kind: PluginKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ModelSpec {
    pub nom: String,
    pub licence: String,
    pub present: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PluginKind {
    #[default]
    Natif,
    Sidecar,
}

/// Skill specification loaded from SKILL.md
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillInfo {
    pub id: String,
    pub path: PathBuf,
}

/// Plugin catalog for skill discovery
pub struct PluginCatalog {
    skills_dir: PathBuf,
}

impl PluginCatalog {
    pub fn load(skills_dir: &Path) -> Result<Self, anyhow::Error> {
        Ok(Self {
            skills_dir: skills_dir.to_path_buf(),
        })
    }

    pub fn list_skills(&self) -> Result<Vec<SkillSpec>, anyhow::Error> {
        let mut skills = Vec::new();

        for entry in std::fs::read_dir(&self.skills_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                let skill_md = path.join("SKILL.md");
                if skill_md.exists() {
                    let content = std::fs::read_to_string(&skill_md)?;
                    // Parse front matter (simplified)
                    let id = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("unknown")
                        .to_string();
                    let skill = SkillSpec {
                        id,
                        version: "0.1.0".to_string(),
                        description: "".to_string(),
                        tests: vec![],
                        models: vec![],
                        tools: vec![],
                        commande: None,
                        kind: PluginKind::Natif,
                    };
                    skills.push(skill);
                }
            }
        }

        Ok(skills)
    }

    pub fn get_skill(&self, _skill_id: &str) -> Option<SkillSpec> {
        // Would load from disk
        None
    }
}

/// SkillEvaluator harness for running evaluations
pub struct SkillEvaluatorHarness {
    config: EvaluationConfig,
    python_runner: PythonRunner,
    catalog: PluginCatalog,
}

/// Python runner for executing SkillEvaluator
pub struct PythonRunner {
    python_path: Option<PathBuf>,
}

impl PythonRunner {
    pub fn new(python_path: Option<PathBuf>) -> Result<Self, anyhow::Error> {
        Ok(Self { python_path })
    }

    /// Run SkillEvaluator command
    pub async fn run(&self, args: &[&str]) -> Result<std::process::Output, anyhow::Error> {
        let python = self
            .python_path
            .as_deref()
            .unwrap_or(std::path::Path::new("python3"));
        let output = TokioCommand::new(python)
            .arg("-m")
            .arg("skill_evaluator")
            .args(args)
            .output()
            .await?;
        Ok(output)
    }
}

impl SkillEvaluatorHarness {
    pub fn new(config: EvaluationConfig) -> Result<Self, anyhow::Error> {
        let python_runner = PythonRunner::new(config.python_path.clone())?;
        let catalog = PluginCatalog::load(&config.skills_dir)?;
        Ok(Self {
            config,
            python_runner,
            catalog,
        })
    }

    pub fn config(&self) -> &EvaluationConfig {
        &self.config
    }

    pub fn python_runner(&self) -> &PythonRunner {
        &self.python_runner
    }

    pub fn catalog(&self) -> &PluginCatalog {
        &self.catalog
    }

    /// Run Tier 1 evaluation
    pub async fn run_tier1(&self, skill_dir: &Path) -> Result<crate::Tier1Result, anyhow::Error> {
        crate::tier1::run_tier1(skill_dir).await
    }

    /// Run Tier 2 evaluation
    pub async fn run_tier2(
        &self,
        skill_dir: &Path,
        catalog_path: &Path,
    ) -> Result<crate::Tier2Result, anyhow::Error> {
        crate::tier2::run_tier2(skill_dir, catalog_path).await
    }

    /// Run Tier 3 evaluation
    pub async fn run_tier3(
        &self,
        skill_dir: &Path,
        mcp_path: Option<&Path>,
    ) -> Result<crate::Tier3Result, anyhow::Error> {
        crate::tier3::run_tier3(skill_dir, mcp_path).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_default_config() {
        let config = EvaluationConfig::default();
        assert_eq!(config.skill_evaluator_version, "1.4.0");
        assert!(config.run_tier1);
        assert!(!config.run_tier3);
    }
}
