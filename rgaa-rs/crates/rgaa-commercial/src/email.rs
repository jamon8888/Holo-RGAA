//! F-COM-3 : e-mail d'accompagnement d'un livrable approuvé (R10).
//!
//! Ce module produit le brouillon et le point d'entrée d'envoi. Il n'envoie
//! aucun octet et ne porte aucune approbation : la décision signée de F-CTL-3
//! est fournie par le relecteur. Un outil exposé à un agent ne peut donc ni
//! approuver ni déclencher l'envoi.

use rgaa_core::{ReviewDecision, ReviewSigningKey, ReviewTarget};
use rgaa_remediation::deliverable_hash;
use thiserror::Error;

use crate::controle::SortieControlee;

/// Texte rédigé par le modèle pour l'e-mail ; aucun état ni décision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedactionEmail {
    pub objet: String,
    pub corps: String,
}

/// Brouillon d'e-mail : le livrable joint est une sortie déjà contrôlée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrouillonEmail {
    pub destinataire: String,
    pub objet: String,
    pub corps: String,
    pub piece_jointe_id: String,
    pub piece_jointe: String,
}

impl BrouillonEmail {
    /// Construit le brouillon depuis une sortie contrôlée : une sortie bloquée
    /// n'a pas de forme rendable et ne peut donc pas être jointe.
    #[must_use]
    pub fn rediger(
        sortie: &SortieControlee,
        redaction: &RedactionEmail,
        destinataire: &str,
        piece_jointe_id: &str,
    ) -> Self {
        Self {
            destinataire: destinataire.to_owned(),
            objet: redaction.objet.clone(),
            corps: redaction.corps.clone(),
            piece_jointe_id: piece_jointe_id.to_owned(),
            piece_jointe: sortie.to_markdown(),
        }
    }

    /// Octets exacts couverts par l'approbation : l'objet, le corps et la pièce
    /// jointe. Un changement d'un seul octet change l'empreinte.
    #[must_use]
    pub fn octets(&self) -> Vec<u8> {
        format!(
            "destinataire:{}\nobjet:{}\ncorps:{}\npiece_jointe_id:{}\npiece_jointe:\n{}\n",
            self.destinataire, self.objet, self.corps, self.piece_jointe_id, self.piece_jointe
        )
        .into_bytes()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ErreurEnvoi {
    #[error("envoi refusé : aucune approbation valide pour ces octets")]
    NonApprouve,
}

/// Demande d'envoi : aucun transport, aucun réseau, aucune décision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemandeEnvoi {
    pub destinataire: String,
    pub objet: String,
    pub piece_jointe_id: String,
    pub empreinte: String,
}

/// Point d'entrée d'envoi : exige la porte d'approbation sur les octets du
/// brouillon et renvoie une demande, sans transmettre quoi que ce soit.
/// Le transport arrivera avec F-CTL-3 ; cette fonction n'aucun effet de bord.
///
/// # Errors
///
/// [`ErreurEnvoi::NonApprouve`] si la porte refuse ces octets ou ce livrable.
#[must_use = "une demande refusée ne peut pas être transmise"]
pub fn envoyer_si_approuve(
    brouillon: &BrouillonEmail,
    decision: &ReviewDecision,
    key: &ReviewSigningKey,
) -> Result<DemandeEnvoi, ErreurEnvoi> {
    let octets = brouillon.octets();
    let cible = matches!(
        &decision.target,
        ReviewTarget::Deliverable { deliverable_id } if deliverable_id == &brouillon.piece_jointe_id
    );
    if !cible
        || decision.evidence_digest.as_deref() != Some(deliverable_hash(&octets).as_str())
        || !decision.verify_signature(key)
    {
        return Err(ErreurEnvoi::NonApprouve);
    }
    Ok(DemandeEnvoi {
        destinataire: brouillon.destinataire.clone(),
        objet: brouillon.objet.clone(),
        piece_jointe_id: brouillon.piece_jointe_id.clone(),
        empreinte: deliverable_hash(&octets),
    })
}
