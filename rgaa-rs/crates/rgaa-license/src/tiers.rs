use std::fmt;

use serde::{Deserialize, Serialize};

/// Commercial tier carried by a licence. An installation without a licence
/// runs as [`Tier::Free`].
///
/// Deserialisation is strict: an unknown tier name in a token is rejected
/// rather than guessed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Free,
    Professional,
    Team,
}

/// A gated capability. Every route, MCP tool and CLI command that is not
/// exempt maps to exactly one of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    StaticLint,
    FullAudit,
    Remediation,
    Igt,
    Batch,
    /// Auto Research (D16) : activation du domaine `seo`, jamais vendue au
    /// palier gratuit (D12).
    Research,
    // One per domain plugin (PRD Holo Compte, S-5 / F-DIST-4). The names are
    // shared with the MCP tool groups: `Feature::from_group`.
    A11y,
    Deliv,
    Secu,
    Obso,
    Ia,
    MoteursIa,
    Traceurs,
    Perf,
    Design,
    Video,
    Depot,
    /// The Compte plugin (portfolio, client accounts): not part of the Free tier (O-6).
    Compte,
    /// Auto Research (D16) : activation du domaine `seo`, jamais vendue au
    /// palier gratuit (D12).
    Research,
}

impl Feature {
    pub const ALL: [Feature; 18] = [
        Feature::StaticLint,
        Feature::FullAudit,
        Feature::Remediation,
        Feature::Igt,
        Feature::Batch,
        Feature::Research,
        Feature::A11y,
        Feature::Deliv,
        Feature::Secu,
        Feature::Obso,
        Feature::Ia,
        Feature::MoteursIa,
        Feature::Traceurs,
        Feature::Perf,
        Feature::Design,
        Feature::Video,
        Feature::Depot,
        Feature::Compte,
        Feature::Research,
    ];

    /// The Feature gating an MCP tool group, by group name. `None` for a group
    /// without a Feature: such a group is refused, never admitted by default.
    pub fn from_group(group: &str) -> Option<Feature> {
        match group {
            "a11y" => Some(Feature::A11y),
            "deliv" => Some(Feature::Deliv),
            "secu" => Some(Feature::Secu),
            "obso" => Some(Feature::Obso),
            "ia" => Some(Feature::Ia),
            "moteurs_ia" => Some(Feature::MoteursIa),
            "traceurs" => Some(Feature::Traceurs),
            "perf" => Some(Feature::Perf),
            "design" => Some(Feature::Design),
            "video" => Some(Feature::Video),
            "depot" => Some(Feature::Depot),
            "compte" => Some(Feature::Compte),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Feature::StaticLint => "static_lint",
            Feature::FullAudit => "full_audit",
            Feature::Remediation => "remediation",
            Feature::Igt => "igt",
            Feature::Batch => "batch",
            Feature::Research => "research",
            Feature::A11y => "a11y",
            Feature::Deliv => "deliv",
            Feature::Secu => "secu",
            Feature::Obso => "obso",
            Feature::Ia => "ia",
            Feature::MoteursIa => "moteurs_ia",
            Feature::Traceurs => "traceurs",
            Feature::Perf => "perf",
            Feature::Design => "design",
            Feature::Video => "video",
            Feature::Depot => "depot",
            Feature::Compte => "compte",
            Feature::Research => "research",
        }
    }

    /// The cheapest tier that includes this feature.
    pub fn minimum_tier(self) -> Tier {
        match self {
            // O-6: every domain plugin runs locally on the Free tier.
            Feature::StaticLint
            | Feature::A11y
            | Feature::Deliv
            | Feature::Secu
            | Feature::Obso
            | Feature::Ia
            | Feature::MoteursIa
            | Feature::Traceurs
            | Feature::Perf
            | Feature::Design
            | Feature::Video
            | Feature::Depot => Tier::Free,
            Feature::FullAudit
            | Feature::Remediation
            | Feature::Igt
            | Feature::Batch
            | Feature::Research
            | Feature::Compte => Tier::Professional,
        }
    }
}

