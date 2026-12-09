//! Assistants IA (F-AUD-5) : un widget de conversation est-il présent, de quel prestataire, avec
//! quelle mention d'IA, et le widget est-il accessible ?
//!
//! Niveau **Assisté** : chaque contrôle rend `NeedsReview` avec ses preuves, jamais `pass` ni
//! `fail` (R1, R7). Le levier AI Act art. 50 distingue le **fournisseur** (mention § 1) du
//! **déployeur** : le [`Role`] est une qualification proposée, jamais une décision, et l'absence de
//! mention n'est présentée comme un manquement probable du compte que si celui-ci est fournisseur
//! probable (sous réserve du juriste, hc-04). Le HTML reçu ne contient pas ce qu'un widget injecte
//! à l'exécution : l'inventaire est un minimum, et sans widget détecté aucun verdict n'est rendu.
//! Aucune requête réseau : l'entrée est une [`Page`] déjà collectée.

use std::collections::HashSet;

use lol_html::{element, rewrite_str, text, RewriteStrSettings};
use rgaa_core::CriterionStatus;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

const CONTROLES: &str = include_str!("../controles.toml");

#[derive(Debug, thiserror::Error)]
pub enum ErreurAudit {
    #[error("référentiel TOML invalide : {0}")]
    Toml(#[from] toml::de::Error),
    #[error("référentiel refusé : {0}")]
    Referentiel(String),
    #[error("URL de page invalide : {0}")]
    Url(#[from] url::ParseError),
    #[error("HTML illisible : {0}")]
    Html(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Automatisation {
    Assiste,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "regle", rename_all = "kebab-case")]
pub enum Regle {
    Prestataire,
    Mention { phrases: Vec<String> },
    AccessibiliteWidget,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Controle {
    pub id: String,
    pub source: String,
    pub automatisation: Automatisation,
    #[serde(flatten)]
    pub regle: Regle,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Prestataire {
    pub nom: String,
    pub hotes: Vec<String>,
    pub source: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Referentiel {
    pub schema_version: u32,
    pub marqueurs_widget: Vec<String>,
    #[serde(default)]
    pub prestataires: Vec<Prestataire>,
    pub controles: Vec<Controle>,
}

impl Referentiel {
    /// Le référentiel livré avec la crate (`controles.toml`).
    pub fn integre() -> Result<Self, ErreurAudit> {
        Self::charger(CONTROLES)
    }

    pub fn charger(source: &str) -> Result<Self, ErreurAudit> {
        let referentiel: Self = toml::from_str(source)?;
        let refus = |message: String| Err(ErreurAudit::Referentiel(message));
        if referentiel.schema_version != 1 {
            return refus("version de schéma non prise en charge".into());
        }
        let mut ids = HashSet::new();
        for controle in &referentiel.controles {
            if !controle.id.starts_with("ia.") || !ids.insert(&controle.id) {
                return refus(format!(
                    "identifiant non qualifié ou répété : {}",
                    controle.id
                ));
            }
            if controle.source.trim().is_empty() {
                return refus(format!("source absente : {}", controle.id));
            }
        }
        for p in &referentiel.prestataires {
            if p.hotes.is_empty() || p.source.trim().is_empty() {
                return refus(format!("prestataire sans hôte ou sans source : {}", p.nom));
            }
        }
        Ok(referentiel)
    }
}

/// Ce qui a été collecté d'une page : URL finale, HTML reçu, URL des requêtes de la capture.
#[derive(Debug, Clone, Copy)]
pub struct Page<'a> {
    pub url: &'a str,
    pub html: &'a str,
    pub requetes: &'a [String],
}

/// Qualification proposée au regard de l'art. 50 AI Act, à confirmer par un humain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Widget d'un prestataire connu : le site l'intègre.
    Deployeur,
    /// Aucun prestataire tiers : assistant probablement développé pour le site.
    FournisseurProbable,
    /// Ressources d'un tiers que le référentiel ne connaît pas.
    Indetermine,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Verdict {
    pub controle: String,
    /// Toujours `NeedsReview` : niveau Assisté.
    pub statut: CriterionStatus,
    pub constat: String,
    pub prestataire: Option<String>,
    pub role: Role,
    /// Éléments lus dans la page, tels quels.
    pub observe: Vec<String>,
    /// SHA-256 de la page lue (R4).
    pub empreinte_page: String,
}

pub struct AuditeurAssistantsIa;

struct Detection {
    prestataire: Option<String>,
    role: Role,
    preuves: Vec<String>,
    /// Iframes du widget sans `title` ni `aria-label`.
    iframes_sans_titre: Vec<String>,
}

fn hote_de(url: &str, base: &Url) -> Option<String> {
    base.join(url).ok()?.host_str().map(str::to_lowercase)
}

fn hote_couvert(hote: &str, hotes: &[String]) -> bool {
    hotes
        .iter()
        .any(|h| hote == h || hote.ends_with(&format!(".{h}")))
}

impl AuditeurAssistantsIa {
    /// Trois verdicts (prestataire, mention, accessibilité) si un widget est détecté, aucun sinon.
    pub fn auditer(
        referentiel: &Referentiel,
        page: &Page<'_>,
    ) -> Result<Vec<Verdict>, ErreurAudit> {
        let base = Url::parse(page.url)?;
        let texte = std::cell::RefCell::new(String::new());
        let elements = std::cell::RefCell::new(Vec::<(String, Vec<(String, String)>)>::new());
        rewrite_str(
            page.html,
            RewriteStrSettings {
                element_content_handlers: vec![
                    element!("*", |el| {
                        let attrs = el
                            .attributes()
                            .iter()
                            .map(|a| (a.name(), a.value()))
                            .collect();
                        elements.borrow_mut().push((el.tag_name(), attrs));
                        Ok(())
                    }),
                    text!("*", |t| {
                        if t.text_type() == lol_html::html_content::TextType::Data {
                            texte.borrow_mut().push_str(t.as_str());
                            if t.last_in_text_node() {
                                texte.borrow_mut().push(' ');
                            }
                        }
                        Ok(())
                    }),
                ],
                ..RewriteStrSettings::default()
            },
        )
        .map_err(|e| ErreurAudit::Html(e.to_string()))?;
        let (texte, elements) = (texte.into_inner(), elements.into_inner());

        let detection = Self::detecter(referentiel, page, &base, &elements);
        let Some(detection) = detection else {
            return Ok(Vec::new());
        };
        let empreinte = Sha256::digest(
            [
                page.url.as_bytes(),
                b"\n",
                page.html.as_bytes(),
                b"\n",
                page.requetes.join("\n").as_bytes(),
            ]
            .concat(),
        )
        .iter()
        .map(|o| format!("{o:02x}"))
        .collect::<String>();

        let mut verdicts = Vec::new();
        for controle in &referentiel.controles {
            let (constat, observe) = match &controle.regle {
                Regle::Prestataire => (
                    Self::constat_prestataire(&detection),
                    detection.preuves.clone(),
                ),
                Regle::Mention { phrases } => Self::mention(&detection, &texte, phrases),
                Regle::AccessibiliteWidget => Self::accessibilite(&detection),
            };
            verdicts.push(Verdict {
                controle: controle.id.clone(),
                statut: CriterionStatus::NeedsReview,
                constat,
                prestataire: detection.prestataire.clone(),
                role: detection.role,
                observe,
                empreinte_page: empreinte.clone(),
            });
        }
        Ok(verdicts)
    }

    fn detecter(
        referentiel: &Referentiel,
        page: &Page<'_>,
        base: &Url,
        elements: &[(String, Vec<(String, String)>)],
    ) -> Option<Detection> {
        let site = base.host_str().map(str::to_lowercase);
        let mut urls: Vec<String> = page.requetes.to_vec();
        let mut marque: Vec<String> = Vec::new();
        let mut iframes = Vec::new();
        for (balise, attrs) in elements {
            let src = attrs
                .iter()
                .find(|(n, _)| n == "src")
                .map(|(_, v)| v.as_str());
            if matches!(balise.as_str(), "script" | "iframe") {
                urls.extend(src.map(str::to_owned));
            }
            let marqueur = attrs
                .iter()
                .filter(|(n, _)| {
                    matches!(n.as_str(), "id" | "class" | "src") || n.starts_with("data-")
                })
                .find(|(_, v)| {
                    referentiel
                        .marqueurs_widget
                        .iter()
                        .any(|m| v.to_lowercase().contains(m))
                });
            if let Some((n, v)) = marqueur {
                marque.push(format!("<{balise} {n}=\"{v}\">"));
            }
            if balise == "iframe" {
                let titre = attrs.iter().any(|(n, v)| {
                    matches!(n.as_str(), "title" | "aria-label") && !v.trim().is_empty()
                });
                iframes.push((src.map(str::to_owned), titre, marque.last().cloned()));
            }
        }
        let hotes: Vec<String> = urls.iter().filter_map(|u| hote_de(u, base)).collect();

        let connu = referentiel.prestataires.iter().find_map(|p| {
            hotes
                .iter()
                .find(|h| hote_couvert(h, &p.hotes))
                .map(|h| (p, h.clone()))
        });
        let est_widget = |src: &Option<String>, marque: &Option<String>| {
            marque.is_some()
                || src
                    .as_deref()
                    .and_then(|s| hote_de(s, base))
                    .is_some_and(|h| {
                        referentiel
                            .prestataires
                            .iter()
                            .any(|p| hote_couvert(&h, &p.hotes))
                    })
        };
        let iframes_sans_titre: Vec<String> = iframes
            .iter()
            .filter(|(src, titre, marque)| !titre && est_widget(src, marque))
            .map(|(src, _, _)| {
                format!(
                    "iframe sans titre : {}",
                    src.as_deref().unwrap_or("sans src")
                )
            })
            .collect();

        if let Some((p, hote)) = connu {
            return Some(Detection {
                prestataire: Some(p.nom.clone()),
                role: Role::Deployeur,
                preuves: vec![format!(
                    "hôte {hote} (prestataire {}, source {})",
                    p.nom, p.source
                )],
                iframes_sans_titre,
            });
        }
        let avec_marqueur = |u: &&String| {
            let u = u.to_lowercase();
            referentiel.marqueurs_widget.iter().any(|m| u.contains(m))
        };
        marque.extend(
            page.requetes
                .iter()
                .filter(avec_marqueur)
                .map(|u| format!("requête {u}")),
        );
        if marque.is_empty() {
            return None;
        }
        // Tiers : une URL qui porte un marqueur de widget et vient d'un autre hôte que le site.
        let tiers: Vec<String> = urls
            .iter()
            .filter(avec_marqueur)
            .filter_map(|u| hote_de(u, base))
            .filter(|h| Some(h) != site.as_ref())
            .collect();
        let role = if tiers.is_empty() {
            Role::FournisseurProbable
        } else {
            Role::Indetermine
        };
        marque.extend(tiers.into_iter().map(|h| format!("ressource tierce : {h}")));
        Some(Detection {
            prestataire: None,
            role,
            preuves: marque,
            iframes_sans_titre,
        })
    }

    fn constat_prestataire(d: &Detection) -> String {
        let (qui, role) = match (&d.prestataire, d.role) {
            (Some(p), _) => (
                format!("widget du prestataire {p}"),
                "déployeur (AI Act art. 3)",
            ),
            (None, Role::FournisseurProbable) => (
                "widget sans ressource tierce".into(),
                "fournisseur probable (assistant propre au site)",
            ),
            (None, _) => (
                "widget d'un prestataire non référencé".into(),
                "indéterminé",
            ),
        };
        format!(
            "{qui} ; rôle proposé : {role}, à qualifier compte par compte, sous réserve du juriste"
        )
    }

    fn mention(d: &Detection, texte: &str, phrases: &[String]) -> (String, Vec<String>) {
        let bas = texte.to_lowercase();
        let observe: Vec<String> = phrases
            .iter()
            .filter_map(|p| {
                let debut = bas.find(p.as_str())?;
                // Les index viennent de `bas` : on ne coupe jamais un caractère de `texte`.
                let (a, b) = (
                    debut.saturating_sub(40),
                    (debut + p.len() + 40).min(bas.len()),
                );
                Some(format!("…{}…", bas.get(a..b).unwrap_or(p).trim()))
            })
            .collect();
        let constat = if !observe.is_empty() {
            "mention d'IA trouvée dans le HTML reçu : vérifier qu'elle est visible, claire et lisible avant la première interaction (art. 50 § 5)".to_owned()
        } else if d.role == Role::FournisseurProbable {
            "aucune mention d'IA dans le HTML reçu ; compte fournisseur probable : manquement probable à l'art. 50 § 1, à confirmer sur le widget rendu, sous réserve du juriste".to_owned()
        } else {
            "aucune mention d'IA dans le HTML reçu ; la mention est l'obligation du fournisseur (art. 50 § 1), pas un manquement du compte déployeur : vérifier le widget rendu, sous réserve du juriste".to_owned()
        };
        (constat, observe)
    }

    fn accessibilite(d: &Detection) -> (String, Vec<String>) {
        let reste = "le widget injecté à l'exécution se teste sur le rendu (nom accessible du lanceur, clavier, focus, contraste)";
        let constat = if d.iframes_sans_titre.is_empty() {
            format!("aucun défaut lisible dans le HTML reçu ; {reste}")
        } else {
            format!("iframe du widget sans titre (RGAA 2.1) ; {reste}")
        };
        (constat, d.iframes_sans_titre.clone())
    }
}
