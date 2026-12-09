//! Auditeur de délivrabilité (F-AUD-2) : SPF, DMARC et MX d'une collecte du domaine.
//!
//! Crate à part, comme `rgaa-audit-traceurs` : un auditeur de domaine consomme la preuve d'un
//! collecteur sans l'obtenir lui-même, et le collecteur (réseau) reste sans verdict. Aucun
//! appel réseau, aucun LLM.
//!
//! Les contrôles sont déclarés dans `controles.toml` (F-REF-1) : identifiant, source (RFC),
//! seuils, niveau d'automatisation, et pour chaque statut qui dépend d'une valeur lue, la RFC qui
//! l'établit. Chaque verdict porte l'empreinte de la collecte (F-MES-3).
//!
//! Une lecture `Echec` donne « à revoir », jamais une absence ; `NonApplicable` reste non
//! applicable. Un MX nul (RFC 7505) rend `deliv.mx.present` non applicable.

mod spf;

use std::collections::HashSet;
use std::sync::OnceLock;

use indexmap::IndexMap;
use rgaa_collecteur_domaine::{Collecte, CollecteError, Lecture, Mx, Preuve};
use rgaa_core::CriterionStatus;
use serde::{Deserialize, Serialize};
use url::Url;

const DONNEES: &str = include_str!("../controles.toml");

#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    #[error("contrôles illisibles : {0}")]
    Controles(String),
    #[error("contrôle déclaré sans mise en œuvre : {0}")]
    ControleSansCode(String),
    #[error("contrôle {controle} : statut « {cle} » ou seuil non déclaré")]
    NonDeclare { controle: String, cle: String },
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

/// Statut conclu quand une valeur lue a une source propre.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reponse {
    pub statut: CriterionStatus,
    pub source: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seuil {
    pub nom: String,
    pub valeur: u32,
    pub source: String,
}

/// Un contrôle tel que déclaré dans `controles.toml`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Controle {
    pub id: String,
    pub source: String,
    pub capture: String,
    pub automatisation: Automatisation,
    #[serde(default)]
    pub seuils: Vec<Seuil>,
    #[serde(default)]
    pub statuts: IndexMap<String, Reponse>,
}

