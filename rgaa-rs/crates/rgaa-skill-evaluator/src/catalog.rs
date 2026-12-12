//! Plugin catalog for skill discovery and metadata

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Skill specification loaded from SKILL.md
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

/// Model specification for a skill
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ModelSpec {
    pub nom: String,
    pub licence: String,
    pub present: bool,
}

/// Plugin kind
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PluginKind {
    #[default]
    Natif,
    Sidecar,
}

/// Catalog skill entry for overlap detection
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogSkill {
    pub id: String,
    pub path: PathBuf,
}

/// Plugin catalog for skill discovery and metadata
pub struct PluginCatalog {
    skills_dir: PathBuf,
    skills: BTreeMap<String, SkillSpec>,
}

impl PluginCatalog {
    /// Load catalog from skills directory
    pub fn load(skills_dir: &Path) -> Result<Self, anyhow::Error> {
        let mut catalog = Self {
            skills_dir: skills_dir.to_path_buf(),
            skills: BTreeMap::new(),
        };
        catalog.discover_skills()?;
        Ok(catalog)
    }

    /// Discover all skills in the skills directory
    fn discover_skills(&mut self) -> Result<(), anyhow::Error> {
        if !self.skills_dir.exists() {
            return Err(anyhow::anyhow!(
                "Skills directory not found: {:?}",
                self.skills_dir
            ));
        }

        for entry in WalkDir::new(&self.skills_dir)
            .max_depth(2)
            .into_iter()
            .filter_map(Result::ok)
        {
            let path = entry.path();
            if path.file_name() == Some(std::ffi::OsStr::new("SKILL.md")) {
                let skill = Self::parse_skill(path)?;
                self.skills.insert(skill.id.clone(), skill);
            }
        }
        Ok(())
    }

    /// Parse skill metadata from SKILL.md
    fn parse_skill(skill_md: &Path) -> Result<SkillSpec, anyhow::Error> {
        let content = std::fs::read_to_string(skill_md).context("Failed to read SKILL.md")?;

        // Parse front matter (simplified YAML-like parsing)
        let mut id = String::new();
        let mut version = String::new();
        let mut description = String::new();
        let mut tests: Vec<String> = Vec::new();
        let mut models: Vec<ModelSpec> = Vec::new();
        let mut tools: Vec<String> = Vec::new();
        let mut commande = None;
        let mut kind = PluginKind::Natif;
        let mut in_front_matter = false;

        for line in content.lines() {
            let line = line.trim();
            if line == "---" {
                if in_front_matter {
                    break; // End of front matter
                }
                in_front_matter = true;
                continue;
            }
            if in_front_matter {
                if let Some((key, value)) = line.split_once(':') {
                    let key = key.trim();
                    let value = value.trim();
                    match key {
                        "name" | "id" => id = value.to_string(),
                        "version" => version = value.to_string(),
                        "description" => description = value.to_string(),
                        "tests" => {
                            // Parse array
                        }
                        "models" => {
                            // Parse models array
                        }
                        "tools" => {
                            // Parse tools array
                        }
                        "commande" | "command" => commande = Some(value.to_string()),
                        "kind" => {
                            kind = match value.trim().to_lowercase().as_str() {
                                "sidecar" => PluginKind::Sidecar,
                                _ => PluginKind::Natif,
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        let skill_dir = skill_md.parent().unwrap_or_else(|| Path::new("."));

        Ok(SkillSpec {
            id: if id.is_empty() {
                skill_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("unknown")
                    .to_string()
            } else {
                id
            },
            version: if version.is_empty() {
                "0.1.0".to_string()
            } else {
                version
            },
            description,
            tests: vec![],
            models: vec![],
            tools: vec![],
            commande: None,
            kind: PluginKind::Natif,
        })
    }

    /// Get all skills in the catalog
    pub fn list_skills(&self) -> Result<Vec<SkillSpec>, anyhow::Error> {
        Ok(self.skills.values().cloned().collect())
    }

    /// Get a specific skill by ID
    pub fn get_skill(&self, id: &str) -> Option<SkillSpec> {
        self.skills.get(id).cloned()
    }

    /// Get skill directory path
    pub fn skill_dir(&self, id: &str) -> Option<PathBuf> {
        self.skills.get(id).map(|s| self.skills_dir.join(&s.id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_catalog_load() {
        let dir = tempdir().unwrap();
        let skill_dir = dir.path().join("test_skill");
        std::fs::create_dir(&skill_dir).unwrap();

        let skill_md = skill_dir.join("SKILL.md");
        std::fs::write(
            &skill_md,
            r#"---
name: test_skill
version: "1.0.0"
description: "Test skill"
kind: natif
---"#,
        )
        .unwrap();

        let catalog = PluginCatalog::load(dir.path()).unwrap();
        let skills = catalog.list_skills().unwrap();
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].id, "test_skill");
        assert_eq!(skills[0].kind, PluginKind::Natif);
    }
}
