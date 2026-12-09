//! Auditeur de contenu (F-AUD-11) : obsolescence, doublons, lisibilité.
//!
//! Niveau **Assisté** (`GLOSSARY.md`) : chaque constat est une proposition rendue en
//! `review`, jamais un `pass` ni un `fail`, avec sa preuve (pages, extrait, mesure, empreinte
//! du texte lu, F-MES-3) et sa **famille de preuve**, l'unité à laquelle la calibration humaine
//! (comptes dorés) le rattachera.
//!
//! Les contrôles, leurs seuils et les mentions périmées sont déclarés dans `controles.toml`
//! (F-REF-1). Aucun appel réseau, aucun LLM : l'auditeur lit le texte de pages déjà collectées,
//! et l'année de référence est un paramètre, pour que le résultat soit reproductible.

use std::sync::OnceLock;

use rgaa_analysis_text::similarite::{jetons, normaliser, tronquer};
use rgaa_core::CriterionStatus;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const DONNEES: &str = include_str!("../controles.toml");
const LONGUEUR_EXTRAIT: usize = 200;

#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    #[error("contrôles illisibles : {0}")]
    Controles(String),
    #[error("contrôle déclaré sans mise en œuvre : {0}")]
    ControleSansCode(String),
    #[error("contrôle {controle} : seuil « {seuil} » non déclaré")]
    SeuilNonDeclare { controle: String, seuil: String },
}

/// Seul niveau admis ici : un contrôle de contenu est un jugement (PRD DC-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Automatisation {
    Assiste,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seuil {
    pub nom: String,
    pub valeur: f64,
    pub source: String,
}

/// Produit ou service arrêté, avec l'année de sa fin et la source qui la date.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mention {
    pub terme: String,
    pub fin: i32,
    pub source: String,
}

/// Un contrôle tel que déclaré dans `controles.toml`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Controle {
    pub id: String,
    /// Famille de preuve, pour la calibration.
    pub famille: String,
    pub source: String,
    pub automatisation: Automatisation,
    #[serde(default)]
    pub seuils: Vec<Seuil>,
    #[serde(default)]
    pub mentions: Vec<Mention>,
}

impl Controle {
    fn seuil(&self, nom: &str) -> Result<f64, AuditError> {
        self.seuils
            .iter()
            .find(|s| s.nom == nom)
            .map(|s| s.valeur)
            .ok_or_else(|| AuditError::SeuilNonDeclare {
                controle: self.id.clone(),
                seuil: nom.to_owned(),
            })
    }
}

#[derive(Deserialize)]
struct Fichier {
    controles: Vec<Controle>,
}

/// Texte visible d'une page collectée.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub url: String,
    pub texte: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Mesure {
    pub nom: String,
    pub valeur: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Preuve {
    /// Une page, ou deux pour un doublon.
    pub pages: Vec<String>,
    /// `sha256` du texte de chaque page, dans le même ordre.
    pub empreintes: Vec<String>,
    pub extrait: String,
    pub mesure: Mesure,
}

/// Une proposition à revoir.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Constat {
    pub controle: String,
    pub famille: String,
    /// Toujours `NeedsReview` : niveau Assisté.
    pub statut: CriterionStatus,
    pub automatisation: Automatisation,
    pub proposition: String,
    pub source: String,
    pub preuve: Preuve,
}

pub struct ContenuAuditor;

impl ContenuAuditor {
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

    /// Les constats, contrôle par contrôle dans l'ordre de déclaration, puis page par page.
    /// `annee_reference` est l'année de l'audit, passée explicitement (aucune horloge lue).
    pub fn auditer(pages: &[Page], annee_reference: i32) -> Result<Vec<Constat>, AuditError> {
        let mut constats = Vec::new();
        for controle in Self::controles()? {
            let trouves = match controle.id.as_str() {
                "contenu.obsolescence.annees" => annees(controle, pages, annee_reference)?,
                "contenu.obsolescence.mentions" => mentions(controle, pages, annee_reference),
                "contenu.doublons" => doublons(controle, pages)?,
                "contenu.lisibilite" => lisibilite(controle, pages)?,
                _ => return Err(AuditError::ControleSansCode(controle.id.clone())),
            };
            constats.extend(trouves.into_iter().map(|(proposition, preuve)| Constat {
                controle: controle.id.clone(),
                famille: controle.famille.clone(),
                statut: CriterionStatus::NeedsReview,
                automatisation: controle.automatisation,
                proposition,
                source: controle.source.clone(),
                preuve,
            }));
        }
        Ok(constats)
    }
}

type Trouve = (String, Preuve);

fn empreinte(texte: &str) -> String {
    format!("{:x}", Sha256::digest(texte.as_bytes()))
}

