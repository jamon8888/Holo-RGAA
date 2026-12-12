use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::{
    AuditResult, AuditType, CheckpointResult, CrawlConfig, CriterionResult, CriterionStatus,
    Finding, NonConformity, PageError, RgaaError, UserImpact, Violation,
};

pub const CURRENT_SCHEMA_VERSION: &str = "1.0";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AuditConfig {
    pub max_pages: usize,
    pub max_depth: u32,
    pub respect_robots: bool,
    pub sample_mode: bool,
    /// Scope carried into reports; absent on older bundles means full audit.
    #[serde(default)]
    pub audit_type: AuditType,
}

impl Default for AuditConfig {
    fn default() -> Self {
        Self {
            max_pages: 50,
            max_depth: 5,
            respect_robots: true,
            sample_mode: false,
            audit_type: AuditType::Complet,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PageAudit {
    pub page_id: String,
    pub url: String,
    pub title: Option<String>,
    pub criteria: Vec<CriterionResult>,
    pub findings: Vec<Finding>,
    pub errors: Vec<PageError>,
    pub completed: bool,
    pub duration_ms: u64,
}

/// Verdict déterministe d'un contrôle métier qualifié (par ex. `deliv.spf`).
/// Le champ est optionnel dans les bundles afin de conserver la compatibilité
/// avec les passages produits avant l'introduction des contrôles.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ControlResult {
    pub id: String,
    pub status: CriterionStatus,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub details: Option<String>,
    /// Evidence citations carried with the deterministic control verdict.
    /// Defaults to empty for bundles written before F-REF-1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub citations: Vec<crate::Citation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct AuditSummary {
    pub total_pages: usize,
    pub completed_pages: usize,
    pub total_findings: usize,
    pub passed: usize,
    pub failed: usize,
    pub needs_review: usize,
    /// Defaults to 0 on deserialize so bundles persisted before this field
    /// existed (still schema version 1.0) load without a missing-field error.
    #[serde(default)]
    pub na: usize,
    pub errors: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AuditBundle {
    pub schema_version: String,
    pub audit_id: String,
    pub url: String,
    /// Whether automatic verdict coverage passed its completion gate.
    /// `None` means the source bundle predates this field or did not report it.
    #[serde(default)]
    pub audit_complete: Option<bool>,
    /// Browser that actually ran the audit (e.g. `Obscura`, `Chrome via Claude
    /// for Chrome`). The declaration uses it to name the audit environment
    /// without a human having to declare it. `None` on bundles that predate
    /// this field.
    #[serde(default)]
    pub navigateur_audit: Option<String>,
    pub config: AuditConfig,
    pub pages: Vec<PageAudit>,
    /// Site-level criteria (RGAA 12.1-12.5), decided once for the whole site (#269).
    /// Defaults to empty so bundles persisted before this field existed still load.
    #[serde(default)]
    pub site_criteria: Vec<CriterionResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub controls: Vec<ControlResult>,
    pub findings: Vec<Finding>,
    /// Non-conformités, several per criterion and per page (Ara
    /// `NotCompliantItem`). Empty on bundles that predate the field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub non_conformities: Vec<NonConformity>,
    pub checkpoints: Vec<CheckpointResult>,
    pub summary: AuditSummary,
}

impl AuditBundle {
    pub fn new(audit_id: impl Into<String>, url: impl Into<String>, config: AuditConfig) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION.to_owned(),
            audit_id: audit_id.into(),
            url: url.into(),
            audit_complete: None,
            navigateur_audit: None,
            config,
            pages: Vec::new(),
            site_criteria: Vec::new(),
            controls: Vec::new(),
            findings: Vec::new(),
            non_conformities: Vec::new(),
            checkpoints: Vec::new(),
            summary: AuditSummary::default(),
        }
    }

    /// Looks up a non-conformity by its stable identifier.
    #[must_use]
    pub fn non_conformity(&self, id: &str) -> Option<&NonConformity> {
        self.non_conformities.iter().find(|item| item.id == id)
    }

    /// Records a machine impact proposal on a non-conformity. The value stays
    /// a proposition and never becomes an authoritative impact (R3).
    ///
    /// # Errors
    /// Returns [`RgaaError::NonConformityNotFound`] when `id` is unknown.
    pub fn propose_impact(&mut self, id: &str, impact: UserImpact) -> Result<(), RgaaError> {
        let item = self
            .non_conformities
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or_else(|| RgaaError::NonConformityNotFound(id.to_owned()))?;
        item.set_proposed_impact(impact);
        Ok(())
    }

    /// Records a human decision setting the impact and quick-win flag of one
    /// non-conformity (R5). Only a caller holding a reviewer identity can do
    /// this; no machine tool writes these fields.
    ///
    /// # Errors
    /// Returns [`RgaaError::NonConformityNotFound`] when `id` is unknown, or
    /// [`RgaaError::MissingField`] when the author or timestamp is empty.
    pub fn record_impact_review(
        &mut self,
        id: &str,
        impact: UserImpact,
        quick_win: bool,
        author: &str,
        reviewed_at: &str,
    ) -> Result<(), RgaaError> {
        let item = self
            .non_conformities
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or_else(|| RgaaError::NonConformityNotFound(id.to_owned()))?;
        item.record_review(impact, quick_win, author, reviewed_at)
    }

    /// Records the browser that ran the audit, so the declaration can name
    /// the audit environment automatically.
    #[must_use]
    pub fn avec_navigateur_audit(mut self, navigateur: impl Into<String>) -> Self {
        self.navigateur_audit = Some(navigateur.into());
        self
    }

    /// Validates identifiers, statuses, finding uniqueness, and evidence completeness.
    pub fn validate(&self) -> Result<(), RgaaError> {
        if self.audit_id.trim().is_empty() {
            return Err(RgaaError::MissingId("audit_id".into()));
        }
        if self.url.trim().is_empty() {
            return Err(RgaaError::MissingId("url".into()));
        }
        if self.schema_version.trim().is_empty() {
            return Err(RgaaError::MissingId("schema_version".into()));
        }
        if self.schema_version != CURRENT_SCHEMA_VERSION {
            return Err(RgaaError::UnsupportedSchemaVersion(
                self.schema_version.clone(),
            ));
        }

        for page in &self.pages {
            if page.page_id.trim().is_empty() {
                return Err(RgaaError::MissingId("page_id".into()));
            }
            if page.url.trim().is_empty() {
                return Err(RgaaError::MissingId("page.url".into()));
            }
            for criterion in &page.criteria {
                if criterion.criterion_id.trim().is_empty() {
                    return Err(RgaaError::MissingId("criterion_id".into()));
                }
                validate_status(&criterion.status)?;
            }
        }

        let mut finding_ids: HashSet<String> = HashSet::with_capacity(
            self.findings.len()
                + self
                    .pages
                    .iter()
                    .map(|page| page.findings.len())
                    .sum::<usize>(),
        );
        for finding in &self.findings {
            validate_finding(finding, &mut finding_ids)?;
        }
        for page in &self.pages {
            for finding in &page.findings {
                validate_finding(finding, &mut finding_ids)?;
            }
        }

        for checkpoint in &self.checkpoints {
            if checkpoint.checkpoint_id.trim().is_empty() {
                return Err(RgaaError::MissingId("checkpoint_id".into()));
            }
            if checkpoint.criterion_id.trim().is_empty() {
                return Err(RgaaError::MissingId("criterion_id".into()));
            }
            validate_status(&checkpoint.status)?;
            if checkpoint.status == CriterionStatus::Pass
                && (checkpoint.evidence.is_empty()
                    || checkpoint.evidence.iter().any(|evidence| {
                        evidence.kind.trim().is_empty() || evidence.hash.trim().is_empty()
                    }))
            {
                return Err(RgaaError::IncompleteEvidence(
                    checkpoint.checkpoint_id.clone(),
                ));
            }
        }

        Ok(())
    }
}

fn validate_status(status: &CriterionStatus) -> Result<(), RgaaError> {
    match status {
        CriterionStatus::Pass
        | CriterionStatus::Fail
        | CriterionStatus::NotApplicable
        | CriterionStatus::Error
        | CriterionStatus::NeedsReview
        | CriterionStatus::NotTested => Ok(()),
    }
}

fn validate_finding(finding: &Finding, finding_ids: &mut HashSet<String>) -> Result<(), RgaaError> {
    if finding.id.trim().is_empty() {
        return Err(RgaaError::MissingId("finding.id".into()));
    }
    if !finding_ids.insert(finding.id.clone()) {
        return Err(RgaaError::DuplicateFindingId(finding.id.clone()));
    }
    for field in [
        ("finding.rule", finding.rule.as_str()),
        ("finding.url", finding.url.as_str()),
        ("finding.target", finding.target.as_str()),
    ] {
        if field.1.trim().is_empty() {
            return Err(RgaaError::MissingField(field.0.into()));
        }
    }
    validate_status(&finding.status)
}

impl From<&CrawlConfig> for AuditConfig {
    fn from(crawl: &CrawlConfig) -> Self {
        Self {
            max_pages: crawl.max_pages,
            max_depth: crawl.max_depth,
            respect_robots: crawl.respect_robots,
            sample_mode: crawl.sample_mode,
            audit_type: crawl.audit_type,
        }
    }
}

impl TryFrom<AuditResult> for AuditBundle {
    type Error = RgaaError;