#[derive(Deserialize)]
struct Fichier {
    controles: Vec<Controle>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Verdict {
    pub controle: String,
    pub statut: CriterionStatus,
    pub libelle: String,
    /// RFC du contrôle, reprise des données.
    pub source: String,
    pub automatisation: Automatisation,
    /// `Collecte::sha256` : la preuve sur laquelle repose ce verdict.
    pub empreinte_collecte: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rapport {
    pub empreinte_collecte: String,
    /// Dans l'ordre de déclaration des contrôles.
    pub verdicts: IndexMap<String, Verdict>,
}

type Conclusion = (CriterionStatus, String);

/// Sortie anticipée d'une évaluation : un verdict déjà conclu, ou une erreur de déclaration.
enum Sortie {
    Verdict(Conclusion),
    Erreur(AuditError),
}

impl From<AuditError> for Sortie {
    fn from(erreur: AuditError) -> Self {
        Self::Erreur(erreur)
    }
}

type Evaluation = Result<Conclusion, Sortie>;

impl Controle {
    fn non_declare(&self, cle: &str) -> Sortie {
        AuditError::NonDeclare {
            controle: self.id.clone(),
            cle: cle.to_owned(),
        }
        .into()
    }

    fn reponse(&self, cle: &str) -> Result<&Reponse, Sortie> {
        self.statuts.get(cle).ok_or_else(|| self.non_declare(cle))
    }

    fn seuil(&self, nom: &str) -> Result<&Seuil, Sortie> {
        let seuil = self.seuils.iter().find(|s| s.nom == nom);
        seuil.ok_or_else(|| self.non_declare(nom))
    }
}

pub struct DelivrabiliteAuditor;

impl DelivrabiliteAuditor {
    /// Les contrôles déclarés dans `controles.toml`.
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

    /// Un verdict par contrôle. Refuse une collecte dont l'empreinte ne correspond pas à sa preuve.
    pub fn auditer(collecte: &Collecte) -> Result<Rapport, AuditError> {
        if collecte.preuve.sha256()? != collecte.sha256 {
            return Err(AuditError::EmpreinteIncoherente);
        }
        let mut verdicts = IndexMap::new();
        for controle in Self::controles()? {
            let evaluer = mise_en_oeuvre(&controle.id)
                .ok_or_else(|| AuditError::ControleSansCode(controle.id.clone()))?;
            let (statut, libelle) = match evaluer(controle, &collecte.preuve) {
                Ok(conclusion) | Err(Sortie::Verdict(conclusion)) => conclusion,
                Err(Sortie::Erreur(erreur)) => return Err(erreur),
            };
            verdicts.insert(
                controle.id.clone(),
                Verdict {
                    controle: controle.id.clone(),
                    statut,
                    libelle,
                    source: controle.source.clone(),
                    automatisation: controle.automatisation,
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

fn mise_en_oeuvre(id: &str) -> Option<fn(&Controle, &Preuve) -> Evaluation> {
    Some(match id {
        "deliv.spf.present" => spf_present,
        "deliv.spf.unique" => spf_unique,
        "deliv.spf.syntaxe" => spf_syntaxe,
        "deliv.spf.mecanisme-final" => spf_mecanisme_final,
        "deliv.spf.recherches-dns" => spf_recherches_dns,
        "deliv.dmarc.present" => dmarc_present,
        "deliv.dmarc.politique" => dmarc_politique,
        "deliv.dmarc.rua" => dmarc_rua,
        "deliv.mx.present" => mx_present,
        _ => return None,
    })
}

fn verdict(statut: CriterionStatus, libelle: impl Into<String>) -> Evaluation {
    Ok((statut, libelle.into()))
}

/// Les enregistrements lus ; une lecture non applicable ou en échec conclut à la place.
fn lus<T>(lecture: &Lecture<Vec<T>>) -> Result<&[T], Sortie> {
    match lecture {
        Lecture::Lue(valeurs) => Ok(valeurs),
        Lecture::NonApplicable => Err(Sortie::Verdict((
            CriterionStatus::NotApplicable,
            "pas de nom de domaine (URL à adresse IP)".into(),
        ))),
        Lecture::Echec(raison) => Err(Sortie::Verdict((
            CriterionStatus::NeedsReview,
            format!("lecture DNS impossible, à revoir : {raison}"),
        ))),
    }
}

/// L'enregistrement quand il y en a exactement un ; sinon les contrôles de contenu ne s'appliquent pas.
fn unique<'a>(lecture: &'a Lecture<Vec<String>>, nom: &str) -> Result<&'a str, Sortie> {
    match lus(lecture)? {
        [seul] => Ok(seul),
        autres => Err(Sortie::Verdict((
            CriterionStatus::NotApplicable,
            format!(
                "{} enregistrement(s) {nom} : voir le contrôle de présence ou d'unicité",
                autres.len()
            ),
        ))),
    }
}

fn spf_present(_: &Controle, preuve: &Preuve) -> Evaluation {
    match lus(&preuve.spf)?.len() {
        0 => verdict(
            CriterionStatus::Fail,
            "aucun enregistrement SPF : résultat « none » (RFC 7208 §4.5)",
        ),
        _ => verdict(CriterionStatus::Pass, "enregistrement SPF publié"),
    }
}

fn spf_unique(_: &Controle, preuve: &Preuve) -> Evaluation {
    match lus(&preuve.spf)?.len() {
        0 => verdict(CriterionStatus::NotApplicable, "aucun enregistrement SPF"),
        1 => verdict(CriterionStatus::Pass, "un seul enregistrement SPF"),
        n => verdict(
            CriterionStatus::Fail,
            format!("{n} enregistrements SPF : « permerror » (RFC 7208 §4.5)"),
        ),
    }
}

/// Le SPF unique, ou `Err` quand il manque ou que sa syntaxe est invalide.
fn spf_lu(preuve: &Preuve) -> Result<spf::Spf, Sortie> {
    match spf::analyser(unique(&preuve.spf, "SPF")?) {
        Ok(spf) => Ok(spf),
        Err(_) => Err(Sortie::Verdict((
            CriterionStatus::NotApplicable,
            "syntaxe SPF invalide : voir deliv.spf.syntaxe".into(),
        ))),
    }
}

fn spf_syntaxe(_: &Controle, preuve: &Preuve) -> Evaluation {
    match spf::analyser(unique(&preuve.spf, "SPF")?) {
        Ok(_) => verdict(CriterionStatus::Pass, "syntaxe SPF valide (RFC 7208 §12)"),
        Err(raison) => verdict(
            CriterionStatus::Fail,
            format!("{raison} : « permerror » (RFC 7208 §4.6)"),
        ),
    }
}

fn spf_mecanisme_final(controle: &Controle, preuve: &Preuve) -> Evaluation {
    let spf = spf_lu(preuve)?;
    let (cle, terme) = match (spf.final_all, spf.redirect) {
        (Some(q), _) => (q.to_string(), format!("`{q}all`")),
        (None, true) => ("redirect".into(), "`redirect`, sans `all`".into()),
        (None, false) => ("absent".into(), "aucun `all` ni `redirect`".into()),
    };
    let reponse = controle.reponse(&cle)?;
    verdict(
        reponse.statut.clone(),
        format!("mécanisme final : {terme} ({})", reponse.source),
    )
}

fn spf_recherches_dns(controle: &Controle, preuve: &Preuve) -> Evaluation {
    let spf = spf_lu(preuve)?;
    let limite = controle.seuil("recherches_dns_max")?;
    let n = spf.recherches;
    if n > limite.valeur {
        verdict(
            CriterionStatus::Fail,
            format!(
                "{n} recherches DNS, limite {} ({})",
                limite.valeur, limite.source
            ),
        )
    } else if spf.imbrique {
        verdict(
            CriterionStatus::NeedsReview,
            format!(
                "au moins {n} recherche(s) DNS sur {} ; les enregistrements visés par include ou \
                 redirect ne sont pas collectés, à revoir",
                limite.valeur
            ),
        )
    } else {
        verdict(
            CriterionStatus::Pass,
            format!(
                "{n} recherche(s) DNS sur {} ({})",
                limite.valeur, limite.source
            ),
        )
    }
}

fn dmarc_present(_: &Controle, preuve: &Preuve) -> Evaluation {
    match lus(&preuve.dmarc)?.len() {
        0 => verdict(
            CriterionStatus::Fail,
            "aucun enregistrement DMARC à `_dmarc.<domaine>`",
        ),
        1 => verdict(CriterionStatus::Pass, "enregistrement DMARC publié"),
        n => verdict(
            CriterionStatus::Fail,
            format!("{n} enregistrements DMARC, tous écartés (RFC 9989 §4.10)"),
        ),
    }
}

/// Valeur d'une balise `nom=valeur` de l'enregistrement (la première, `v` exclue).
fn balise<'a>(enregistrement: &'a str, nom: &str) -> Option<&'a str> {
    enregistrement
        .split(';')
        .skip(1)
        .filter_map(|b| b.split_once('='))
        .find(|(cle, _)| cle.trim() == nom)
        .map(|(_, valeur)| valeur.trim())
}

/// L'enregistrement DMARC unique, refusé en entier si une balise y est répétée.
fn dmarc_unique(preuve: &Preuve) -> Result<&str, Sortie> {
    let enregistrement = unique(&preuve.dmarc, "DMARC")?;
    let mut noms = HashSet::new();
    let balises = enregistrement.split(';').filter_map(|b| b.split_once('='));
    for (nom, _) in balises {
        if !noms.insert(nom.trim()) {
            return Err(Sortie::Verdict((
                CriterionStatus::Fail,
                format!(
                    "balise `{}` répétée : liste de balises invalide (RFC 6376 §3.2)",
                    nom.trim()
                ),
            )));
        }
    }
    Ok(enregistrement)
}

fn dmarc_politique(controle: &Controle, preuve: &Preuve) -> Evaluation {
    let enregistrement = dmarc_unique(preuve)?;
    let politique = balise(enregistrement, "p").map(str::to_ascii_lowercase);
    let mut cle = match politique.as_deref() {
        Some(p @ ("none" | "quarantine" | "reject")) => p,
        Some(_) => "invalide",
        None => "absent",
    };
    if balise(enregistrement, "t").is_some_and(|t| t.eq_ignore_ascii_case("y"))
        && matches!(cle, "quarantine" | "reject")
    {
        cle = "test";
    }
    let reponse = controle.reponse(cle)?;
    verdict(
        reponse.statut.clone(),
        format!("politique « {cle} » ({})", reponse.source),
    )
}

fn dmarc_rua(_: &Controle, preuve: &Preuve) -> Evaluation {
    let enregistrement = dmarc_unique(preuve)?;
    let Some(rua) = balise(enregistrement, "rua") else {
        return verdict(
            CriterionStatus::Fail,
            "pas de `rua` : aucun rapport agrégé n'est produit (RFC 9989 §4.7)",
        );
    };
    // `!taille` est une syntaxe obsolète que RFC 9989 §4.8 demande d'ignorer.
    let valides = rua
        .split(',')
        .filter(|uri| Url::parse(uri.trim().split('!').next().unwrap_or_default()).is_ok())
        .count();
    if valides == 0 {
        verdict(
            CriterionStatus::Fail,
            "`rua` sans URI de rapport valide (RFC 9989 §4.10.1)",
        )
    } else {
        verdict(
            CriterionStatus::Pass,
            format!("{valides} URI de rapport agrégé"),
        )
    }
}

fn mx_present(_: &Controle, preuve: &Preuve) -> Evaluation {
    let mx = lus(&preuve.mx)?;
    let nul = |m: &Mx| m.serveur == ".";
    match mx {
        [] => verdict(
            CriterionStatus::Fail,
            "aucun MX ; sans MX, un MTA tente l'adresse du domaine (RFC 5321 §5.1), à vérifier \
             si le domaine reçoit du courrier",
        ),
        [seul] if nul(seul) => verdict(
            CriterionStatus::NotApplicable,
            "MX nul : le domaine déclare ne recevoir aucun courrier (RFC 7505 §3)",
        ),
        _ if mx.iter().any(nul) => verdict(
            CriterionStatus::Fail,
            "MX nul accompagné d'autres MX, interdit (RFC 7505 §3)",
        ),
        _ => verdict(CriterionStatus::Pass, format!("{} MX publié(s)", mx.len())),
    }
}
