//! F-COM-3 : e-mail d'accompagnement d'un livrable approuvé (R10).
//!
//! Ce module produit le brouillon et le point d'entrée d'envoi. Il n'envoie
//! aucun octet et ne porte aucune approbation : la porte [`PorteApprobation`]
//! sera fournie par F-CTL-3 quand elle sera livrée. Un outil exposé à un agent
//! ne peut donc ni approuver ni déclencher l'envoi.

use rgaa_remediation::deliverable_hash;
use thiserror::Error;

use crate::controle::{contient_prix, Blocage, SortieControlee};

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
    /// n'a pas de forme rendable et ne peut donc pas être jointe. L'objet et le
    /// corps rédigés par le modèle ne peuvent pas porter de prix (ADR 0004).
    ///
    /// # Errors
    ///
    /// `Blocage::PrixHorsCatalogue` si l'objet ou le corps contient un prix.
    #[must_use = "un brouillon bloqué ne peut pas être soumis à approbation"]
    pub fn rediger(
        sortie: &SortieControlee,
        redaction: &RedactionEmail,
        destinataire: &str,
        piece_jointe_id: &str,
    ) -> Result<Self, Blocage> {
        if contient_prix(&redaction.objet) || contient_prix(&redaction.corps) {
            return Err(Blocage::PrixHorsCatalogue(piece_jointe_id.to_owned()));
        }
        Ok(Self {
            destinataire: destinataire.to_owned(),
            objet: redaction.objet.clone(),
            corps: redaction.corps.clone(),
            piece_jointe_id: piece_jointe_id.to_owned(),
            piece_jointe: sortie.to_markdown(),
        })
    }

    /// Octets exacts couverts par l'approbation : l'objet, le corps et la pièce
    /// jointe. Un changement d'un seul octet change l'empreinte.
    #[must_use]
    pub fn octets(&self) -> Vec<u8> {
        // Chaque champ est préfixé par sa longueur : un saut de ligne dans l'objet
        // ou le corps ne peut pas déplacer la frontière entre deux champs.
        let mut out = Vec::new();
        for (nom, valeur) in [
            ("destinataire", &self.destinataire),
            ("objet", &self.objet),
            ("corps", &self.corps),
            ("piece_jointe_id", &self.piece_jointe_id),
            ("piece_jointe", &self.piece_jointe),
        ] {
            out.extend_from_slice(format!("{nom}:{}:", valeur.len()).as_bytes());
            out.extend_from_slice(valeur.as_bytes());
            out.push(b'\n');
        }
        out
    }
}

/// Refus de la porte d'approbation ; le motif détaillé reste côté socle commun.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErreurApprobation {
    NonApprouve,
}

/// Porte fournie par F-CTL-3 (socle commun), jamais par un outil d'agent.
///
/// L'implémentation doit vérifier une signature sur les octets transmis, sans
/// les modifier ni les remplacer par une empreinte fournie par l'appelant.
pub trait PorteApprobation {
    /// Vérifie que l'approbation couvre exactement ces octets pour ce livrable.
    fn ensure_approved(&self, livrable_id: &str, octets: &[u8]) -> Result<(), ErreurApprobation>;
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
    porte: &impl PorteApprobation,
) -> Result<DemandeEnvoi, ErreurEnvoi> {
    let octets = brouillon.octets();
    porte
        .ensure_approved(&brouillon.piece_jointe_id, &octets)
        .map_err(|_| ErreurEnvoi::NonApprouve)?;
    Ok(DemandeEnvoi {
        destinataire: brouillon.destinataire.clone(),
        objet: brouillon.objet.clone(),
        piece_jointe_id: brouillon.piece_jointe_id.clone(),
        empreinte: deliverable_hash(&octets),
    })
}