fn preuve(page: &Page, extrait: String, nom: &str, valeur: f64) -> Preuve {
    Preuve {
        pages: vec![page.url.clone()],
        empreintes: vec![empreinte(&page.texte)],
        extrait,
        mesure: Mesure {
            nom: nom.to_owned(),
            valeur,
        },
    }
}

/// Extrait autour de la première occurrence en mot entier de `terme` (casse ignorée), tiré du
/// texte d'origine.
fn extrait_autour(texte: &str, terme: &str) -> String {
    let minuscules = texte.to_lowercase();
    let Some(octet) = position(&minuscules, &terme.to_lowercase()) else {
        return tronquer(texte, LONGUEUR_EXTRAIT);
    };
    // La mise en minuscules peut changer la longueur (« İ ») : recompter sur le texte d'origine.
    let mut lus = 0;
    let debut = texte
        .chars()
        .take_while(|c| {
            lus += c.to_lowercase().map(char::len_utf8).sum::<usize>();
            lus <= octet
        })
        .count()
        .saturating_sub(60);
    texte
        .chars()
        .skip(debut)
        .take(LONGUEUR_EXTRAIT)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Années citées : nombres de 4 chiffres entre 1900 et l'année de référence. Un montant comme
/// « 2000 € » passe pour une année : c'est une proposition, le relecteur tranche.
fn annees_citees(texte: &str, annee_reference: i32) -> impl Iterator<Item = i32> + '_ {
    jetons(texte)
        .into_iter()
        .filter(|j| j.len() == 4)
        .filter_map(|j| j.parse::<i32>().ok())
        .filter(move |a| (1900..=annee_reference).contains(a))
}

fn annees(
    controle: &Controle,
    pages: &[Page],
    annee_reference: i32,
) -> Result<Vec<Trouve>, AuditError> {
    let anciennete = controle.seuil("anciennete_annees")?;
    Ok(pages
        .iter()
        .filter_map(|page| {
            let recente = annees_citees(&page.texte, annee_reference).max()?;
            let ecart = f64::from(annee_reference - recente);
            (ecart >= anciennete).then(|| {
                (
                    format!(
                        "l'année la plus récente citée est {recente}, {ecart} ans avant {annee_reference} : contenu peut-être périmé"
                    ),
                    preuve(
                        page,
                        extrait_autour(&page.texte, &recente.to_string()),
                        "annee_la_plus_recente",
                        f64::from(recente),
                    ),
                )
            })
        })
        .collect())
}

/// Octet de la première occurrence de `terme` en mot entier.
fn position(texte_minuscule: &str, terme: &str) -> Option<usize> {
    texte_minuscule
        .match_indices(terme)
        .map(|(i, _)| i)
        .find(|&i| {
            let avant = texte_minuscule[..i].chars().next_back();
            let apres = texte_minuscule[i + terme.len()..].chars().next();
            !avant.is_some_and(char::is_alphanumeric) && !apres.is_some_and(char::is_alphanumeric)
        })
}

/// `terme` présent en mot entier (casse ignorée).
fn cite(texte_minuscule: &str, terme: &str) -> bool {
    position(texte_minuscule, terme).is_some()
}

fn mentions(controle: &Controle, pages: &[Page], annee_reference: i32) -> Vec<Trouve> {
    let mut trouves = Vec::new();
    for page in pages {
        let minuscules = page.texte.to_lowercase();
        for mention in &controle.mentions {
            let terme = mention.terme.to_lowercase();
            if mention.fin < annee_reference && cite(&minuscules, &terme) {
                trouves.push((
                    format!(
                        "mention de « {} », arrêté en {} ({})",
                        mention.terme, mention.fin, mention.source
                    ),
                    preuve(
                        page,
                        extrait_autour(&page.texte, &mention.terme),
                        "annee_de_fin",
                        f64::from(mention.fin),
                    ),
                ));
            }
        }
    }
    trouves
}

fn trigrammes(mots: &[String]) -> std::collections::BTreeSet<&[String]> {
    mots.windows(3).collect()
}

fn doublons(controle: &Controle, pages: &[Page]) -> Result<Vec<Trouve>, AuditError> {
    let ressemblance_min = controle.seuil("ressemblance_min")?;
    let mots_min = controle.seuil("mots_min")?;
    let mots: Vec<Vec<String>> = pages.iter().map(|p| jetons(&p.texte)).collect();
    let ensembles: Vec<_> = mots.iter().map(|m| trigrammes(m)).collect();
    let mut trouves = Vec::new();
    // shortcut: comparaison de toutes les paires, O(n²) ; passer à MinHash au-delà de
    // quelques centaines de pages.
    for i in 0..pages.len() {
        for j in i + 1..pages.len() {
            let (a, b) = (&pages[i], &pages[j]);
            if a.url == b.url
                || (mots[i].len() as f64) < mots_min
                || (mots[j].len() as f64) < mots_min
            {
                continue;
            }
            let communs = ensembles[i].intersection(&ensembles[j]).count();
            let union = ensembles[i].len() + ensembles[j].len() - communs;
            let ressemblance = communs as f64 / union as f64;
            if ressemblance >= ressemblance_min {
                trouves.push((
                    format!(
                        "{} et {} ont un contenu quasi identique (ressemblance {:.2})",
                        a.url, b.url, ressemblance
                    ),
                    Preuve {
                        pages: vec![a.url.clone(), b.url.clone()],
                        empreintes: vec![empreinte(&a.texte), empreinte(&b.texte)],
                        extrait: tronquer(a.texte.trim(), LONGUEUR_EXTRAIT),
                        mesure: Mesure {
                            nom: "ressemblance_jaccard_3_grammes".into(),
                            valeur: ressemblance,
                        },
                    },
                ));
            }
        }
    }
    Ok(trouves)
}

