//! Groupes de domaines exposés par le moteur MCP.

use std::sync::Arc;

use rgaa_license::LicenseGate;
/// Groupes connus par le moteur. Les noms sont ceux du contrat MCP.
pub const GROUPS: &[&str] = &[
    "a11y",
    "deliv",
    "secu",
    "obso",
    "ia",
    "moteurs_ia",
    "traceurs",
    "perf",
    "design",
    "video",
    "depot",
    "compte",
];

/// Décide si un groupe est installé et couvert par la licence.
pub trait GroupGate: Send + Sync {
    fn enabled(&self, group: &str) -> bool;
}

/// Groupe dont l'accès suit la licence installée.
pub struct LicenseGroups {
    license: Arc<LicenseGate>,
}

impl LicenseGroups {
    pub fn new(license: Arc<LicenseGate>) -> Self {
        Self { license }
    }
}

impl GroupGate for LicenseGroups {
    fn enabled(&self, group: &str) -> bool {
        self.license.is_group_enabled(group)
    }
}

/// Implémentation de test et de compatibilité : tous les groupes sont actifs.
#[derive(Debug, Default)]
pub struct AllGroups;

impl GroupGate for AllGroups {
    fn enabled(&self, _group: &str) -> bool {
        true
    }
}

/// Vérifie qu'un nom MCP appartient au groupe indiqué.
pub fn group_of_tool(name: &str) -> Option<&str> {
    if let Some((group, _)) = name.split_once('.') {
        return GROUPS.contains(&group).then_some(group);
    }
    Some(match name {
        "analyze"
        | "remediate"
        | "igt"
        | "audit_url"
        | "get_audit_result"
        | "list_audits"
        | "list_criteria"
        | "get_test_methodology"
        | "lint_static"
        | "verify_fix"
        | "list_analysis_plugins"
        | "run_analysis_plugin" => "a11y",
        "source_map" => "depot",
        "compte_list"
        | "compte_get"
        | "compte_create"
        | "compte_add_asset"
        | "compte_import"
        | "compte_brief"
        | "compte_proposer_levier"
        | "compte_proposer_recherche"
        | "compte_demander_validation" => "compte",
        _ => return None,
    })
}

/// Returns the dispatch name for a canonical or legacy MCP tool name.
///
/// Qualified names are reduced to their final component only when their
/// group is known; legacy names are returned unchanged.
pub fn dispatch_name(name: &str) -> &str {
    match name.split_once('.') {
        Some((_, dispatch_name)) if group_of_tool(name).is_some() => dispatch_name,
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_and_legacy_names_share_a_group() {
        assert_eq!(group_of_tool("a11y.analyze"), Some("a11y"));
        assert_eq!(group_of_tool("analyze"), Some("a11y"));
        assert_eq!(group_of_tool("depot.source_map"), Some("depot"));
        assert_eq!(group_of_tool("source_map"), Some("depot"));
        assert_eq!(group_of_tool("compte_proposer_recherche"), Some("compte"));
        assert_eq!(group_of_tool("compte_demander_validation"), Some("compte"));
        assert_eq!(group_of_tool("unknown"), None);
        assert_eq!(dispatch_name("a11y.analyze"), "analyze");
        assert_eq!(dispatch_name("analyze"), "analyze");
        assert_eq!(dispatch_name("unknown.analyze"), "unknown.analyze");
    }

    #[test]
    fn all_declared_groups_are_known() {
        assert!(GROUPS
            .iter()
            .all(|group| group_of_tool(&format!("{group}.tool")) == Some(*group)));
    }
}
