//! Plan de compte ESN (PRD Compte F-ESN-1) : assemblage déterministe, sans LLM.
//!
//! L'assembleur ne juge rien : il range des constats déjà conclus. Un `Fail` reçu ici est un
//! verdict automatique ou une décision de revue (R8), et le champ d'application d'un texte (EAA,
//! AI Act) est porté par le verdict fourni (`NotApplicable`).

mod controle;
mod rendu;

use chrono::NaiveDate;
use indexmap::{IndexMap, IndexSet};
use rgaa_catalogue::{citable_offers, Catalogue, FourchettePrix};
use rgaa_core::CriterionStatus;
use rgaa_leviers::{usable_levers, Registre};
use serde::Deserialize;
use thiserror::Error;

pub use controle::{Blocage, Controleur, PlanControle};

/// Domaines du plan, dans l'ordre du rendu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Domaine {
    Obsolescence,
    SecuritePassive,
    Eaa,
    AiAct,
    Cra,
}

impl Domaine {
    pub const TOUS: [Self; 5] = [
        Self::Obsolescence,
        Self::SecuritePassive,
        Self::Eaa,
        Self::AiAct,
        Self::Cra,
    ];
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compte {
    pub nom: String,
    /// Le compte commercialise sous son nom un produit installé ou distribué (hc-04).
    pub fabricant_produit_distribue: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Constat {
    pub domaine: Domaine,
    pub controle: String,
    pub verdict: CriterionStatus,
    pub empreinte: String,
}

/// Résumé de l'inventaire de dépôt (F-MES-5) ; ne dépend pas du collecteur.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InventaireDepot {
    pub empreinte: String,
    pub dependances: usize,
    /// Fichiers de dépendances non lus : une lacune interdit de conclure.
    pub lacunes: usize,
}

/// Rattachement d'un domaine à un levier F-LEV-1 et, au besoin, à une offre du catalogue.
// shortcut: un seul levier par domaine ; passer à une règle par contrôle quand un domaine en aura deux.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Regle {
    pub domaine: Domaine,
    pub levier_id: String,
    #[serde(default)]
    pub offre_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffreLigne {
    pub id: String,
    /// Copie exacte de la fourchette validée du catalogue (R9).
    pub prix: Option<FourchettePrix>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ligne {
    pub controle: String,
    pub levier_id: String,
    pub preuves: Vec<String>,
    pub offre: Option<OffreLigne>,
}

/// Ce que le plan dit d'un domaine en dehors de ses lignes. Aucune mention ne conclut « conforme ».
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mention {
    CraNonApplicable,
    AucunConstat,
    /// Porte les preuves des constats qui fondent la conclusion.
    AucunEcart(Vec<String>),
    ARevoir(Vec<String>),
    SansPreuve(Vec<String>),
    /// Contrôles non conformes et leurs preuves.
    SansLevier(Vec<(String, Vec<String>)>),
    LevierNonRevu(String),
    InventaireIncomplet(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionDomaine {
    pub domaine: Domaine,
    pub lignes: Vec<Ligne>,
    pub mentions: Vec<Mention>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub compte: String,
    pub date: NaiveDate,
    pub inventaire: Option<InventaireDepot>,
    pub domaines: Vec<SectionDomaine>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ErreurPlan {
    #[error("assemblage : registre de leviers invalide")]
    RegistreInvalide,
    #[error("levier absent du registre F-LEV-1 : {0}")]
    LevierInconnu(String),
    #[error("offre absente du catalogue : {0}")]
    OffreInconnue(String),
    #[error("offre non validée, non citable (R9) : {0}")]
    OffreNonCitable(String),
    #[error("domaine déclaré deux fois : {0:?}")]
    DomaineDuplique(Domaine),
}

/// Empreinte au format des preuves du dépôt.
fn empreinte_valide(empreinte: &str) -> bool {
    empreinte
        .strip_prefix("sha256:")
        .is_some_and(|reste| !reste.is_empty())
}

pub struct PlanCompte;

impl PlanCompte {
    /// Assemble le plan ; même entrée, même sortie.
    #[must_use = "le plan doit passer le contrôleur"]
    pub fn assembler(
        compte: &Compte,
        constats: &[Constat],
        inventaire: Option<&InventaireDepot>,
        regles: &[Regle],
        leviers: &Registre,
        catalogue: &Catalogue,
        date: NaiveDate,
    ) -> Result<Plan, ErreurPlan> {
        rgaa_leviers::validate(leviers).map_err(|_| ErreurPlan::RegistreInvalide)?;
        let mut par_domaine = IndexMap::new();
        for regle in regles {
            if !leviers.leviers.iter().any(|l| l.id == regle.levier_id) {
                return Err(ErreurPlan::LevierInconnu(regle.levier_id.clone()));
            }
            if let Some(id) = &regle.offre_id {
                if !catalogue.offres.iter().any(|offre| &offre.id == id) {
                    return Err(ErreurPlan::OffreInconnue(id.clone()));
                }
                // R9 : une offre non validée n'est jamais citée ; refuser plutôt
                // que d'omettre l'offre en silence.
                if !citable_offers(catalogue).any(|offre| &offre.id == id) {
                    return Err(ErreurPlan::OffreNonCitable(id.clone()));
                }
            }
            if par_domaine.insert(regle.domaine, regle).is_some() {
                return Err(ErreurPlan::DomaineDuplique(regle.domaine));
            }
        }
        let domaines = Domaine::TOUS
            .into_iter()
            .map(|domaine| {
                let mut section = SectionDomaine {
                    domaine,
                    lignes: Vec::new(),
                    mentions: Vec::new(),
                };
                if domaine == Domaine::Cra && !compte.fabricant_produit_distribue {
                    section.mentions.push(Mention::CraNonApplicable);
                    return section;
                }
                if matches!(domaine, Domaine::Obsolescence | Domaine::Cra) {
                    if let Some(lacunes) = inventaire.map(|i| i.lacunes).filter(|n| *n > 0) {
                        section.mentions.push(Mention::InventaireIncomplet(lacunes));
                    }
                }
                remplir(
                    &mut section,
                    constats,
                    par_domaine.get(&domaine).copied(),
                    leviers,
                    catalogue,
                    date,
                );
                section
            })
            .collect();
        Ok(Plan {
            compte: compte.nom.clone(),
            date,
            inventaire: inventaire.cloned(),
            domaines,
        })
    }
}

fn remplir(
    section: &mut SectionDomaine,
    constats: &[Constat],
    regle: Option<&Regle>,
    leviers: &Registre,
    catalogue: &Catalogue,
    date: NaiveDate,
) {
    let mut ecarts: IndexMap<&str, Vec<String>> = IndexMap::new();
    let mut a_revoir: IndexSet<String> = IndexSet::new();
    let mut sans_preuve: IndexSet<String> = IndexSet::new();
    let mut conformes: IndexSet<String> = IndexSet::new();
    let mut vus = 0;
    for constat in constats.iter().filter(|c| c.domaine == section.domaine) {
        vus += 1;
        match constat.verdict {
            CriterionStatus::Pass | CriterionStatus::NotApplicable
                if empreinte_valide(&constat.empreinte) =>
            {
                ajouter(&mut conformes, &constat.empreinte);
            }
            CriterionStatus::Fail if empreinte_valide(&constat.empreinte) => {
                let preuves = ecarts.entry(&constat.controle).or_default();
                if !preuves.contains(&constat.empreinte) {
                    preuves.push(constat.empreinte.clone());
                }
            }
            CriterionStatus::Pass | CriterionStatus::NotApplicable | CriterionStatus::Fail => {
                ajouter(&mut sans_preuve, &constat.controle);
            }
            CriterionStatus::Error | CriterionStatus::NeedsReview | CriterionStatus::NotTested => {
                ajouter(&mut a_revoir, &constat.controle)
            }
        }
    }
    if vus == 0 {
        section.mentions.push(Mention::AucunConstat);
    } else if ecarts.is_empty() && a_revoir.is_empty() && sans_preuve.is_empty() {
        section
            .mentions
            .push(Mention::AucunEcart(conformes.into_iter().collect()));
    }
    if !a_revoir.is_empty() {
        section
            .mentions
            .push(Mention::ARevoir(a_revoir.into_iter().collect()));
    }
    if !sans_preuve.is_empty() {
        section
            .mentions
            .push(Mention::SansPreuve(sans_preuve.into_iter().collect()));
    }
    if ecarts.is_empty() {
        return;
    }
    let sans_levier = || {
        Mention::SansLevier(
            ecarts
                .iter()
                .map(|(c, preuves)| ((*c).to_owned(), preuves.clone()))
                .collect(),
        )
    };
    let Some(regle) = regle else {
        section.mentions.push(sans_levier());
        return;
    };
    if !usable_levers(leviers, date).any(|l| l.id == regle.levier_id) {
        section
            .mentions
            .push(Mention::LevierNonRevu(regle.levier_id.clone()));
        section.mentions.push(sans_levier());
        return;
    }
    // Une offre non validée n'est jamais citée, un prix non validé non plus (R9).
    let offre = citable_offers(catalogue)
        .find(|offre| Some(&offre.id) == regle.offre_id.as_ref())
        .map(|offre| OffreLigne {
            id: offre.id.clone(),
            prix: offre.prix.clone().filter(|p| p.validation.is_some()),
        });
    section.lignes = ecarts
        .into_iter()
        .map(|(controle, preuves)| Ligne {
            controle: controle.to_owned(),
            levier_id: regle.levier_id.clone(),
            preuves,
            offre: offre.clone(),
        })
        .collect();
}

fn ajouter(liste: &mut IndexSet<String>, valeur: &str) {
    liste.insert(valeur.to_owned());
}
