//! Contrôleur déterministe du plan de compte (F-CTL-1, R11).

use std::collections::HashSet;

use rgaa_catalogue::{citable_offers, Catalogue};
use rgaa_leviers::{usable_levers, Registre};
use thiserror::Error;

use crate::{empreinte_valide, Mention, Plan};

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
}

/// Plan qui a passé le contrôleur : seul ce type se rend en livrable.
///
/// Emprunte `leviers` et `catalogue` avec les durées de vie `'a` et `'b` :
/// chaque référence doit rester valide aussi longtemps que le `PlanControle`.
#[derive(Debug)]
pub struct PlanControle<'a, 'b> {
    pub(crate) plan: Plan,
    pub(crate) leviers: &'a Registre,
    pub(crate) catalogue: &'b Catalogue,
}

pub struct Controleur;

impl Controleur {
    /// Bloque le plan au premier écart, en les listant tous.
    ///
    /// `preuves` : les empreintes réellement versées au bundle, fournies à part des constats.
    ///
    /// Les deux variantes doivent être traitées : `Ok(PlanControle)` seul se rend,
    /// `Err(Vec<Blocage>)` liste les écarts et ne doit pas être ignoré.
    #[must_use = "un plan bloqué ne peut pas être soumis à validation"]
    pub fn controler<'a, 'b>(
        plan: Plan,
        preuves: &HashSet<String>,
        leviers: &'a Registre,
        catalogue: &'b Catalogue,
    ) -> Result<PlanControle<'a, 'b>, Vec<Blocage>> {
        let mut blocages = Vec::new();
        if rgaa_leviers::validate(leviers).is_err() {
            blocages.push(Blocage::RegistreInvalide);
        }
        // Une empreinte mal formée n'est pas "inexistante" : on distingue les deux cas.
        let verifier = |controle: &str, empreinte: &str, blocages: &mut Vec<Blocage>| {
            if !empreinte_valide(empreinte) {
                blocages.push(Blocage::EmpreinteInvalide {
                    controle: controle.to_owned(),
                    empreinte: empreinte.to_owned(),
                });
            } else if !preuves.contains(empreinte) {
                blocages.push(Blocage::PreuveInconnue {
                    controle: controle.to_owned(),
                    empreinte: empreinte.to_owned(),
                });
            }
        };
        let etayer = |controle: &str, empreintes: &[String], blocages: &mut Vec<Blocage>| {
            if empreintes.is_empty() {
                blocages.push(Blocage::SansPreuve(controle.to_owned()));
            }
            for empreinte in empreintes {
                verifier(controle, empreinte, blocages);
            }
        };
        // Les mentions qui concluent sont des affirmations, au même titre qu'une ligne.
        for section in &plan.domaines {
            for mention in &section.mentions {
                match mention {
                    Mention::AucunEcart(empreintes) => {
                        let sujet = format!("{:?}", section.domaine);
                        etayer(&sujet, empreintes, &mut blocages);
                    }
                    Mention::SansLevier(ecarts) => {
                        for (controle, empreintes) in ecarts {
                            etayer(controle, empreintes, &mut blocages);
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some(inventaire) = &plan.inventaire {
            verifier("inventaire", &inventaire.empreinte, &mut blocages);
        }
        for ligne in plan.domaines.iter().flat_map(|d| &d.lignes) {
            etayer(&ligne.controle, &ligne.preuves, &mut blocages);
            if !usable_levers(leviers, plan.date).any(|l| l.id == ligne.levier_id) {
                blocages.push(Blocage::LevierHorsRegistre(ligne.levier_id.clone()));
            }
            let Some(citee) = &ligne.offre else {
                continue;
            };
            match citable_offers(catalogue).find(|o| o.id == citee.id) {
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