/// Syllabes d'un mot en minuscules : groupes de voyelles, moins un « e » final muet (écrit sans
/// accent : le « é » de « société » se prononce). shortcut: approximation orthographique courante, ignore « -ent » verbal et la
/// diérèse ; la remplacer par un découpage phonétique si la calibration montre un biais.
fn syllabes(mot: &str) -> usize {
    let voyelle = |c: char| "aeiouy".contains(c);
    let mut groupes = 0;
    let mut precedente = false;
    for c in normaliser(mot).chars() {
        let v = voyelle(c);
        if v && !precedente {
            groupes += 1;
        }
        precedente = v;
    }
    // Après une voyelle (« journée », « adaptées »), il ne forme pas de groupe à retirer.
    let muet = mot
        .strip_suffix("es")
        .or_else(|| mot.strip_suffix('e'))
        .is_some_and(|radical| !normaliser(radical).ends_with(voyelle));
    if muet && groupes > 1 {
        groupes - 1
    } else {
        groupes
    }
}

/// Indice de Kandel et Moles, avec le nombre de mots et la phrase la plus longue.
fn kandel_moles(texte: &str) -> Option<(f64, usize, &str)> {
    let mut phrases = 0usize;
    let mut mots = 0usize;
    let mut syll = 0usize;
    let mut plus_longue = ("", 0usize);
    for phrase in texte.split(['.', '!', '?', '…', '\n']) {
        // Seuls comptent les mots qui ont une voyelle : « l' », « d' » et les nombres sont écartés.
        let sylls: Vec<usize> = phrase
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .map(syllabes)
            .filter(|&s| s > 0)
            .collect();
        if sylls.is_empty() {
            continue;
        }
        phrases += 1;
        mots += sylls.len();
        syll += sylls.iter().sum::<usize>();
        if sylls.len() > plus_longue.1 {
            plus_longue = (phrase.trim(), sylls.len());
        }
    }
    (mots > 0).then(|| {
        let indice =
            207.0 - 1.015 * (mots as f64 / phrases as f64) - 73.6 * (syll as f64 / mots as f64);
        (indice, mots, plus_longue.0)
    })
}

fn lisibilite(controle: &Controle, pages: &[Page]) -> Result<Vec<Trouve>, AuditError> {
    let indice_max = controle.seuil("indice_max_difficile")?;
    let mots_min = controle.seuil("mots_min")?;
    Ok(pages
        .iter()
        .filter_map(|page| {
            let (indice, mots, plus_longue) = kandel_moles(&page.texte)?;
            ((mots as f64) >= mots_min && indice < indice_max).then(|| {
                (
                    format!("indice de lisibilité {indice:.1} (< {indice_max}) : texte difficile à lire"),
                    preuve(
                        page,
                        tronquer(plus_longue, LONGUEUR_EXTRAIT),
                        "indice_kandel_moles",
                        indice,
                    ),
                )
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syllabes_du_francais() {
        assert_eq!(syllabes("chat"), 1);
        assert_eq!(syllabes("maison"), 2);
        assert_eq!(syllabes("table"), 1);
        assert_eq!(syllabes("tables"), 1);
        assert_eq!(syllabes("le"), 1);
        assert_eq!(syllabes("administration"), 5);
        assert_eq!(syllabes("société"), 3);
        assert_eq!(syllabes("adaptées"), 3);
        assert_eq!(syllabes("très"), 1);
        assert_eq!(syllabes("journée"), 2);
    }

    #[test]
    fn extrait_sur_l_occurrence_validee() {
        let texte = format!("Windows 70 {} sous Windows 7.", "İ ".repeat(200));
        assert!(extrait_autour(&texte, "Windows 7").contains("sous Windows 7."));
    }

    #[test]
    fn mot_entier_seulement() {
        assert!(cite("sous windows 7.", "windows 7"));
        assert!(!cite("sous windows 70", "windows 7"));
        assert!(!cite("monflash player", "flash player"));
    }
}
