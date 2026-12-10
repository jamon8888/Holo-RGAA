//! F-COM-2 : proposition et brouillon de devis au format de l'agence.
//!
//! Le modèle fournit le titre, l'introduction et les commentaires ; il ne fournit
//! aucun prix (ADR 0004). Les fourchettes sont copiées telles quelles du catalogue
//! validé (R9) et l'ensemble passe le contrôleur de moteur (F-CTL-1, R11).

use std::collections::HashSet;

use chrono::NaiveDate;
use rgaa_brief::markdown_text as md;
use rgaa_catalogue::{Catalogue, FourchettePrix};
use rgaa_leviers::Registre;
use rgaa_opportunites::Opportunite;

use crate::controle::{contient_prix, Affirmation, Blocage, ControleurSortie, OffreCitee, Sortie};

/// Texte rédigé par le modèle : aucun champ de prix, aucune décision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redaction {
    pub titre: String,
    pub introduction: String,
    /// Commentaires rédigés, repérés par `regle_id`.
    pub commentaires: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LigneProposition {
    pub controle: String,
    pub actif: String,
    pub levier_id: String,
    pub preuves: Vec<String>,
    pub intitule: String,
    pub prix: Option<FourchettePrix>,
    pub commentaire: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposition {
    pub agence: String,
    pub titre: String,
    pub introduction: String,
    pub lignes: Vec<LigneProposition>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LigneDevis {
    pub offre_id: String,
    pub intitule: String,
    pub unite: String,
    pub prix: Option<FourchettePrix>,
    pub preuve: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Devis {
    pub agence: String,
    pub lignes: Vec<LigneDevis>,
}

/// Brouillons de proposition et de devis, produits ensemble pour garantir qu'ils
/// citation les mêmes opportunités et les mêmes prix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropositionEtDevis {
    pub proposition: Proposition,
    pub devis: Devis,
}

impl PropositionEtDevis {
    /// Proposition au format de l'agence : en-tête, rédaction, lignes prouvées.
    #[must_use]
    pub fn proposition_markdown(&self) -> String {
        let p = &self.proposition;
        let mut out = format!(
            "# Proposition commerciale — {}\n\n## {}\n\n{}\n",
            md(&p.agence),
            md(p.titre.trim()),
            md(&p.introduction)
        );
        for ligne in &p.lignes {
            out.push_str(&format!(
                "\n- **{}** — actif : {} ; levier : {} ; preuves : {}\n",
                md(&ligne.intitule),
                md(&ligne.actif),
                md(&ligne.levier_id),
                ligne
                    .preuves
                    .iter()
                    .map(|preuve| format!("`{}`", md(preuve)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            if let Some(commentaire) = &ligne.commentaire {
                out.push_str(&format!("  {}\n", md(commentaire)));
            }
            out.push_str(&format!("  Prix catalogue : {}\n", prix(&ligne.prix)));
        }
        out
    }

    /// Brouillon de devis : aucune ligne sans fourchette validée au catalogue.
    #[must_use]
    pub fn devis_markdown(&self) -> String {
        let d = &self.devis;
        let mut out = format!("# Brouillon de devis — {}\n", md(&d.agence));
        for ligne in &d.lignes {
            out.push_str(&format!(
                "\n- {} — {} : {} (preuve : `{}`)\n",
                md(&ligne.intitule),
                md(&ligne.unite),
                prix(&ligne.prix),
                md(&ligne.preuve)
            ));
        }
        out
    }
}

fn prix(prix: &Option<FourchettePrix>) -> String {
    match prix {
        Some(prix) => format!("{}–{} {}", prix.minimum, prix.maximum, md(&prix.devise)),
        None => "prix non validé : à revoir".to_owned(),
    }
}

/// Assembleur de la proposition et du devis.
pub struct Commercial;

impl Commercial {
    /// Prépare les deux brouillons, ou renvoie tous les blocages du contrôleur.
    ///
    /// # Errors
    ///
    /// `Err(Vec<Blocage>)` quand une affirmation n'est pas prouvée, qu'un levier
    /// est hors registre ou qu'un prix n'est pas celui du catalogue validé.
    #[must_use = "des brouillons bloqués ne peuvent pas être soumis à validation"]
    pub fn preparer(
        agence: &str,
        opportunites: &[Opportunite],
        redaction: &Redaction,
        preuves: &HashSet<String>,
        leviers: &Registre,
        catalogue: &Catalogue,
        date: NaiveDate,
    ) -> Result<PropositionEtDevis, Vec<Blocage>> {
        let mut affirmations = Vec::with_capacity(opportunites.len());
        let mut lignes_proposition = Vec::with_capacity(opportunites.len());
        let mut lignes_devis = Vec::with_capacity(opportunites.len());
        for opportunite in opportunites {
            let commentaire = redaction
                .commentaires
                .iter()
                .find(|(id, _)| id == &opportunite.regle_id)
                .map(|(_, texte)| texte.clone());
            // Le texte libre du modèle est soumis au contrôleur : il ne peut pas
            // glisser un prix dans une sortie destinée au compte client.
            let texte = format!(
                "{} {} {}",
                redaction.titre,
                redaction.introduction,
                commentaire.as_deref().unwrap_or_default()
            );
            affirmations.push(Affirmation {
                controle: opportunite.regle_id.clone(),
                texte,
                preuves: opportunite.preuves.clone(),
                levier_id: Some(opportunite.levier_id.clone()),
                // L'offre est toujours citée : sans prix, elle doit rester citable.
                offre: Some(OffreCitee {
                    id: opportunite.offre.id.clone(),
                    prix: opportunite.prix.clone(),
                }),
            });
            lignes_proposition.push(LigneProposition {
                controle: opportunite.regle_id.clone(),
                actif: opportunite.actif.clone(),
                levier_id: opportunite.levier_id.clone(),
                preuves: opportunite.preuves.clone(),
                intitule: opportunite.offre.intitule.clone(),
                prix: opportunite.prix.clone(),
                commentaire,
            });
            if let Some(preuve) = opportunite.preuves.first() {
                lignes_devis.push(LigneDevis {
                    offre_id: opportunite.offre.id.clone(),
                    intitule: opportunite.offre.intitule.clone(),
                    unite: opportunite.offre.unite.clone(),
                    prix: opportunite.prix.clone(),
                    preuve: preuve.clone(),
                });
            }
        }
        let mut blocages = ControleurSortie::controler(
            Sortie {
                id: format!("proposition — {agence}"),
                date,
                affirmations,
            },
            preuves,
            leviers,
            catalogue,
        )
        .err()
        .unwrap_or_default();
        // Sans opportunité, aucune affirmation ne porte le titre ni l'introduction,
        // pourtant rendus : le prix du modèle doit être refusé aussi dans ce cas.
        if opportunites.is_empty()
            && (contient_prix(&redaction.titre) || contient_prix(&redaction.introduction))
        {
            blocages.push(Blocage::PrixHorsCatalogue("rédaction".to_owned()));
        }
        if !blocages.is_empty() {
            return Err(blocages);
        }
        Ok(PropositionEtDevis {
            proposition: Proposition {
                agence: agence.to_owned(),
                titre: redaction.titre.clone(),
                introduction: redaction.introduction.clone(),
                lignes: lignes_proposition,
            },
            devis: Devis {
                agence: agence.to_owned(),
                lignes: lignes_devis,
            },
        })
    }
}
