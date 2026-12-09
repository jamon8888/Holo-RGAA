//! Contrôleur déterministe du plan de compte (F-CTL-1, R11).
//!
//! Le plan est traduit en sortie générique puis confié au contrôleur de moteur :
//! une seule règle de blocage pour le plan, le brief, la proposition, le devis
//! et l'e-mail.

use std::collections::HashSet;

use rgaa_catalogue::Catalogue;
use rgaa_commercial::controle::{
    Affirmation, ControleurSortie, OffreCitee, Sortie,
};
use rgaa_leviers::Registre;

use crate::{rendu::titre, Mention, Plan};

pub use rgaa_commercial::controle::Blocage;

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
        ControleurSortie::controler(sortie_du_plan(&plan), preuves, leviers, catalogue)?;
        Ok(PlanControle {
            plan,
            leviers,
            catalogue,
        })
    }
}

/// Traduction du plan en sortie destinée au compte client. L'ordre des
/// affirmations conserve celui du contrôleur historique.
fn sortie_du_plan(plan: &Plan) -> Sortie {
    let mut affirmations = Vec::new();
    for section in &plan.domaines {
        for mention in &section.mentions {
            match mention {
                Mention::AucunEcart(empreintes) => affirmations.push(Affirmation {
                    controle: titre(section.domaine).to_owned(),
                    texte: String::new(),
                    preuves: empreintes.clone(),
                    levier_id: None,
                    offre: None,
                }),
                Mention::SansLevier(ecarts) => {
                    for (controle, empreintes) in ecarts {
                        affirmations.push(Affirmation {
                            controle: controle.clone(),
                            texte: String::new(),
                            preuves: empreintes.clone(),
                            levier_id: None,
                            offre: None,
                        });
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(inventaire) = &plan.inventaire {
        affirmations.push(Affirmation {
            controle: "inventaire".into(),
            texte: String::new(),
            preuves: vec![inventaire.empreinte.clone()],
            levier_id: None,
            offre: None,
        });
    }
    for ligne in plan.domaines.iter().flat_map(|domaine| &domaine.lignes) {
        affirmations.push(Affirmation {
            controle: ligne.controle.clone(),
            texte: String::new(),
            preuves: ligne.preuves.clone(),
            levier_id: Some(ligne.levier_id.clone()),
            offre: ligne.offre.as_ref().map(|offre| OffreCitee {
                id: offre.id.clone(),
                prix: offre.prix.clone(),
            }),
        });
    }
    Sortie {
        id: plan.compte.clone(),
        date: plan.date,
        affirmations,
    }
}
