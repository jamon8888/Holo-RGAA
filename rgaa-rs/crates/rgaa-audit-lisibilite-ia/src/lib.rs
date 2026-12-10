//! Lisibilité par les moteurs IA (F-AUD-6, volet robots) : pour chaque robot déclaré dans
//! `controles.toml`, les pages auditées lui sont-elles autorisées par `robots.txt` ?
//!
//! Crate à part, comme `rgaa-collecteur-depot` à l'égard du réseau : l'auditeur lit la preuve
//! de `CollecteurDomaine::collecter_robots` et ne fait aucune requête ni appel LLM. Il dit ce
//! que les règles publiées demandent, pas ce que les robots font ni ce que le pare-feu bloque.

use std::collections::HashMap;
use std::sync::OnceLock;

use indexmap::IndexMap;
use rgaa_collecteur_domaine::{CollecteError, CollecteRobots, Lecture, ReponseRobots};
use rgaa_core::CriterionStatus;
use rgaa_spider::RobotsTxt;
use serde::{Deserialize, Serialize};
use url::{Position, Url};

const DONNEES: &str = include_str!("../controles.toml");

#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    #[error("contrôles illisibles : {0}")]
    Controles(String),
    #[error("l'empreinte de la collecte ne correspond pas à sa preuve")]
    EmpreinteIncoherente,
    #[error("empreinte de la collecte : {0}")]
    Collecte(#[from] CollecteError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Automatisation {
    Automatique,
    Assiste,
    Irreductible,
}

/// Ce que l'éditeur dit faire de ce robot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Usage {
    Entrainement,
    Recherche,
    DemandeUtilisateur,
    JeuDeDonnees,
    /// Jeton qui ne visite rien : il règle l'usage de pages lues par un autre robot.
    Controle,
}

/// Un contrôle tel que déclaré dans `controles.toml`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Controle {
    pub id: String,
    pub robot: String,
    pub editeur: String,
    pub usage: Usage,
    pub source: String,
    pub consulte_le: String,
    pub capture: String,
    pub automatisation: Automatisation,
    pub reserve: Option<String>,
}

