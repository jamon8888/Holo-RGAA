//! Webhook de complétion d'un plan Auto Research (#749).
//!
//! Le primitif HMAC vit dans `crate::webhook` ; ici on lie l'`org_id` au corps
//! signé pour qu'une livraison destinée à un tenant ne puisse pas être
//! acceptée par un autre (rejet « horizontal », U-3). Le horodatage est signé
//! et borné par `webhook::verify`, ce qui ferme le rejeu (test dédié).
//!
//! Aucun second tuyau n'est créé : le webhook est poussé par les lots
//! existants de `rgaa-api` (ADR-106), pas par une file dédiée.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::webhook::{verify, SignatureError, SIGNATURE_HEADER};

/// Corps signé d'une complétion de plan. `org_id` est dans le corps signé :
/// le modifier casse la signature, donc un tenant ne peut pas usurper un
/// autre tenant en changeant seulement l'identifiant du plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletionRecherche {
    pub org_id: Uuid,
    pub plan_id: Uuid,
    /// Un des statuts terminaux de `research_plans`.
    pub statut: String,
}

/// Pourquoi une livraison a été refusée.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurCompletion {
    #[error("signature invalide : {0}")]
    Signature(#[from] SignatureError),
    #[error("corps invalide")]
    Corps,
    #[error("livraison horizontale refusée")]
    Horizontal,
}

/// Construit l'en-tête de signature pour un corps sérialisé. `maintenant` est
/// passé explicitement pour rester testable sans horloge.
pub fn signer(secret: &[u8], maintenant: u64, completion: &CompletionRecherche) -> String {
    let corps = serde_json::to_vec(completion).expect("un plan se sérialise toujours en JSON");
    crate::webhook::sign(secret, maintenant, &corps)
}

/// Vérifie la signature, le rejeu et la frontière tenant. `org_id_attendu` est
/// celui du récepteur : une signature valide pour un autre tenant est refusée.
pub fn verifier(
    secret: &[u8],
    en_tete: Option<&str>,
    corps: &[u8],
    maintenant: u64,
    org_id_attendu: Uuid,
) -> Result<CompletionRecherche, ErreurCompletion> {
    verify(secret, en_tete, corps, maintenant)?;
    let completion: CompletionRecherche =
        serde_json::from_slice(corps).map_err(|_| ErreurCompletion::Corps)?;
    if completion.org_id != org_id_attendu {
        return Err(ErreurCompletion::Horizontal);
    }
    Ok(completion)
}

/// Le nom de l'en-tête à lire sur la requête entrante.
pub const EN_TETE_SIGNATURE: &str = SIGNATURE_HEADER;

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &[u8] = b"un-secret-partage";
    const MAINTENANT: u64 = 1_700_000_000;
    const ORG: Uuid = Uuid::from_u128(1);
    const AUTRE_ORG: Uuid = Uuid::from_u128(2);

    fn completion(org: Uuid) -> CompletionRecherche {
        CompletionRecherche {
            org_id: org,
            plan_id: Uuid::from_u128(42),
            statut: "completed".into(),
        }
    }

    #[test]
    fn une_livraison_du_tenant_est_acceptee() {
        let corps = serde_json::to_vec(&completion(ORG)).unwrap();
        let en_tete = signer(SECRET, MAINTENANT, &completion(ORG));
        assert_eq!(
            verifier(SECRET, Some(&en_tete), &corps, MAINTENANT, ORG),
            Ok(completion(ORG))
        );
    }

    #[test]
    fn une_livraison_pour_un_autre_tenant_est_refusee_en_horizontal() {
        let corps = serde_json::to_vec(&completion(ORG)).unwrap();
        let en_tete = signer(SECRET, MAINTENANT, &completion(ORG));
        assert_eq!(
            verifier(SECRET, Some(&en_tete), &corps, MAINTENANT, AUTRE_ORG),
            Err(ErreurCompletion::Horizontal)
        );
    }

    #[test]
    fn un_corps_altere_est_refuse() {
        let en_tete = signer(SECRET, MAINTENANT, &completion(ORG));
        let altere = br#"{"org_id":"00000000-0000-0000-0000-000000000001","plan_id":"00000000-0000-0000-0000-00000000002a","statut":"passed"}"#;
        assert!(matches!(
            verifier(SECRET, Some(&en_tete), altere, MAINTENANT, ORG),
            Err(ErreurCompletion::Signature(SignatureError::Mismatch))
        ));
    }

    #[test]
    fn une_livraison_capturee_ne_peut_pas_etre_rejouee() {
        let corps = serde_json::to_vec(&completion(ORG)).unwrap();
        let en_tete = signer(SECRET, MAINTENANT, &completion(ORG));
        assert!(matches!(
            verifier(
                SECRET,
                Some(&en_tete),
                &corps,
                MAINTENANT + crate::webhook::MAX_TIMESTAMP_SKEW_SECS + 1,
                ORG
            ),
            Err(ErreurCompletion::Signature(
                SignatureError::StaleTimestamp { .. }
            ))
        ));
    }

    #[test]
    fn une_signature_sans_en_tete_est_refusee() {
        let corps = serde_json::to_vec(&completion(ORG)).unwrap();
        assert_eq!(
            verifier(SECRET, None, &corps, MAINTENANT, ORG),
            Err(ErreurCompletion::Signature(SignatureError::Missing))
        );
    }
}
