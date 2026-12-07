//! Contrôleur déterministe du plan de compte (F-CTL-1, R11).

use std::collections::HashSet;

use rgaa_catalogue::{citable_offers, Catalogue};
use rgaa_leviers::{usable_levers, Registre};
use thiserror::Error;

use crate::{empreinte_valide, Plan};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Blocage {
    #[error("registre de leviers invalide")]
    RegistreInvalide,
    #[error("{0} : affirmation sans preuve")]
    SansPreuve(String),
    #[error("{controle} : preuve inexistante {empreinte}")]
    PreuveInconnue { controle: String, empreinte: String },
    #[error("levier absent de F-LEV-1 ou non revu : {0}")]
    LevierHorsRegistre(String),
    #[error("offre non citable : {0}")]
    OffreNonCitable(String),
    #[error("prix absent du catalogue : {0}")]
    PrixHorsCatalogue(String),
}

/// Plan qui a passé le contrôleur : seul ce type se rend en livrable.
#[derive(Debug)]
pub struct PlanControle<'a> {
    pub(crate) plan: Plan,
    pub(crate) leviers: &'a Registre,
    pub(crate) catalogue: &'a Catalogue,
}

pub struct Controleur;

impl Controleur {
    /// Bloque le plan au premier écart, en les listant tous.
    ///
    /// `preuves` : les empreintes réellement versées au bundle, fournies à part des constats.
    #[must_use = "un plan bloqué ne peut pas être soumis à validation"]
    pub fn controler<'a>(
        plan: Plan,
        preuves: &HashSet<String>,
        leviers: &'a Registre,
        catalogue: &'a Catalogue,
    ) -> Result<PlanControle<'a>, Vec<Blocage>> {
        let mut blocages = Vec::new();
        if rgaa_leviers::validate(leviers).is_err() {
            blocages.push(Blocage::RegistreInvalide);
        }
        let verifier = |controle: &str, empreinte: &str, blocages: &mut Vec<Blocage>| {
            if !empreinte_valide(empreinte) || !preuves.contains(empreinte) {
                blocages.push(Blocage::PreuveInconnue {
                    controle: controle.to_owned(),
                    empreinte: empreinte.to_owned(),
                });
            }
        };
        if let Some(inventaire) = &plan.inventaire {
            verifier("inventaire", &inventaire.empreinte, &mut blocages);
        }
        for ligne in plan.domaines.iter().flat_map(|d| &d.lignes) {
            if ligne.preuves.is_empty() {
                blocages.push(Blocage::SansPreuve(ligne.controle.clone()));
            }
            for empreinte in &ligne.preuves {
                verifier(&ligne.controle, empreinte, &mut blocages);
            }
            if !usable_levers(leviers, plan.date).any(|l| l.id == ligne.levier_id) {
                blocages.push(Blocage::LevierHorsRegistre(ligne.levier_id.clone()));
            }
            let Some(citee) = &ligne.offre else {
                continue;
            };
            match citable_offers(catalogue).find(|o| o.id == citee.id) {
                None => blocages.push(Blocage::OffreNonCitable(citee.id.clone())),
                Some(offre) => {
                    if citee.prix.as_ref().is_some_and(|prix| {
                        prix.validation.is_none() || offre.prix.as_ref() != Some(prix)
                    }) {
                        blocages.push(Blocage::PrixHorsCatalogue(citee.id.clone()));
                    }
                }
            }
        }
        if blocages.is_empty() {
            Ok(PlanControle {
                plan,
                leviers,
                catalogue,
            })
        } else {
            Err(blocages)
        }
    }
}
