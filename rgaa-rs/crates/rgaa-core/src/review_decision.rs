//! Human review decisions on several kinds of target (PRD Holo Compte F-CTL-3).
//!
//! [`ReviewEvent`] is bound to an RGAA criterion, names its author as free text and
//! carries no evidence fingerprint. A [`ReviewDecision`] wraps one without changing
//! its shape, so every existing event stays readable ([`ReviewDecision::from_legacy`])
//! and no struct literal in the workspace has to change.
//!
//! This module only holds the data and the carry-forward rule. Nothing here lets an
//! agent produce a decision: signing belongs to the reviewer's key (R7, #573).

use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use subtle::ConstantTimeEq;

use crate::ReviewEvent;

fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// What a decision is about.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReviewTarget {
    /// An RGAA criterion, or one test of it when `test_key` is set.
    RgaaTest {
        criterion_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        test_key: Option<String>,
    },
    /// A non-RGAA control of the catalogue.
    Control { control_id: String },
    /// A deliverable meant for a client account (brief, quote, e-mail, PR).
    Deliverable { deliverable_id: String },
}

/// Impact métier posé par le relecteur sur un contrôle (jamais une proposition du modèle).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BusinessImpact {
    Mineur,
    Majeur,
    Bloquant,
}

/// Clé détenue uniquement par le relecteur authentifié.
#[derive(Clone, PartialEq, Eq)]
pub struct ReviewSigningKey(Vec<u8>);

impl ReviewSigningKey {
    pub fn new(secret: impl Into<Vec<u8>>) -> Self {
        Self(secret.into())
    }
}

impl std::fmt::Debug for ReviewSigningKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReviewSigningKey(..)")
    }
}

/// A reviewer's decision on one target, tied to the evidence it was taken on.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReviewDecision {
    pub target: ReviewTarget,
    /// The reviewer's personal account (R5). `None` on a legacy event, whose `author` is free
    /// text and proves nothing about who reviewed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Fingerprint of the evidence, or of the deliverable, that was reviewed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_digest: Option<String>,
    /// Version of the control or of the reference the decision was taken against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_version: Option<String>,
    /// Signature made with the reviewer's key; absent on legacy events. Not verified by this
    /// type: until the verifier of #573 is wired, a present value proves nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    /// Impact métier, uniquement pour une cible contrôle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub business_impact: Option<BusinessImpact>,
    /// Set when the decision was carried to a later pass: the pass it was first taken on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried_from: Option<String>,
    /// The decision itself; author and date are those of the original review.
    pub event: ReviewEvent,
}

impl ReviewDecision {
    fn signing_payload(&self) -> Vec<u8> {
        serde_json::to_vec(&(
            &self.target,
            &self.account,
            &self.evidence_digest,
            &self.control_version,
            &self.business_impact,
            &self.event,
        ))
        .expect("review decision fields are serializable")
    }

    /// Signs the complete decision with the reviewer's private key.
    pub fn sign(mut self, key: &ReviewSigningKey) -> Self {
        let mut mac = Hmac::<Sha256>::new_from_slice(&key.0).expect("HMAC accepts any key length");
        mac.update(b"rgaa-review-v1\0");
        mac.update(&self.signing_payload());
        self.signature = Some(hex(mac.finalize().into_bytes()));
        self
    }

    /// Verifies the signature before a decision is applied.
    pub fn verify_signature(&self, key: &ReviewSigningKey) -> bool {
        let Some(signature) = &self.signature else {
            return false;
        };
        let mut mac = Hmac::<Sha256>::new_from_slice(&key.0).expect("HMAC accepts any key length");
        mac.update(b"rgaa-review-v1\0");
        mac.update(&self.signing_payload());
        // `sign` stores the MAC hex-encoded: compare the same encoding.
        bool::from(
            hex(mac.finalize().into_bytes())
                .as_bytes()
                .ct_eq(signature.as_bytes()),
        )
    }
    /// Reads an existing event as a decision on an RGAA criterion, with no
    /// fingerprint and no version: it can never be carried forward.
    pub fn from_legacy(criterion_id: &str, event: ReviewEvent) -> Self {
        Self {
            target: ReviewTarget::RgaaTest {
                criterion_id: criterion_id.to_string(),
                test_key: None,
            },
            account: None,
            evidence_digest: None,
            control_version: None,
            signature: None,
            business_impact: None,
            carried_from: None,
            event,
        }
    }

