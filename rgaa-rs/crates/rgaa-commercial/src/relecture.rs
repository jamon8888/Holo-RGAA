//! F-CTL-2 : relecture par agent des formulations d'une sortie contrôlée.
//!
//! L'agent propose des remarques sur l'alarmisme, la promesse de conformité et
//! le jargon ; le moteur les joint à la demande de validation. La relecture ne
//! décide rien, n'approuve rien, ne chiffre rien (DC-4, R1–R14).

use rgaa_brief::markdown_text as md;

use crate::controle::SortieControlee;

/// Défaut de formulation relevé par l'agent relecteur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CategorieRemarque {
    Alarmisme,
    PromesseConformite,
    Jargon,
}

impl CategorieRemarque {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Alarmisme => "Alarmisme",
            Self::PromesseConformite => "Promesse de conformité",
            Self::Jargon => "Jargon",
        }
    }
}

/// Remarque de formulation : un passage et une proposition de reformulation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemarqueFormulation {
    pub categorie: CategorieRemarque,
    pub passage: String,
    pub suggestion: String,
}

/// Demande de validation adressée à un relecteur humain. Elle porte une sortie
/// contrôlée et les remarques de l'agent ; aucun champ de décision ou d'approbation.
#[derive(Debug)]
pub struct DemandeValidation {
    sortie: SortieControlee,
    remarques: Vec<RemarqueFormulation>,
}

impl DemandeValidation {
    /// Joint les remarques à une sortie déjà contrôlée (R11).
    #[must_use]
    pub fn preparer(sortie: SortieControlee, remarques: Vec<RemarqueFormulation>) -> Self {
        Self { sortie, remarques }
    }

    #[must_use]
    pub fn sortie(&self) -> &SortieControlee {
        &self.sortie
    }

    #[must_use]
    pub fn remarques(&self) -> &[RemarqueFormulation] {
        &self.remarques
    }

    /// Rendu de la demande : la sortie et ses remarques, sans décision.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = format!(
            "# Demande de validation — {}\n\n{}\n## Remarques de formulation\n",
            md(&self.sortie.sortie().id),
            self.sortie.to_markdown()
        );
        if self.remarques.is_empty() {
            out.push_str("\nAucune remarque de formulation de l'agent.\n");
        }
        for remarque in &self.remarques {
            out.push_str(&format!(
                "\n- {} : « {} » — proposition : {}\n",
                remarque.categorie.as_str(),
                md(&remarque.passage),
                md(&remarque.suggestion)
            ));
        }
        out
    }
}