#[derive(Deserialize)]
struct Fichier {
    controles: Vec<Controle>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Acces {
    Autorise,
    Bloque,
    /// Le fichier n'a pas pu être lu : ni autorisé, ni bloqué.
    Inconnu,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PageAcces {
    pub url: String,
    pub acces: Acces,
    pub motif: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Verdict {
    pub controle: String,
    pub robot: String,
    pub editeur: String,
    pub usage: Usage,
    pub statut: CriterionStatus,
    pub libelle: String,
    pub source: String,
    pub automatisation: Automatisation,
    pub pages: Vec<PageAcces>,
    /// `CollecteRobots::sha256` : la preuve sur laquelle repose ce verdict.
    pub empreinte_collecte: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rapport {
    pub empreinte_collecte: String,
    /// Dans l'ordre de déclaration des contrôles.
    pub verdicts: IndexMap<String, Verdict>,
}

/// Un `robots.txt` prêt à interroger : des règles, ou la même issue pour toutes les pages.
enum Regles {
    Lues(RobotsTxt),
    Toutes(Acces, String),
}

impl Regles {
    /// RFC 9309 §2.3.1 : ce que vaut la réponse obtenue.
    fn depuis(reponse: &Lecture<ReponseRobots>) -> Self {
        let reponse = match reponse {
            Lecture::Lue(reponse) => reponse,
            Lecture::Echec(raison) => {
                return Self::Toutes(Acces::Inconnu, format!("robots.txt non lu : {raison}"))
            }
            Lecture::NonApplicable => {
                return Self::Toutes(Acces::Inconnu, "robots.txt non lu".into())
            }
        };
        let statut = reponse.statut;
        match statut {
            200..=299 => Self::Lues(RobotsTxt::lire(&reponse.contenu)),
            // Un refus ou une limite de débit peut ne viser que notre collecteur.
            401 | 403 | 429 => Self::Toutes(
                Acces::Inconnu,
                format!("robots.txt refusé à notre collecteur (HTTP {statut})"),
            ),
            300..=499 => Self::Toutes(
                Acces::Autorise,
                format!("robots.txt indisponible (HTTP {statut}) : aucune restriction (RFC 9309 §2.3.1.2 et §2.3.1.3)"),
            ),
            500..=599 => Self::Toutes(
                Acces::Bloque,
                format!("robots.txt injoignable (HTTP {statut}) : tout est interdit (RFC 9309 §2.3.1.4)"),
            ),
            _ => Self::Toutes(Acces::Inconnu, format!("robots.txt : HTTP {statut}")),
        }
    }

    fn acces(&self, robot: &str, page: &Url) -> (Acces, String) {
        match self {
            Self::Toutes(acces, motif) => (*acces, motif.clone()),
            Self::Lues(robots) => {
                let decision =
                    robots.decider(robot, &page[Position::BeforePath..Position::AfterQuery]);
                let acces = if decision.autorise {
                    Acces::Autorise
                } else {
                    Acces::Bloque
                };
                let motif = match (decision.groupe, decision.regle) {
                    (Some(groupe), Some(regle)) => format!("« {regle} » du groupe « {groupe} »"),
                    (Some(groupe), None) => {
                        format!("aucune règle du groupe « {groupe} » ne vise la page")
                    }
                    (None, _) => "aucun groupe ne vise ce robot".into(),
                };
                (acces, motif)
            }
        }
    }
}

pub struct LisibiliteIaAuditor;

impl LisibiliteIaAuditor {
    /// Les robots déclarés dans `controles.toml`.
    pub fn controles() -> Result<&'static [Controle], AuditError> {
        static CONTROLES: OnceLock<Result<Vec<Controle>, String>> = OnceLock::new();
        CONTROLES
            .get_or_init(|| {
                toml::from_str::<Fichier>(DONNEES)
                    .map(|f| f.controles)
                    .map_err(|e| e.to_string())
            })
            .as_ref()
            .map(Vec::as_slice)
            .map_err(|e| AuditError::Controles(e.clone()))
    }

    /// Un verdict par robot. Refuse une collecte dont l'empreinte ne correspond pas à sa preuve.
    pub fn auditer(collecte: &CollecteRobots) -> Result<Rapport, AuditError> {
        if collecte.preuve.sha256()? != collecte.sha256 {
            return Err(AuditError::EmpreinteIncoherente);
        }
        let fichiers: HashMap<&str, Regles> = collecte
            .preuve
            .fichiers
            .iter()
            .map(|f| (f.url.as_str(), Regles::depuis(&f.reponse)))
            .collect();
        let mut verdicts = IndexMap::new();
        for controle in Self::controles()? {
            let pages: Vec<PageAcces> = collecte
                .preuve
                .pages
                .iter()
                .map(|page| {
                    let url = Url::parse(page).ok();
                    let regles = url.as_ref().and_then(|url| {
                        let robots = url.join("/robots.txt").ok()?;
                        Some((fichiers.get(robots.as_str())?, url))
                    });
                    let (acces, motif) = match regles {
                        Some((regles, url)) => regles.acces(&controle.robot, url),
                        None => (Acces::Inconnu, "aucun robots.txt collecté".into()),
                    };
                    PageAcces {
                        url: page.clone(),
                        acces,
                        motif,
                    }
                })
                .collect();
            let (statut, libelle) = conclure(controle, &pages);
            verdicts.insert(
                controle.id.clone(),
                Verdict {
                    controle: controle.id.clone(),
                    robot: controle.robot.clone(),
                    editeur: controle.editeur.clone(),
                    usage: controle.usage,
                    statut,
                    libelle,
                    source: controle.source.clone(),
                    automatisation: controle.automatisation,
                    pages,
                    empreinte_collecte: collecte.sha256.clone(),
                },
            );
        }
        Ok(Rapport {
            empreinte_collecte: collecte.sha256.clone(),
            verdicts,
        })
    }
}

/// Une page bloquée suffit ; sinon une page non lue empêche de conclure à l'autorisation.
fn conclure(controle: &Controle, pages: &[PageAcces]) -> (CriterionStatus, String) {
    let robot = &controle.robot;
    let total = pages.len();
    let compter = |acces: Acces| pages.iter().filter(|p| p.acces == acces).count();
    let (bloquees, inconnues) = (compter(Acces::Bloque), compter(Acces::Inconnu));
    if bloquees > 0 {
        let constat = format!("{robot} : bloqué par robots.txt sur {bloquees} page(s) sur {total}");
        return match &controle.reserve {
            Some(reserve) => (
                CriterionStatus::NeedsReview,
                format!("{constat} ; {reserve}"),
            ),
            None => (CriterionStatus::Fail, constat),
        };
    }
    if inconnues > 0 || total == 0 {
        return (
            CriterionStatus::NeedsReview,
            format!("{robot} : accès non établi sur {inconnues} page(s) sur {total}"),
        );
    }
    (
        CriterionStatus::Pass,
        format!("{robot} : autorisé par robots.txt sur les {total} page(s) auditées"),
    )
}