    /// V-4: the decision still holds on a later pass only when the evidence
    /// fingerprint and the control version are both known and unchanged. A
    /// deliverable approval is never carried (an approval is for one fingerprint
    /// and one send), and a legacy event has neither value, so it reopens.
    pub fn carry_forward(&self, evidence_digest: &str, control_version: &str) -> Option<Self> {
        if matches!(self.target, ReviewTarget::Deliverable { .. }) {
            return None;
        }
        if self.evidence_digest.as_deref() != Some(evidence_digest)
            || self.control_version.as_deref() != Some(control_version)
        {
            return None;
        }
        let mut carried = self.clone();
        // Keep the first pass: carrying a carried decision must not hide its origin.
        if carried.carried_from.is_none() {
            carried.carried_from = Some(self.event.reviewed_at.clone());
        }
        Some(carried)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CriterionStatus;

    fn event() -> ReviewEvent {
        ReviewEvent {
            status: CriterionStatus::Pass,
            author: "auditrice".to_string(),
            reviewed_at: "2026-10-07T10:00:00Z".to_string(),
            reason: "alternative présente".to_string(),
            evidence: Vec::new(),
        }
    }

    fn decision(target: ReviewTarget) -> ReviewDecision {
        ReviewDecision {
            target,
            account: Some("relectrice@agence.test".to_string()),
            evidence_digest: Some("sha256:aa".to_string()),
            control_version: Some("v1".to_string()),
            signature: None,
            business_impact: None,
            carried_from: None,
            event: event(),
        }
    }

    fn control() -> ReviewTarget {
        ReviewTarget::Control {
            control_id: "ctl-1".to_string(),
        }
    }

    #[test]
    fn unchanged_evidence_and_version_carry_with_original_author_and_date() {
        let carried = decision(control())
            .carry_forward("sha256:aa", "v1")
            .expect("carried");
        assert_eq!(carried.event.author, "auditrice");
        assert_eq!(
            carried.carried_from.as_deref(),
            Some("2026-10-07T10:00:00Z")
        );
        // Carrying again keeps the first pass.
        let again = carried.carry_forward("sha256:aa", "v1").expect("carried");
        assert_eq!(again.carried_from.as_deref(), Some("2026-10-07T10:00:00Z"));
    }

    #[test]
    fn one_changed_byte_or_a_new_version_reopens_the_review() {
        let d = decision(control());
        assert!(d.carry_forward("sha256:ab", "v1").is_none());
        assert!(d.carry_forward("sha256:aa", "v2").is_none());
    }

    #[test]
    fn a_deliverable_approval_is_never_carried() {
        let d = decision(ReviewTarget::Deliverable {
            deliverable_id: "brief-1".to_string(),
        });
        assert!(d.carry_forward("sha256:aa", "v1").is_none());
    }

    #[test]
    fn a_legacy_event_stays_readable_and_reopens() -> serde_json::Result<()> {
        let json = r#"{"status":"fail","author":"auditrice","reviewed_at":"2026-10-07T10:00:00Z","reason":"alternative absente"}"#;
        let legacy: ReviewEvent = serde_json::from_str(json)?;
        let d = ReviewDecision::from_legacy("1.1", legacy.clone());
        assert_eq!(d.event, legacy);
        assert!(matches!(d.target, ReviewTarget::RgaaTest { .. }));
        assert!(d.carry_forward("sha256:aa", "v1").is_none());
        // A free-text author is not a verified account.
        assert_eq!(d.account, None);
        let back: ReviewDecision = serde_json::from_str(&serde_json::to_string(&d)?)?;
        assert_eq!(back, d);
        Ok(())
    }

    #[test]
    fn signature_requires_the_reviewer_key_and_detects_tampering() {
        let key = ReviewSigningKey::new(b"reviewer-secret".to_vec());
        let signed = decision(control()).sign(&key);
        assert!(signed.verify_signature(&key));
        assert!(!signed.verify_signature(&ReviewSigningKey::new(b"other".to_vec())));
        let mut changed = signed.clone();
        changed.event.reason.push('x');
        assert!(!changed.verify_signature(&key));
    }
}
