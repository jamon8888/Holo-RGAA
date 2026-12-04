//! Approval of a deliverable meant for a client account (PRD F-CTL-3, R10).
//!
//! Same rule as for a patch proposal: the approval is a signature under the
//! reviewer's [`ApprovalKey`], which no agent tool holds. It covers one
//! fingerprint, so any change to the deliverable voids it, and it is never
//! carried to a later pass (V-4).

use crate::proposals::ApprovalKey;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use subtle::ConstantTimeEq;

const DOMAIN: &str = "rgaa-deliverable-v1";

/// Fingerprint of the exact bytes that will be sent.
pub fn deliverable_hash(content: &[u8]) -> String {
    format_digest(&Sha256::digest(content))
}

/// Fingerprint a stream with bounded memory.
///
/// # Errors
///
/// Returns an I/O error if reading the stream fails.
pub fn deliverable_hash_reader(reader: &mut impl Read) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format_digest(&hasher.finalize()))
}

fn format_digest(digest: &[u8]) -> String {
    let encoded: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("{DOMAIN}-{encoded}")
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum DeliverableDecision {
    Approved,
    Refused { reason: String },
}

impl DeliverableDecision {
    fn tag(&self) -> String {
        match self {
            Self::Approved => "approved".to_string(),
            Self::Refused { reason } => format!("refused:{reason}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliverableError {
    /// Empty reviewer account, or a refusal without a reason.
    Invalid,
    /// The reviewer refused it.
    Refused(String),
    /// Unsigned, signed with another key, or signed for other content.
    NotApproved,
    /// The deliverable stream could not be read.
    ReadFailure(String),
}

impl std::fmt::Display for DeliverableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid => {
                f.write_str("a reviewer account and, for a refusal, a reason are required")
            }
            Self::Refused(reason) => write!(f, "refused by the reviewer: {reason}"),
            Self::NotApproved => f.write_str("no valid approval for this exact deliverable"),
            Self::ReadFailure(error) => write!(f, "failed to read deliverable: {error}"),
        }
    }
}

impl std::error::Error for DeliverableError {}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeliverableApproval {
    pub deliverable_id: String,
    pub deliverable_hash: String,
    /// The reviewer's personal account (R5).
    pub reviewer: String,
    pub decision: DeliverableDecision,
    pub signature: String,
}

impl DeliverableApproval {
    /// The reviewer's side: signs a decision on one fingerprint.
    pub fn sign(
        deliverable_id: &str,
        deliverable_hash: &str,
        reviewer: &str,
        decision: DeliverableDecision,
        key: &ApprovalKey,
    ) -> Result<Self, DeliverableError> {
        let reason_missing = matches!(&decision, DeliverableDecision::Refused { reason } if reason.trim().is_empty());
        if deliverable_id.trim().is_empty()
            || deliverable_hash.trim().is_empty()
            || reviewer.trim().is_empty()
            || reason_missing
        {
            return Err(DeliverableError::Invalid);
        }
        let signature =
            Self::signature_for(deliverable_id, deliverable_hash, reviewer, &decision, key);
        Ok(Self {
            deliverable_id: deliverable_id.to_string(),
            deliverable_hash: deliverable_hash.to_string(),
            reviewer: reviewer.to_string(),
            decision,
            signature,
        })
    }

    fn signature_for(
        id: &str,
        hash: &str,
        reviewer: &str,
        decision: &DeliverableDecision,
        key: &ApprovalKey,
    ) -> String {
        key.sign(DOMAIN, &[id, hash, reviewer, &decision.tag()])
    }

    /// The gate before anything leaves for a client account: the approval must
    /// be an approval, signed under `key`, for this deliverable and for `content`,
    /// the exact bytes about to be sent. The fingerprint is computed here, never
    /// taken from the caller: a caller cannot pass the stored hash to get through.
    pub fn ensure_sendable(
        &self,
        deliverable_id: &str,
        content: &[u8],
        key: &ApprovalKey,
    ) -> Result<(), DeliverableError> {
        self.ensure_sendable_hash(deliverable_id, &deliverable_hash(content), key)
    }

    /// Enforces the send gate while hashing a reader without loading it fully into memory.
    ///
    /// # Errors
    ///
    /// Returns [`DeliverableError::NotApproved`] for a missing or mismatched signature, or
    /// [`DeliverableError::ReadFailure`] if the stream cannot be read.
    pub fn ensure_sendable_reader(
        &self,
        deliverable_id: &str,
        content: &mut impl Read,
        key: &ApprovalKey,
    ) -> Result<(), DeliverableError> {
        let actual_hash = deliverable_hash_reader(content)
            .map_err(|error| DeliverableError::ReadFailure(error.to_string()))?;
        self.ensure_sendable_hash(deliverable_id, &actual_hash, key)
    }

    fn ensure_sendable_hash(
        &self,
        deliverable_id: &str,
        actual_hash: &str,
        key: &ApprovalKey,
    ) -> Result<(), DeliverableError> {
        let expected = Self::signature_for(
            &self.deliverable_id,
            &self.deliverable_hash,
            &self.reviewer,
            &self.decision,
            key,
        );
        let signed = bool::from(expected.as_bytes().ct_eq(self.signature.as_bytes()));
        if !signed || self.deliverable_id != deliverable_id || self.deliverable_hash != actual_hash
        {
            return Err(DeliverableError::NotApproved);
        }
        match &self.decision {
            DeliverableDecision::Approved => Ok(()),
            DeliverableDecision::Refused { reason } => {
                Err(DeliverableError::Refused(reason.clone()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(b: u8) -> ApprovalKey {
        ApprovalKey::new(vec![b; 32])
    }

    fn approved(content: &[u8], k: &ApprovalKey) -> DeliverableApproval {
        DeliverableApproval::sign(
            "brief-1",
            &deliverable_hash(content),
            "relectrice",
            DeliverableDecision::Approved,
            k,
        )
        .unwrap()
    }

    #[test]
    fn the_approved_content_is_the_only_content_that_can_be_sent() {
        let k = key(1);
        let a = approved(b"brief v1", &k);
        assert!(a.ensure_sendable("brief-1", b"brief v1", &k).is_ok());
        let mut reader = std::io::Cursor::new(b"brief v1");
        assert_eq!(
            deliverable_hash_reader(&mut reader).unwrap(),
            deliverable_hash(b"brief v1")
        );
        reader.set_position(0);
        assert!(a.ensure_sendable_reader("brief-1", &mut reader, &k).is_ok());
        let mut changed_reader = std::io::Cursor::new(b"brief v2");
        assert_eq!(
            a.ensure_sendable_reader("brief-1", &mut changed_reader, &k),
            Err(DeliverableError::NotApproved)
        );
        // One byte changed: the approval no longer covers what is sent.
        assert_eq!(
            a.ensure_sendable("brief-1", b"brief v2", &k),
            Err(DeliverableError::NotApproved)
        );
        // Another deliverable.
        assert_eq!(
            a.ensure_sendable("brief-2", b"brief v1", &k),
            Err(DeliverableError::NotApproved)
        );
        // The gate hashes the content itself: handing it the stored hash as if it were the
        // content does not get through.
        assert_eq!(
            a.ensure_sendable("brief-1", a.deliverable_hash.as_bytes(), &k),
            Err(DeliverableError::NotApproved)
        );
    }

    #[test]
    fn only_the_key_holder_can_approve() {
        let a = approved(b"brief", &key(1));
        assert_eq!(
            a.ensure_sendable("brief-1", b"brief", &key(2)),
            Err(DeliverableError::NotApproved)
        );
        let mut forged = a.clone();
        forged.signature = "0".repeat(64);
        assert_eq!(
            forged.ensure_sendable("brief-1", b"brief", &key(1)),
            Err(DeliverableError::NotApproved)
        );
        // Swapping the reviewer or the decision breaks the signature.
        let mut other = a.clone();
        other.reviewer = "agent".to_string();
        assert_eq!(
            other.ensure_sendable("brief-1", b"brief", &key(1)),
            Err(DeliverableError::NotApproved)
        );
    }

    #[test]
    fn an_approval_needs_an_id_and_a_hash() {
        let k = key(1);
        let hash = deliverable_hash(b"brief");
        for (id, h) in [
            ("", hash.as_str()),
            (" ", hash.as_str()),
            ("b", ""),
            ("b", " "),
        ] {
            assert_eq!(
                DeliverableApproval::sign(id, h, "r", DeliverableDecision::Approved, &k),
                Err(DeliverableError::Invalid)
            );
        }
    }

    #[test]
    fn a_refusal_blocks_the_send_and_needs_a_reason() {
        let k = key(1);
        let hash = deliverable_hash(b"brief");
        assert_eq!(
            DeliverableApproval::sign(
                "b",
                &hash,
                "r",
                DeliverableDecision::Refused { reason: " ".into() },
                &k
            ),
            Err(DeliverableError::Invalid)
        );
        let refused = DeliverableApproval::sign(
            "b",
            &hash,
            "r",
            DeliverableDecision::Refused {
                reason: "prix hors catalogue".into(),
            },
            &k,
        )
        .unwrap();
        assert_eq!(
            refused.ensure_sendable("b", b"brief", &k),
            Err(DeliverableError::Refused("prix hors catalogue".into()))
        );
    }

    #[test]
    fn a_proposal_token_is_not_a_deliverable_signature() {
        let k = key(1);
        let hash = deliverable_hash(b"brief");
        let token = crate::PatchProposal::token_for("brief-1", &hash, &k);
        let a = DeliverableApproval {
            deliverable_id: "brief-1".into(),
            deliverable_hash: hash,
            reviewer: "r".into(),
            decision: DeliverableDecision::Approved,
            signature: token,
        };
        assert_eq!(
            a.ensure_sendable("brief-1", b"brief", &k),
            Err(DeliverableError::NotApproved)
        );
    }
}
