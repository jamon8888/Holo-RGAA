//! Tier 2: Cross-skill overlap analysis (SkillEvaluator Tier 2).
//!
//! Analyzes overlap between skills in the plugin catalog.

use crate::catalog::{PluginCatalog, SkillSpec};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Tier 2 evaluation result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tier2Result {
    /// Overlapping skills detected
    pub overlaps: Vec<SkillOverlap>,
    /// Whether any critical overlaps found
    pub critical_overlaps: bool,
    /// Total skills in catalog
    pub catalog_size: usize,
}

/// Skill overlap information
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SkillOverlap {
    pub skill_a: String,
    pub skill_b: String,
    pub overlap_type: OverlapType,
    pub severity: OverlapSeverity,
    pub details: String,
}

/// Type of overlap between skills
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum OverlapType {
    /// Both skills define the same test cases
    TestOverlap,
    /// Both skills target the same models
    ModelOverlap,
    /// Both skills use the same tools
    ToolOverlap,
    /// Both skills target the same intent/category
    IntentOverlap,
}

/// Severity of overlap
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum OverlapSeverity {
    /// Minor overlap - informational
    Info,
    /// Moderate overlap - review recommended
    Warning,
    /// Critical overlap - likely duplicate functionality
    Critical,
}

/// Internal overlap calculation result
#[derive(Debug, Clone)]
struct OverlapResult {
    similarity: f32,
    overlap_type: OverlapType,
    severity: OverlapSeverity,
    description: String,
}

/// Run Tier 2 evaluation (catalog overlap analysis)
pub async fn run_tier2(
    skill_dir: &std::path::Path,
    catalog_path: &std::path::Path,
) -> Result<Tier2Result, anyhow::Error> {
    let catalog = PluginCatalog::load(catalog_path)?;
    let all_skills = catalog.list_skills()?;

    // Find the skill being evaluated by matching the skill_dir name
    let skill_id = skill_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown");

    let skill = all_skills
        .iter()
        .find(|s| s.id == skill_id)
        .context("Skill not found in catalog")?;

    let mut overlaps = Vec::new();

    for other_skill in &all_skills {
        if other_skill.id == skill.id {
            continue;
        }

        let overlap = calculate_overlap(skill, other_skill);
        if overlap.similarity >= 0.3 {
            overlaps.push(SkillOverlap {
                skill_a: skill.id.clone(),
                skill_b: other_skill.id.clone(),
                overlap_type: overlap.overlap_type,
                severity: overlap.severity,
                details: overlap.description,
            });
        }
    }

    let critical_overlaps = overlaps
        .iter()
        .any(|o| o.severity == OverlapSeverity::Critical);

    Ok(Tier2Result {
        overlaps,
        critical_overlaps,
        catalog_size: all_skills.len(),
    })
}

/// Calculate overlap between two skills
fn calculate_overlap(skill_a: &SkillSpec, skill_b: &SkillSpec) -> OverlapResult {
    // Test overlap
    let tests_a: HashSet<_> = skill_a.tests.iter().cloned().collect();
    let tests_b: HashSet<_> = skill_b.tests.iter().cloned().collect();
    let test_intersection: Vec<_> = tests_a.intersection(&tests_b).cloned().collect();
    let test_union: Vec<_> = tests_a.union(&tests_b).cloned().collect();

    let test_similarity = if test_union.is_empty() {
        0.0
    } else {
        test_intersection.len() as f32 / test_union.len() as f32
    };

    // Model overlap
    let models_a: HashSet<_> = skill_a.models.iter().map(|m| m.nom.clone()).collect();
    let models_b: HashSet<_> = skill_b.models.iter().map(|m| m.nom.clone()).collect();
    let model_intersection: Vec<_> = models_a.intersection(&models_b).cloned().collect();
    let model_union: Vec<_> = models_a.union(&models_b).cloned().collect();

    let model_similarity = if model_union.is_empty() {
        0.0
    } else {
        model_intersection.len() as f32 / model_union.len() as f32
    };

    // Tool/command overlap
    let tools_a: HashSet<_> = skill_a.tools.iter().cloned().collect();
    let tools_b: HashSet<_> = skill_b.tools.iter().cloned().collect();
    let tool_intersection: Vec<_> = tools_a.intersection(&tools_b).cloned().collect();
    let tool_union: Vec<_> = tools_a.union(&tools_b).cloned().collect();

    let tool_similarity = if tool_union.is_empty() {
        0.0
    } else {
        tool_intersection.len() as f32 / tool_union.len() as f32
    };

    // Determine overall similarity and overlap type
    let max_similarity = test_similarity.max(model_similarity).max(tool_similarity);

    let (overlap_type, similarity) =
        if test_similarity >= model_similarity && test_similarity >= tool_similarity {
            (OverlapType::TestOverlap, test_similarity)
        } else if model_similarity >= tool_similarity {
            (OverlapType::ModelOverlap, model_similarity)
        } else {
            (OverlapType::ToolOverlap, tool_similarity)
        };

    let severity = if similarity >= 0.7 {
        OverlapSeverity::Critical
    } else if similarity >= 0.3 {
        OverlapSeverity::Warning
    } else {
        OverlapSeverity::Info
    };

    let description = match similarity {
        s if s >= 0.7 => format!(
            "High overlap ({:.0}%): {}",
            similarity * 100.0,
            "same tests/models/tools"
        ),
        s if s >= 0.3 => format!(
            "Moderate overlap ({:.0}%): potential confusion",
            similarity * 100.0
        ),
        _ => format!("Minor overlap ({:.0}%)", similarity * 100.0),
    };

    OverlapResult {
        similarity: max_similarity,
        overlap_type,
        severity,
        description,
    }
}
