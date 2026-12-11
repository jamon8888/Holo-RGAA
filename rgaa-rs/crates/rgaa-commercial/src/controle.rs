//! Contrôleur déterministe de toute sortie destinée à un compte client
//! (F-CTL-1 étendu, R11). Le contrôleur est une fonction du moteur : il ne
//! rédige rien, il vérifie que chaque affirmation est étayée, que chaque prix
//! vient du catalogue validé et que chaque levier vient de F-LEV-1.

use std::collections::HashSet;

use chrono::NaiveDate;
use rgaa_catalogue::{citable_offers, Catalogue, FourchettePrix};
use rgaa_core::{CriterionStatus, ReviewDecision, ReviewSigningKey, ReviewTarget};
use rgaa_leviers::{usable_levers, Registre};
use rgaa_remediation::deliverable_hash;
use thiserror::Error;

/// Raison de blocage d'une sortie ; aucune n'est corrigeable par le modèle.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Blocage {
    #[error("contrôle : registre de leviers invalide")]
    RegistreInvalide,
    #[error("{0} : affirmation sans preuve")]
    SansPreuve(String),
    #[error("{controle} : empreinte mal formée {empreinte}")]
    EmpreinteInvalide { controle: String, empreinte: String },
    #[error("{controle} : preuve inexistante {empreinte}")]
    PreuveInconnue { controle: String, empreinte: String },
    #[error("levier absent de F-LEV-1 ou non revu : {0}")]
    LevierHorsRegistre(String),
    #[error("offre non citable : {0}")]
    OffreNonCitable(String),
    #[error("prix absent du catalogue : {0}")]
    PrixHorsCatalogue(String),
    #[error("livrable sans approbation signée valide")]
    ApprobationInvalide,
}

/// Offre citée par une affirmation, avec la copie exacte de sa fourchette validée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffreCitee {
    pub id: String,
    pub prix: Option<FourchettePrix>,
}

/// Une affirmation destinée au compte client et ses justificatifs. `texte` est
/// la part rédigée par le modèle : elle ne doit contenir aucun chiffre (ADR 0004).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Affirmation {
    pub controle: String,
    pub texte: String,
    pub preuves: Vec<String>,
    pub levier_id: Option<String>,
    pub offre: Option<OffreCitee>,
}

/// Sortie à contrôler, quelle que soit sa destination (brief, proposition,
/// devis, e-mail).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sortie {
    pub id: String,
    pub date: NaiveDate,
    pub affirmations: Vec<Affirmation>,
}

/// Sortie ayant passé le contrôleur : seule cette forme peut être rendue,
/// jointe à un e-mail ou soumise à validation.
#[derive(Debug)]
pub struct SortieControlee {
    sortie: Sortie,
}

impl SortieControlee {
    #[must_use]
    pub fn sortie(&self) -> &Sortie {
        &self.sortie
    }

