use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use rgaa_core::AuditResult;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GetAuditInput {
    pub audit_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ListAuditsInput {
    #[serde(default = "default_audit_page_size")]
    pub limit: usize,
    #[serde(default)]
    pub offset: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AuditSummaryDto {
    pub id: String,
    pub url: String,
    pub taux_global: f64,
    pub etat_conformite: String,
    #[schemars(with = "String")]
    pub created_at: chrono::DateTime<chrono::Utc>,
}

impl From<rgaa_local_store::AuditSummary> for AuditSummaryDto {
    fn from(summary: rgaa_local_store::AuditSummary) -> Self {
        Self {
            id: summary.id,
            url: summary.url,
            taux_global: summary.taux_global,
            etat_conformite: summary.etat_conformite,
            created_at: summary.created_at,
        }
    }
}

fn default_audit_page_size() -> usize {
    50
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AuditResultDto {
    pub audit_id: String,
    pub url: String,
    pub taux_global: f64,
    pub etat_conformite: String,
    pub passed: usize,
    pub failed: usize,
    pub na: usize,
    pub duration_ms: u64,
}

impl From<AuditResult> for AuditResultDto {
    fn from(result: AuditResult) -> Self {
        Self {
            audit_id: result.audit_id,
            url: result.url,
            taux_global: result.taux_global,
            etat_conformite: result.etat_conformite,
            passed: result.passed,
            failed: result.failed,
            na: result.na,
            duration_ms: result.duration_ms,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GuidedStepDto {
    Navigate { url: String },
    AccessibilityTree,
    PressKey { key: String },
    ClickRef { reference: String },
    FillRef { reference: String, value: String },
    Screenshot,
    AssertState { expected: serde_json::Value },
}

impl From<GuidedStepDto> for rgaa_obscura::GuidedStep {
    fn from(step: GuidedStepDto) -> Self {
        match step {
            GuidedStepDto::Navigate { url } => Self::Navigate { url },
            GuidedStepDto::AccessibilityTree => Self::AccessibilityTree,
            GuidedStepDto::PressKey { key } => Self::PressKey { key },
            GuidedStepDto::ClickRef { reference } => Self::ClickRef { reference },
            GuidedStepDto::FillRef { reference, value } => Self::FillRef { reference, value },
            GuidedStepDto::Screenshot => Self::Screenshot,
            GuidedStepDto::AssertState { expected } => Self::AssertState { expected },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GuidedTestInput {
    pub id: String,
    pub version: u32,
    #[serde(default)]
    pub preconditions: Vec<String>,
    pub steps: Vec<GuidedStepDto>,
    #[serde(default)]
    pub criterion_mapping: Vec<String>,
    #[serde(default)]
    pub evidence_requirements: Vec<String>,
}

impl From<GuidedTestInput> for rgaa_obscura::GuidedTest {
    fn from(test: GuidedTestInput) -> Self {
        Self {
            id: test.id,
            version: test.version,
            preconditions: test.preconditions,
            steps: test.steps.into_iter().map(Into::into).collect(),
            criterion_mapping: test.criterion_mapping,
            evidence_requirements: test.evidence_requirements,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TerminationReasonDto {
    Completed,
    MissingReference,
    AssertionFailed,
    KeyboardTrap,
    Timeout,
    NavigationError,
    ExecutionError,
    InvalidOrdering,
}

impl From<rgaa_obscura::TerminationReason> for TerminationReasonDto {
    fn from(reason: rgaa_obscura::TerminationReason) -> Self {
        match reason {
            rgaa_obscura::TerminationReason::Completed => Self::Completed,
            rgaa_obscura::TerminationReason::MissingReference => Self::MissingReference,
            rgaa_obscura::TerminationReason::AssertionFailed => Self::AssertionFailed,
            rgaa_obscura::TerminationReason::KeyboardTrap => Self::KeyboardTrap,
            rgaa_obscura::TerminationReason::Timeout => Self::Timeout,
            rgaa_obscura::TerminationReason::NavigationError => Self::NavigationError,
            rgaa_obscura::TerminationReason::ExecutionError => Self::ExecutionError,
            rgaa_obscura::TerminationReason::InvalidOrdering => Self::InvalidOrdering,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct GuidedEvidenceDto {
    pub kind: String,
    pub path: String,
    pub sha256: String,
}

impl From<rgaa_obscura::EvidenceRef> for GuidedEvidenceDto {
    fn from(evidence: rgaa_obscura::EvidenceRef) -> Self {
        Self {
            kind: evidence.kind,
            path: evidence.path,
            sha256: evidence.sha256,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct GuidedTestResponse {
    pub issues: Vec<String>,
    pub unanalyzed_elements: Vec<String>,
    pub terminated_reason: TerminationReasonDto,
    pub completed_steps: usize,
    pub evidence: Vec<GuidedEvidenceDto>,
    pub manual_review_required: bool,
}

impl From<rgaa_obscura::GuidedRunResult> for GuidedTestResponse {
    fn from(result: rgaa_obscura::GuidedRunResult) -> Self {
        Self {
            issues: result.issues,
            unanalyzed_elements: result.unanalyzed_elements,
            terminated_reason: result.terminated_reason.into(),
            completed_steps: result.completed_steps,
            evidence: result.evidence.into_iter().map(Into::into).collect(),
            manual_review_required: result.manual_review_required,
        }
    }
}

/// Public IGT status exposed by the MCP transport.
///
/// This enum is `#[non_exhaustive]`: downstream exhaustive matches need a
/// wildcard arm. `NotExecutable` is a new variant, so this is a breaking Rust
/// API change recorded as version 0.2.0 in `SPEC.md`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum IgtStatus {
    Complete,
    Incomplete,
    /// Focus did not move after Tab, so the keyboard test could not run.
    NotExecutable,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct IgtIssueDto {
    pub rule: String,
    pub element: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct IgtElementDto {
    pub role: String,
    pub name: String,
    pub value: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct IgtResultDto {
    pub status: IgtStatus,
    pub issues: Vec<IgtIssueDto>,
    pub igt_elements: Vec<IgtElementDto>,
    pub terminated_reason: Option<TerminationReasonDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct IgtResultsDto {
    pub keyboard: IgtResultDto,
}

impl From<rgaa_obscura::IgtResult> for IgtResultDto {
    fn from(result: rgaa_obscura::IgtResult) -> Self {
        let status = match result.status.as_str() {
            "complete" => IgtStatus::Complete,
            "not_executable" => IgtStatus::NotExecutable,
            "incomplete" => IgtStatus::Incomplete,
            _ => IgtStatus::Incomplete,
        };

        Self::from_status(result, status)
    }
}

impl IgtResultDto {
    fn from_status(result: rgaa_obscura::IgtResult, status: IgtStatus) -> Self {
        Self {
            status,
            issues: result
                .issues
                .into_iter()
                .map(|i| IgtIssueDto {
                    rule: i.rule,
                    element: i.element,
                    description: i.description,
                })
                .collect(),
            igt_elements: result
                .igt_elements
                .into_iter()
                .map(|e| IgtElementDto {
                    role: e.role,
                    name: e.name,
                    value: e.value,
                    description: e.description,
                })
                .collect(),
            terminated_reason: result.terminated_reason.map(Into::into),
        }
    }

    /// Converts an Obscura keyboard result while validating its public status.
    ///
    /// # Errors
    /// Returns `RgaaError::InvalidStatus` when the result contains an unknown status.
    #[must_use = "handle unknown IGT statuses before using the DTO"]
    pub fn try_from_result(result: rgaa_obscura::IgtResult) -> rgaa_core::Result<Self> {
        let status = match result.status.as_str() {
            "complete" => IgtStatus::Complete,
            "incomplete" => IgtStatus::Incomplete,
            "not_executable" => IgtStatus::NotExecutable,
            unknown => {
                return Err(rgaa_core::RgaaError::InvalidStatus(format!(
                    "unknown IGT status: {unknown}"
                )))
            }
        };
        Ok(Self::from_status(result, status))
    }
}

impl From<rgaa_obscura::IgtResults> for IgtResultsDto {
    fn from(results: rgaa_obscura::IgtResults) -> Self {
        Self {
            keyboard: results.keyboard.into(),
        }
    }
}

impl IgtResultsDto {
    pub(crate) fn from_legacy(results: rgaa_obscura::IgtResults) -> Self {
        results.into()
    }

    /// Converts an Obscura IGT result while validating each public status.
    ///
    /// # Errors
    /// Returns `RgaaError::InvalidStatus` when any result contains an unknown status.
    #[must_use = "handle unknown IGT statuses before using the DTO"]
    pub fn try_from_results(results: rgaa_obscura::IgtResults) -> rgaa_core::Result<Self> {
        Ok(Self {
            keyboard: IgtResultDto::try_from_result(results.keyboard)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_executable_status_survives_mcp_conversion() {
        let result = IgtResultDto::try_from_result(rgaa_obscura::IgtResult {
            status: "not_executable".into(),
            issues: vec![],
            igt_elements: vec![],
            terminated_reason: None,
        })
        .unwrap();
        assert_eq!(
            serde_json::to_value(result).unwrap()["status"],
            "not_executable"
        );
    }

    #[test]
    fn unknown_status_is_rejected_during_mcp_conversion() {
        let result = IgtResultDto::try_from_result(rgaa_obscura::IgtResult {
            status: "future_status".into(),
            issues: vec![],
            igt_elements: vec![],
            terminated_reason: None,
        });

        assert!(matches!(
            result.unwrap_err(),
            rgaa_core::RgaaError::InvalidStatus(message) if message == "unknown IGT status: future_status"
        ));
    }

    #[test]
    fn historical_from_conversions_remain_available() {
        let result = rgaa_obscura::IgtResult {
            status: "future_status".into(),
            issues: vec![],
            igt_elements: vec![],
            terminated_reason: None,
        };
        let dto: IgtResultDto = result.into();
        assert_eq!(dto.status, IgtStatus::Incomplete);
    }
}