    fn try_from(result: AuditResult) -> Result<Self, Self::Error> {
        let mut findings = Vec::new();
        let mut page_audits = Vec::with_capacity(result.pages.len());

        for (page_idx, page) in result.pages.into_iter().enumerate() {
            let page_id = format!("page-{page_idx}");
            let mut page_findings = Vec::new();

            for criterion in &page.criteria {
                for violation in &criterion.violations {
                    let finding = finding_from_violation(
                        violation,
                        criterion,
                        &page.url,
                        &page_id,
                        findings.len() + page_findings.len(),
                    )?;
                    page_findings.push(finding);
                }
            }

            // One copy only: readers chain `bundle.findings` with every
            // `page.findings`, and `validate` rejects the duplicate ids a
            // second copy produced, so `audit report` refused every real audit.
            findings.append(&mut page_findings);

            page_audits.push(PageAudit {
                page_id,
                url: page.url,
                title: page.title,
                criteria: page.criteria,
                findings: Vec::new(),
                errors: Vec::new(),
                completed: true,
                duration_ms: 0,
            });
        }

        let page_count = page_audits.len();
        let total_findings = findings.len();

        let all_criteria: Vec<_> = page_audits
            .iter()
            .flat_map(|p| &p.criteria)
            .filter(|criterion| {
                !result
                    .site_criteria
                    .iter()
                    .any(|site| site.criterion_id == criterion.criterion_id)
            })
            .chain(result.site_criteria.iter())
            .collect();
        let needs_review = all_criteria
            .iter()
            .filter(|c| c.status == CriterionStatus::NeedsReview)
            .count();
        let na = all_criteria
            .iter()
            .filter(|c| c.status == CriterionStatus::NotApplicable)
            .count();
        let errors = all_criteria
            .iter()
            .filter(|c| c.status == CriterionStatus::Error)
            .count();

        Ok(Self {
            schema_version: CURRENT_SCHEMA_VERSION.to_owned(),
            audit_id: result.audit_id,
            url: result.url,
            audit_complete: Some(result.audit_complete),
            navigateur_audit: result.navigateur_audit,
            config: AuditConfig {
                audit_type: result.audit_type,
                ..AuditConfig::default()
            },
            pages: page_audits,
            site_criteria: result.site_criteria,
            controls: Vec::new(),
            findings,
            non_conformities: Vec::new(),
            checkpoints: Vec::new(),
            summary: AuditSummary {
                total_pages: page_count,
                completed_pages: page_count,
                total_findings,
                passed: result.passed,
                failed: result.failed,
                needs_review,
                na,
                errors,
            },
        })
    }
}

fn finding_from_violation(
    violation: &Violation,
    criterion: &CriterionResult,
    page_url: &str,
    page_id: &str,
    index: usize,
) -> Result<Finding, RgaaError> {
    let id = format!("{page_id}-{}-{}", criterion.criterion_id, index);
    let mut finding = Finding::new(id);
    finding.rule = violation.rule_id.clone();
    finding.criterion_id = Some(criterion.criterion_id.parse().map_err(|error| {
        RgaaError::InvalidCriterion(format!("{}: {error}", criterion.criterion_id))
    })?);
    finding.url = page_url.to_string();
    finding.target = format!("[data-rgaa-criterion=\"{}\"]", criterion.criterion_id);
    finding.status = criterion.status.clone();
    finding.severity = Some(violation.impact.clone());
    finding.description = Some(violation.description.clone());
    finding.source = criterion.source.clone();
    Ok(finding)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_round_trips_and_defaults_to_schema_one() {
        let mut bundle =
            AuditBundle::new("audit-1", "https://example.test", AuditConfig::default());
        let mut finding = Finding::new("finding-1");
        finding.criterion_id = Some("1.1.1".parse().unwrap());
        bundle.findings.push(finding);
        let json = serde_json::to_string(&bundle).unwrap();
        let mut legacy_json: serde_json::Value = serde_json::from_str(&json).unwrap();
        legacy_json["findings"][0]["criterion_id"] = serde_json::json!("1.1.1");
        let decoded: AuditBundle = serde_json::from_value(legacy_json.clone()).unwrap();
        assert_eq!(serde_json::to_value(&decoded).unwrap(), legacy_json);

        let mut bundle_without_criterion: serde_json::Value = legacy_json.clone();
        bundle_without_criterion["findings"][0]
            .as_object_mut()
            .unwrap()
            .remove("criterion_id");
        let legacy_bundle: AuditBundle = serde_json::from_value(bundle_without_criterion).unwrap();
        assert_eq!(legacy_bundle.findings[0].criterion_id, None);

        assert_eq!(decoded.schema_version, "1.0");
        assert_eq!(decoded.audit_id, "audit-1");
        assert_eq!(decoded.audit_complete, None);

        legacy_json
            .as_object_mut()
            .unwrap()
            .remove("audit_complete");
        let legacy: AuditBundle = serde_json::from_value(legacy_json).unwrap();
        assert_eq!(legacy.audit_complete, None);
    }

    #[test]
    fn bundle_enregistre_le_navigateur_utilise_et_reste_lisible_sans_lui() {
        let bundle = AuditBundle::new("audit-1", "https://example.test", AuditConfig::default());
        assert_eq!(bundle.navigateur_audit, None);

        let bundle = bundle.avec_navigateur_audit("Obscura");
        let json = serde_json::to_string(&bundle).unwrap();
        let decoded: AuditBundle = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.navigateur_audit.as_deref(), Some("Obscura"));

        let mut legacy: serde_json::Value = serde_json::from_str(&json).unwrap();
        legacy.as_object_mut().unwrap().remove("navigateur_audit");
        let legacy: AuditBundle = serde_json::from_value(legacy).unwrap();
        assert_eq!(legacy.navigateur_audit, None);
    }