    /// Rendu stable pour une même entrée.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = format!(
            "# Sortie destinée au compte client — {}\n\nDate : {}\n",
            rgaa_brief::markdown_text(&self.sortie.id),
            self.sortie.date
        );
        for affirmation in &self.sortie.affirmations {
            out.push_str(&format!(
                "\n- **{}** : {}\n",
                rgaa_brief::markdown_text(&affirmation.controle),
                rgaa_brief::markdown_text(&affirmation.texte)
            ));
            if !affirmation.preuves.is_empty() {
                out.push_str(&format!(
                    "  - Preuves : {}\n",
                    affirmation
                        .preuves
                        .iter()
                        .map(|preuve| format!("`{}`", rgaa_brief::markdown_text(preuve)))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            if let Some(levier) = &affirmation.levier_id {
                out.push_str(&format!(
                    "  - Levier : {}\n",
                    rgaa_brief::markdown_text(levier)
                ));
            }
            if let Some(offre) = &affirmation.offre {
                out.push_str(&format!(
                    "  - Offre : {}\n",
                    rgaa_brief::markdown_text(&offre.id)
                ));
                if let Some(prix) = &offre.prix {
                    out.push_str(&format!(
                        "  - Prix catalogue : {}–{} {}\n",
                        prix.minimum,
                        prix.maximum,
                        rgaa_brief::markdown_text(&prix.devise)
                    ));
                }
            }
        }
        out
    }
}

/// Contrôleur de moteur, sans état ni appel réseau.
pub struct ControleurSortie;

impl ControleurSortie {
    /// Bloque la sortie au premier écart, en les listant tous.
    ///
    /// `preuves` contient les empreintes réellement versées au bundle, fournies
    /// à part des affirmations : une affirmation ne peut pas s'auto-certifier.
    ///
    /// # Errors
    ///
    /// `Err(Vec<Blocage>)` liste les écarts ; `Ok(SortieControlee)` seul se rend.
    #[must_use = "une sortie bloquée ne peut pas être soumise à validation"]
    pub fn controler(
        sortie: Sortie,
        preuves: &HashSet<String>,
        leviers: &Registre,
        catalogue: &Catalogue,
    ) -> Result<SortieControlee, Vec<Blocage>> {
        let mut blocages = Vec::new();
        if rgaa_leviers::validate(leviers).is_err() {
            blocages.push(Blocage::RegistreInvalide);
        }
        for affirmation in &sortie.affirmations {
            // Le modèle rédige, il ne chiffre pas (ADR 0004, R9) : aucun signe
            // monétaire n'est accepté dans du texte libre, même s'il est juste.
            if contient_prix(&affirmation.texte) {
                blocages.push(Blocage::PrixHorsCatalogue(affirmation.controle.clone()));
            }
            if affirmation.preuves.is_empty() {
                blocages.push(Blocage::SansPreuve(affirmation.controle.clone()));
            }
            for empreinte in &affirmation.preuves {
                if !empreinte_valide(empreinte) {
                    blocages.push(Blocage::EmpreinteInvalide {
                        controle: affirmation.controle.clone(),
                        empreinte: empreinte.clone(),
                    });
                } else if !preuves.contains(empreinte) {
                    blocages.push(Blocage::PreuveInconnue {
                        controle: affirmation.controle.clone(),
                        empreinte: empreinte.clone(),
                    });
                }
            }
            if let Some(levier) = &affirmation.levier_id {
                if !usable_levers(leviers, sortie.date).any(|l| l.id == *levier) {
                    blocages.push(Blocage::LevierHorsRegistre(levier.clone()));
                }
            }
            if let Some(citee) = &affirmation.offre {
                match citable_offers(catalogue).find(|offre| offre.id == citee.id) {
                    None => blocages.push(Blocage::OffreNonCitable(citee.id.clone())),
                    Some(offre) => {
                        // R9 : fourchette validée et identique à celle du catalogue.
                        if citee.prix.as_ref().is_some_and(|prix| {
                            prix.validation.is_none() || offre.prix.as_ref() != Some(prix)
                        }) {
                            blocages.push(Blocage::PrixHorsCatalogue(citee.id.clone()));
                        }
                    }
                }
            }
        }
        if blocages.is_empty() {
            Ok(SortieControlee { sortie })
        } else {
            Err(blocages)
        }
    }

    /// Contrôle une sortie puis vérifie la décision signée qui couvre son rendu exact.
    pub fn controler_approuvee(
        sortie: Sortie,
        preuves: &HashSet<String>,
        leviers: &Registre,
        catalogue: &Catalogue,
        decision: &ReviewDecision,
        key: &ReviewSigningKey,
    ) -> Result<SortieControlee, Vec<Blocage>> {
        let controlee = Self::controler(sortie, preuves, leviers, catalogue)?;
        let digest = deliverable_hash(controlee.to_markdown().as_bytes());
        let cible = matches!(
            &decision.target,
            ReviewTarget::Deliverable { deliverable_id } if deliverable_id == &controlee.sortie.id
        );
        // Une décision signée « non conforme » est un refus, pas une approbation.
        if !cible
            || decision.event.status != CriterionStatus::Pass
            || decision.evidence_digest.as_deref() != Some(digest.as_str())
            || !decision.verify_signature(key)
        {
            return Err(vec![Blocage::ApprobationInvalide]);
        }
        Ok(controlee)
    }
}

/// Empreinte au format des preuves du dépôt.
#[must_use]
pub fn empreinte_valide(empreinte: &str) -> bool {
    empreinte
        .strip_prefix("sha256:")
        .is_some_and(|reste| !reste.is_empty())
}

/// Vrai si un texte libre porte un signe ou un mot monétaire (ADR 0004).
#[must_use]
pub fn contient_prix(texte: &str) -> bool {
    // Les mots sont comparés entiers et sans casse : « 999 euros » est un prix,
    // « Europe » n'en est pas un.
    texte.contains(['€', '$', '£'])
        || texte
            .split(|c: char| !c.is_alphabetic())
            .map(str::to_lowercase)
            .any(|mot| matches!(mot.as_str(), "eur" | "euro" | "euros" | "usd" | "gbp"))
}
