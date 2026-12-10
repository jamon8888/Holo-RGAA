//! Rendu Markdown d'un plan contrôlé.

use rgaa_brief::markdown_text as md;

use rgaa_catalogue::citable_offers;

use crate::{Domaine, Mention, Plan, PlanControle};

pub(crate) fn titre(domaine: Domaine) -> &'static str {
    match domaine {
        Domaine::Obsolescence => "Obsolescence",
        Domaine::SecuritePassive => "Sécurité passive",
        Domaine::Eaa => "EAA",
        Domaine::AiAct => "AI Act",
        Domaine::Cra => "CRA",
    }
}

fn liste(valeurs: &[String]) -> String {
    valeurs.iter().map(|v| md(v)).collect::<Vec<_>>().join(", ")
}

fn preuves(empreintes: &[String]) -> String {
    empreintes
        .iter()
        .map(|p| format!("`{}`", md(p)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn texte(mention: &Mention) -> String {
    match mention {
        Mention::CraNonApplicable => "Aucune ligne CRA : le compte n'est pas marqué fabricant \
            d'un produit installé ou distribué."
            .into(),
        Mention::AucunConstat => "Aucun constat fourni : à revoir.".into(),
        Mention::AucunEcart(p) => format!(
            "Aucun écart parmi les constats fournis (preuves : {}).",
            preuves(p)
        ),
        Mention::ARevoir(c) => format!("À revoir : {}.", liste(c)),
        Mention::SansPreuve(c) => format!("À revoir, preuve absente ou invalide : {}.", liste(c)),
        Mention::SansLevier(ecarts) => format!(
            "Écarts sans levier utilisable : {}.",
            ecarts
                .iter()
                .map(|(c, p)| format!("{} (preuves : {})", md(c), preuves(p)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Mention::LevierNonRevu(id) => format!("Levier non revu par un humain : {}.", md(id)),
        Mention::InventaireIncomplet(n) => {
            format!("Inventaire de dépôt incomplet ({n} lacune(s)) : à revoir.")
        }
    }
}

impl PlanControle<'_, '_> {
    #[must_use]
    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// Rendu stable pour une même entrée.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let plan = &self.plan;
        let mut out = format!(
            "# Plan de compte — {}\n\nDate : {}\n",
            md(&plan.compte),
            plan.date
        );
        out.push_str(
            "\n> Brouillon rédigé avec un modèle ; l'agence reste éditrice avant envoi.\n",
        );
        if let Some(i) = &plan.inventaire {
            out.push_str(&format!(
                "\nInventaire de dépôt : {} dépendance(s) (preuve : `{}`).\n",
                i.dependances,
                md(&i.empreinte)
            ));
        }
        for section in &plan.domaines {
            out.push_str(&format!("\n## {}\n", titre(section.domaine)));
            for mention in &section.mentions {
                out.push_str(&format!("\n{}\n", texte(mention)));
            }
            for ligne in &section.lignes {
                out.push_str(&format!(
                    "\n- **{}** : non conforme (preuves : {})\n",
                    md(&ligne.controle),
                    preuves(&ligne.preuves)
                ));
                // Le contrôleur a déjà établi que le levier existe.
                if let Some(l) = self
                    .leviers
                    .leviers
                    .iter()
                    .find(|l| l.id == ligne.levier_id)
                {
                    out.push_str(&format!(
                        "  - Levier {} : {} — état : {}, date : {}, source : {}\n",
                        md(&l.id),
                        md(&l.texte),
                        md(&l.etat),
                        md(&l.date),
                        md(&l.source)
                    ));
                }
                let Some(citee) = &ligne.offre else {
                    continue;
                };
                if let Some(offre) = citable_offers(self.catalogue).find(|o| o.id == citee.id) {
                    out.push_str(&format!("  - Offre : {}", md(&offre.intitule)));
                    if let Some(prix) = &citee.prix {
                        out.push_str(&format!(
                            " ; prix catalogue : {}–{} {}",
                            prix.minimum,
                            prix.maximum,
                            md(&prix.devise)
                        ));
                    }
                    out.push('\n');
                }
            }
        }
        out
    }
}