    #[test]
    fn unsupported_schema_versions_are_rejected() {
        let mut bundle =
            AuditBundle::new("audit-1", "https://example.test", AuditConfig::default());
        bundle.schema_version = "2.0".into();

        assert!(matches!(
            bundle.validate(),
            Err(RgaaError::UnsupportedSchemaVersion(_))
        ));
    }

    #[test]
    fn duplicate_finding_ids_are_rejected() {
        let mut bundle =
            AuditBundle::new("audit-1", "https://example.test", AuditConfig::default());
        bundle.findings = vec![valid_finding("finding-1"), valid_finding("finding-1")];

        assert!(matches!(
            bundle.validate(),
            Err(RgaaError::DuplicateFindingId(_))
        ));
    }

    #[test]
    fn missing_ids_are_rejected() {
        let bundle = AuditBundle::new("", "https://example.test", AuditConfig::default());

        assert!(matches!(bundle.validate(), Err(RgaaError::MissingId(_))));
    }

    #[test]
    fn duplicate_ids_are_rejected_across_page_and_top_level_findings() {
        let mut bundle =
            AuditBundle::new("audit-1", "https://example.test", AuditConfig::default());
        bundle.findings.push(valid_finding("finding-1"));
        bundle.pages.push(PageAudit {
            page_id: "page-1".into(),
            url: "https://example.test/page".into(),
            title: None,
            criteria: Vec::new(),
            findings: vec![valid_finding("finding-1")],
            errors: Vec::new(),
            completed: true,
            duration_ms: 1,
        });

        assert!(matches!(
            bundle.validate(),
            Err(RgaaError::DuplicateFindingId(_))
        ));
    }