impl Tier {
    pub const ALL: [Tier; 3] = [Tier::Free, Tier::Professional, Tier::Team];

    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Free => "free",
            Tier::Professional => "professional",
            Tier::Team => "team",
        }
    }

    /// Metered units per UTC day.
    pub fn daily_quota(self) -> u32 {
        match self {
            Tier::Free => 10,
            Tier::Professional => 500,
            Tier::Team => 5000,
        }
    }

    pub fn allows(self, feature: Feature) -> bool {
        self >= feature.minimum_tier()
    }
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Display for Feature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exhaustive tier × feature matrix. Adding a `Feature` or a `Tier`
    /// without a row here fails the length assertion.
    #[test]
    fn tier_feature_matrix() {
        use Feature::*;
        use Tier::*;
        let expected: &[(Tier, Feature, bool)] = &[
            (Free, StaticLint, true),
            (Free, FullAudit, false),
            (Free, Remediation, false),
            (Free, Igt, false),
            (Free, Batch, false),
            (Free, Research, false),
            (Free, A11y, true),
            (Free, Deliv, true),
            (Free, Secu, true),
            (Free, Obso, true),
            (Free, Ia, true),
            (Free, MoteursIa, true),
            (Free, Traceurs, true),
            (Free, Perf, true),
            (Free, Design, true),
            (Free, Video, true),
            (Free, Depot, true),
            (Free, Compte, false),
            (Free, Research, false),
            (Professional, StaticLint, true),
            (Professional, FullAudit, true),
            (Professional, Remediation, true),
            (Professional, Igt, true),
            (Professional, Batch, true),
            (Professional, Research, true),
            (Professional, A11y, true),
            (Professional, Deliv, true),
            (Professional, Secu, true),
            (Professional, Obso, true),
            (Professional, Ia, true),
            (Professional, MoteursIa, true),
            (Professional, Traceurs, true),
            (Professional, Perf, true),
            (Professional, Design, true),
            (Professional, Video, true),
            (Professional, Depot, true),
            (Professional, Compte, true),
            (Professional, Research, true),
            (Team, StaticLint, true),
            (Team, FullAudit, true),
            (Team, Remediation, true),
            (Team, Igt, true),
            (Team, Batch, true),
            (Team, Research, true),
            (Team, A11y, true),
            (Team, Deliv, true),
            (Team, Secu, true),
            (Team, Obso, true),
            (Team, Ia, true),
            (Team, MoteursIa, true),
            (Team, Traceurs, true),
            (Team, Perf, true),
            (Team, Design, true),
            (Team, Video, true),
            (Team, Depot, true),
            (Team, Compte, true),
            (Team, Research, true),
        ];
        assert_eq!(expected.len(), Tier::ALL.len() * Feature::ALL.len());
        for &(tier, feature, allowed) in expected {
            assert_eq!(tier.allows(feature), allowed, "{tier} × {feature}");
        }
    }

    #[test]
    fn daily_quotas_match_issue_87() {
        assert_eq!(Tier::Free.daily_quota(), 10);
        assert_eq!(Tier::Professional.daily_quota(), 500);
        assert_eq!(Tier::Team.daily_quota(), 5000);
    }

    #[test]
    fn unknown_tier_is_rejected() {
        assert!(serde_json::from_str::<Tier>("\"enterprise\"").is_err());
        assert_eq!(
            serde_json::from_str::<Tier>("\"team\"").ok(),
            Some(Tier::Team)
        );
    }

    #[test]
    fn every_group_name_maps_to_a_feature_and_back() {
        for group in [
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
        ] {
            let feature = Feature::from_group(group).expect(group);
            assert_eq!(feature.as_str(), group);
            assert_eq!(
                serde_json::to_string(&feature).unwrap(),
                format!("\"{group}\"")
            );
        }
        assert_eq!(Feature::from_group("inconnu"), None);
    }

    #[test]
    fn compte_is_refused_on_free_and_domains_are_not() {
        assert!(!Tier::Free.allows(Feature::Compte));
        assert!(Tier::Professional.allows(Feature::Compte));
        assert!(Tier::Free.allows(Feature::Deliv));
    }
}
