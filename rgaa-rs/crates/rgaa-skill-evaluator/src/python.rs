//! Python runner for SkillEvaluator integration

use anyhow::{Context, Result};
use std::path::PathBuf;
use tokio::process::Command as TokioCommand;

/// Python runner for executing SkillEvaluator
pub struct PythonRunner {
    python_path: std::path::PathBuf,
}

impl PythonRunner {
    /// Create a new Python runner
    pub async fn new(python_path: Option<std::path::PathBuf>) -> Result<Self, anyhow::Error> {
        let path = python_path.unwrap_or_else(|| std::path::PathBuf::from("python3"));

        // Verify Python is available
        let output = TokioCommand::new(&path)
            .arg("--version")
            .output()
            .await
            .context("Failed to execute python --version")?;

        if !output.status.success() {
            return Err(anyhow::anyhow!(
                "Python not found or failed: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }

        Ok(Self { python_path: path })
    }

    /// Run a Python script with arguments
    pub async fn run_script(&self, script: &str, args: &[&str]) -> Result<String, anyhow::Error> {
        let mut cmd = tokio::process::Command::new(&self.python_path);
        cmd.arg("-c");
        cmd.arg(script);
        cmd.args(args);

        let output = cmd
            .output()
            .await
            .context("Failed to execute Python script")?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow::anyhow!("Python script failed: {}", stderr));
        }

        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    /// Run a Python file with arguments
    pub async fn run_file(
        &self,
        file: &std::path::Path,
        args: &[&str],
    ) -> Result<String, anyhow::Error> {
        let mut cmd = tokio::process::Command::new(&self.python_path);
        cmd.arg(file);
        cmd.args(args);

        let output = cmd
            .output()
            .await
            .context("Failed to execute Python file")?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow::anyhow!("Python file failed: {}", stderr));
        }

        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    /// Run SkillEvaluator CLI with arguments
    pub async fn run_skill_evaluator(&self, args: &[&str]) -> Result<String, anyhow::Error> {
        let mut cmd = tokio::process::Command::new(&self.python_path);
        cmd.arg("-m");
        cmd.arg("skillevaluator");
        cmd.args(args);

        let output = tokio::process::Command::new(&self.python_path)
            .arg("-m")
            .arg("skillevaluator")
            .args(args)
            .output()
            .await
            .context("Failed to run SkillEvaluator")?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow::anyhow!("SkillEvaluator failed: {}", stderr));
        }

        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    /// Check if SkillEvaluator is installed
    pub async fn check_installed(&self) -> Result<bool, anyhow::Error> {
        let output = tokio::process::Command::new(&self.python_path)
            .arg("-c")
            .arg("import skillevaluator; print('OK')")
            .output()
            .await;

        match output {
            Ok(output) => Ok(output.status.success()),
            Err(_) => Ok(false),
        }
    }

    /// Install SkillEvaluator via pip
    pub async fn install_skill_evaluator(
        &self,
        version: Option<&str>,
    ) -> Result<(), anyhow::Error> {
        let version_spec = version.unwrap_or("1.4.0");
        let mut cmd = tokio::process::Command::new(&self.python_path);
        cmd.arg("-m");
        cmd.arg("pip");
        cmd.arg("install");
        cmd.arg(format!("skillevaluator=={}", version_spec));

        let output = cmd
            .output()
            .await
            .context("Failed to install SkillEvaluator")?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow::anyhow!(
                "Failed to install SkillEvaluator: {}",
                stderr
            ));
        }

        Ok(())
    }

    /// Run SkillEvaluator Tier 1 checks
    pub async fn run_tier1(&self, skill_dir: &std::path::Path) -> Result<String, anyhow::Error> {
        let script = r#"
import sys
sys.path.insert(0, '.')
from skillevaluator import Tier1Evaluator

import json
import sys

skill_dir = sys.argv[1]
evaluator = Tier1Evaluator()
result = evaluator.evaluate(skill_dir)
print(json.dumps(result.to_dict()))
"#;

        let output = self
            .run_script(script, &[&skill_dir.to_string_lossy()])
            .await?;
        Ok(output)
    }

    async fn run_tier2(
        &self,
        _catalog_path: &std::path::Path,
        _skill_id: &str,
        _threshold: f32,
    ) -> Result<String, anyhow::Error> {
        let script = r#"
import sys
import json

catalog_path = sys.argv[1]
skill_id = sys.argv[2]
threshold = float(sys.argv[3])

# Load catalog
import toml
with open(catalog_path) as f:
    catalog = toml.load(f)

# Find skill
skill = None
for s in catalog.get('plugins', []):
    if s == skill_id:
        # Found skill
        break

# Compute overlaps
# ... implementation

print(json.dumps({"overlaps": [], "critical_overlaps": False}))
"#;

        Ok(String::new())
    }

    async fn run_tier3(
        &self,
        _skill_dir: &std::path::Path,
        _mcp_servers_toml: Option<&std::path::Path>,
        _timeout_secs: u64,
    ) -> Result<String, anyhow::Error> {
        let output = format!("Tier 3 not yet implemented for Python runner");
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_python_runner_creation() {
        let runner = PythonRunner::new(Some(std::path::PathBuf::from("python3"))).await;
        assert!(runner.is_ok());
    }
}