    #[test]
    fn duplicate_ids_are_rejected_between_pages() {
        let mut bundle =
            AuditBundle::new("audit-1", "https://example.test", AuditConfig::default());
        for page_id in ["page-1", "page-2"] {
            bundle.pages.push(PageAudit {
                page_id: page_id.into(),
                url: format!("https://example.test/{page_id}"),
                title: None,
                criteria: Vec::new(),
                findings: vec![valid_finding("finding-1")],
                errors: Vec::new(),
                completed: true,
                duration_ms: 1,
            });
        }

        assert!(matches!(
            bundle.validate(),
            Err(RgaaError::DuplicateFindingId(_))
        ));
    }

    #[test]
    fn findings_require_rule_url_and_target() {
        let mut bundle =
            AuditBundle::new("audit-1", "https://example.test", AuditConfig::default());
        bundle.findings.push(Finding::new("finding-1"));

        assert!(matches!(bundle.validate(), Err(RgaaError::MissingField(_))));
    }

    fn valid_finding(id: &str) -> Finding {
        let mut finding = Finding::new(id);
        finding.rule = "rgaa-1.1".into();
        finding.url = "https://example.test".into();
        finding.target = "#main".into();
        finding
    }

    fn sample_audit_result() -> crate::AuditResult {
        crate::AuditResult {
            audit_id: "audit-1".into(),
            url: "https://example.test".into(),
            navigateur_audit: None,
            pages: vec![crate::PageResult {
                url: "https://example.test".into(),
                title: Some("Home".into()),
                criteria: vec![crate::CriterionResult {
                    criterion_id: "1.1".into(),
                    title: "Test".into(),
                    classification: crate::Classification::Deterministe,
                    status: CriterionStatus::Fail,
                    violations: vec![crate::Violation {
                        rule_id: "image-alt".into(),
                        impact: "critical".into(),
                        description: "Missing alt".into(),
                        nodes_affected: 2,
                        nodes: vec![],
                        targets: vec![],
                    }],
                    confidence: None,
                    raw_confidence: None,
                    justification: None,
                    source: "axe".into(),
                    citations: vec![],
                    considered_sources: vec![],
                    tests: vec![],
                    automated_verdict: None,
                    verdict_basis: Vec::new(),
                    evidence: Vec::new(),
                    confidence_calibration_version: None,
                    review_required: false,
                    review_reason: None,
                    verified_status: None,
                    review_events: Vec::new(),
                }],
                compliance_rate: 0.0,
                crawl_depth: 0,
            }],
            site_criteria: Vec::new(),
            total_criteria: 106,
            passed: 100,
            failed: 5,
            na: 1,
            overall_compliance: 95.0,
            taux_global: 95.0,
            coverage_percent: 100.0,
            automatic_verdict_coverage_percent: 0.0,
            test_evidence_coverage_percent: 0.0,
            verified_compliance_percent: 0.0,
            etat_conformite: "partielle".into(),
            duration_ms: 1000,
            audit_complete: false,
            audit_type: AuditType::Complet,
            domain_observations: Vec::new(),
        }
    }

    #[test]
    fn from_audit_result_populates_bundle() {
        let mut result = sample_audit_result();
        result.navigateur_audit = Some("obscura 0.2.4".into());
        let bundle = AuditBundle::try_from(result).unwrap();

        assert_eq!(bundle.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(bundle.navigateur_audit.as_deref(), Some("obscura 0.2.4"));
        assert_eq!(bundle.audit_id, "audit-1");
        assert_eq!(bundle.pages.len(), 1);
        assert_eq!(bundle.pages[0].criteria.len(), 1);
        assert_eq!(bundle.findings.len(), 1);
        assert_eq!(bundle.findings[0].rule, "image-alt");
        assert_eq!(
            bundle.findings[0].criterion_id.as_ref().map(|id| id.id()),
            Some("1.1")
        );
        assert_eq!(bundle.summary.passed, 100);
        assert_eq!(bundle.summary.failed, 5);
        assert_eq!(bundle.summary.needs_review, 0);
        assert_eq!(bundle.audit_complete, Some(false));
        // Existing page-processing semantics remain independent from verdict coverage.
        assert!(bundle.pages[0].completed);
        assert_eq!(bundle.summary.completed_pages, 1);
    }

    #[test]
    fn invalid_criterion_id_returns_an_error_without_panicking() {
        let mut result = sample_audit_result();
        result.pages[0].criteria[0].criterion_id = "invalid/id".into();

        let error = AuditBundle::try_from(result).unwrap_err();

        assert!(error.to_string().contains("invalid/id"));
    }

    #[test]
    fn from_audit_result_keeps_each_finding_once_and_validates() {
        let mut result = sample_audit_result();
        result.pages.push(result.pages[0].clone());
        let bundle = AuditBundle::try_from(result).unwrap();

        let page_copies: usize = bundle.pages.iter().map(|p| p.findings.len()).sum();
        assert_eq!(page_copies, 0);
        assert_eq!(bundle.findings.len(), 2);
        assert_eq!(bundle.summary.total_findings, 2);
        bundle
            .validate()
            .expect("a converted audit must pass validation");
    }

    #[test]
    fn from_complete_audit_result_preserves_complete_state() {
        let mut result = sample_audit_result();
        result.audit_complete = true;

        let bundle = AuditBundle::try_from(result).unwrap();

        assert_eq!(bundle.audit_complete, Some(true));
        assert!(bundle.pages[0].completed);
        assert_eq!(bundle.summary.completed_pages, 1);
    }

    #[test]
    fn site_criteria_are_counted_once_in_bundle_status_totals() {
        let mut result = sample_audit_result();
        let mut site = result.pages[0].criteria[0].clone();
        site.criterion_id = "12.2".into();
        site.status = CriterionStatus::NeedsReview;
        result.site_criteria.push(site);

        let bundle = AuditBundle::try_from(result).unwrap();

        assert_eq!(bundle.summary.needs_review, 1);
        assert_eq!(bundle.summary.na, 0);
        assert_eq!(bundle.summary.errors, 0);
    }

    #[test]
    fn from_crawl_config_converts_to_audit_config() {
        let crawl = crate::CrawlConfig {
            max_pages: 25,
            max_depth: 3,
            respect_robots: false,
            sample_mode: true,
            audit_type: AuditType::Rapide,
            domains: vec![crate::AuditDomain::A11y],
        };
        let config = AuditConfig::from(&crawl);
        assert_eq!(config.max_pages, 25);
        assert_eq!(config.max_depth, 3);
        assert!(!config.respect_robots);
        assert!(config.sample_mode);
        assert_eq!(config.audit_type, AuditType::Rapide);
    }
}
