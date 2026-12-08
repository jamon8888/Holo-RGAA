//! F-REM-2 : correctifs de configuration (en-têtes) et DNS (SPF, DMARC) **proposés** en texte,
//! puis vérifiés par re-collecte (F-MES-2).
//!
//! Rien n'est appliqué (R10). L'entrée est un [`Constat`] minimal : identifiant du contrôle et
//! valeur collectée. Une lecture en échec n'est jamais traitée comme une absence.

use std::future::Future;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::OnceLock;

use indexmap::IndexMap;
use rgaa_collecteur_domaine::{
    Collecte, CollecteError, CollecteurDomaine, Lecture, Preuve, ResolveurDns,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const DONNEES: &str = include_str!("../data/correctifs-domaine.toml");
const MARQUE: &str =
    "PROPOSITION (F-REM-2) : à relire et appliquer à la main ; rien n'est appliqué.";
const POLITIQUES_REFERRER: [&str; 8] = [
    "no-referrer",
    "no-referrer-when-downgrade",
    "same-origin",
    "origin",
    "strict-origin",
    "origin-when-cross-origin",
    "strict-origin-when-cross-origin",
    "unsafe-url",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Controle {
    #[serde(rename = "deliv.spf")]
    Spf,
    #[serde(rename = "deliv.dmarc")]
    Dmarc,
    #[serde(rename = "secu.hsts")]
    Hsts,
    #[serde(rename = "secu.nosniff")]
    Nosniff,
    #[serde(rename = "secu.referrer-policy")]
    ReferrerPolicy,
    #[serde(rename = "secu.frame-ancestors")]
    FrameAncestors,
}

/// Gabarit d'un contrôle, lu dans `data/correctifs-domaine.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gabarit {
    pub automatisation: String,
    pub source: String,
    pub valeur: String,
    #[serde(default)]
    pub en_tete: Option<String>,
    #[serde(default)]
    pub max_age_minimal: Option<u64>,
    #[serde(default)]
    pub acceptees: Vec<String>,
}

#[derive(Debug, Error)]
pub enum CorrectifError {
    #[error("gabarits de correctifs invalides : {0}")]
    Donnees(String),
    #[error("paramètre invalide : {0}")]
    Parametre(String),
    #[error("re-collecte : {0}")]
    Collecte(#[from] CollecteError),
}

/// Les gabarits déclarés, dans l'ordre du fichier.
#[must_use = "les gabarits peuvent être illisibles"]
pub fn gabarits() -> Result<&'static IndexMap<Controle, Gabarit>, CorrectifError> {
    static GABARITS: OnceLock<Result<IndexMap<Controle, Gabarit>, String>> = OnceLock::new();
    GABARITS
        .get_or_init(|| toml::from_str(DONNEES).map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|e| CorrectifError::Donnees(e.clone()))
}

fn gabarit(controle: Controle) -> Result<&'static Gabarit, CorrectifError> {
    gabarits()?
        .get(&controle)
        .ok_or_else(|| CorrectifError::Donnees(format!("gabarit absent : {controle:?}")))
}

/// Constat minimal : le contrôle et ce que la collecte a lu pour lui (enregistrements TXT, ou
/// valeurs de l'en-tête). Une liste vide vaut « absent ». Pour HSTS, seuls comptent les en-têtes
/// reçus en HTTPS : le navigateur ignore les autres (RFC 6797 §8.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Constat {
    pub controle: Controle,
    pub valeur: Lecture<Vec<String>>,
}

impl Constat {
    /// Extrait d'une preuve du collecteur la valeur que lit `controle`.
    #[must_use = "le gabarit du contrôle peut être illisible"]
    pub fn depuis(controle: Controle, preuve: &Preuve) -> Result<Self, CorrectifError> {
        let valeur = match controle {
            Controle::Spf => preuve.spf.clone(),
            Controle::Dmarc => preuve.dmarc.clone(),
            _ => {
                let nom = gabarit(controle)?.en_tete.as_deref().unwrap_or_default();
                match &preuve.http {
                    Lecture::Lue(page) => Lecture::Lue(
                        page.en_tetes
                            .get(&nom.to_ascii_lowercase())
                            .filter(|_| {
                                controle != Controle::Hsts || page.url_finale.starts_with("https:")
                            })
                            .cloned()
                            .unwrap_or_default(),
                    ),
                    Lecture::NonApplicable => Lecture::NonApplicable,
                    Lecture::Echec(raison) => Lecture::Echec(raison.clone()),
                }
            }
        };
        Ok(Self { controle, valeur })
    }
}

/// Qui a le droit d'envoyer du courriel pour le domaine. Seul le titulaire le sait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Emetteurs {
    /// Le domaine n'envoie aucun courriel.
    Aucun,
    /// Mécanismes SPF, par exemple `mx` ou `include:_spf.fournisseur.example`.
    Mecanismes(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Politique {
    None,
    Quarantine,
    Reject,
}

impl Politique {
    fn lire(texte: &str) -> Option<Self> {
        match texte.to_ascii_lowercase().as_str() {
            "none" => Some(Self::None),
            "quarantine" => Some(Self::Quarantine),
            "reject" => Some(Self::Reject),
            _ => Option::None,
        }
    }

    fn texte(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Quarantine => "quarantine",
            Self::Reject => "reject",
        }
    }
}

/// Ce que la machine ne peut pas deviner. Rien n'a de valeur par défaut.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parametres {
    /// Lu seulement si aucun émetteur n'est déjà publié.
    pub emetteurs: Option<Emetteurs>,
    /// Adresse qui recevra les rapports agrégés DMARC, sans `mailto:`.
    pub rua: Option<String>,
    /// Politique DMARC voulue ; elle ne remplace jamais une politique plus stricte.
    pub politique: Option<Politique>,
}

/// Le site visé, tel que le collecteur l'a vu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cible {
    pub url: String,
    pub domaine: Option<String>,
}

impl From<&Preuve> for Cible {
    fn from(preuve: &Preuve) -> Self {
        Self {
            url: preuve.url.clone(),
            domaine: preuve.domaine.clone(),
        }
    }
}

/// Un texte prêt à appliquer, jamais appliqué.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Correctif {
    pub controle: Controle,
    pub cible: Cible,
    /// Enregistrement TXT ou valeur d'en-tête proposés.
    pub attendu: String,
    /// `zone` et `valeur` pour le DNS ; `nginx`, `apache` et `en-tete` pour HTTP.
    pub variantes: IndexMap<String, String>,
    pub remarques: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resultat {
    Proposition(Box<Correctif>),
    DejaEnPlace,
    /// La machine ne peut pas proposer sans une décision ou une lecture humaine.
    ARevoir(String),
    NonApplicable,
}

pub struct Correctifs;

impl Correctifs {
    #[must_use = "une proposition n'a d'effet que si elle est lue"]
    pub fn proposer(
        constat: &Constat,
        cible: &Cible,
        parametres: &Parametres,
    ) -> Result<Resultat, CorrectifError> {
        let valeurs = match &constat.valeur {
            Lecture::Lue(valeurs) => valeurs,
            Lecture::NonApplicable => return Ok(Resultat::NonApplicable),
            Lecture::Echec(raison) => {
                return Ok(Resultat::ARevoir(format!("lecture impossible : {raison}")))
            }
        };
        let gabarit = gabarit(constat.controle)?;
        let brouillon = match constat.controle {
            Controle::Spf => spf(gabarit, valeurs, parametres)?,
            Controle::Dmarc => dmarc(gabarit, valeurs, cible, parametres)?,
            controle => en_tete(controle, gabarit, valeurs),
        };
        let (attendu, remarques) = match brouillon {
            Brouillon::Texte(attendu, remarques) => (attendu, remarques),
            Brouillon::DejaEnPlace => return Ok(Resultat::DejaEnPlace),
            Brouillon::ARevoir(raison) => return Ok(Resultat::ARevoir(raison)),
        };
        let variantes = match &gabarit.en_tete {
            Some(nom) => variantes_http(constat.controle, nom, &attendu, &remarques),
            None => {
                let Some(domaine) = cible.domaine.as_deref().filter(|d| nom_dns(d)) else {
                    return Ok(Resultat::NonApplicable);
                };
                let nom = match constat.controle {
                    Controle::Dmarc => format!("_dmarc.{domaine}."),
                    _ => format!("{domaine}."),
                };
                variantes_dns(&nom, &attendu, &remarques)
            }
        };
        Ok(Resultat::Proposition(Box::new(Correctif {
            controle: constat.controle,
            cible: cible.clone(),
            attendu,
            variantes,
            remarques,
        })))
    }
}

enum Brouillon {
    Texte(String, Vec<String>),
    DejaEnPlace,
    ARevoir(String),
}

/// Un enregistrement lu est recopié dans la proposition : rien qui puisse sortir des guillemets.
fn recopiable(texte: &str) -> bool {
    texte
        .bytes()
        .all(|o| (b' '..=b'~').contains(&o) && o != b'"' && o != b'\\')
}

fn nom_dns(nom: &str) -> bool {
    !nom.is_empty()
        && nom
            .bytes()
            .all(|o| o.is_ascii_alphanumeric() || b".-_".contains(&o))
}

/// Nom du mécanisme ou du modificateur, sans qualificatif ni argument.
fn mecanisme(terme: &str) -> String {
    let terme = terme.trim_start_matches(['+', '-', '~', '?']);
    let fin = terme.find([':', '/', '=']).unwrap_or(terme.len());
    terme[..fin].to_ascii_lowercase()
}

/// RFC 7208 §5 : le terme finit dans l'enregistrement proposé ; mal formé, il donnerait
/// `permerror` à tout le domaine. Les macros ne sont pas acceptées.
fn mecanisme_fourni(terme: &str) -> bool {
    let terme = terme.strip_prefix(['+', '-', '~', '?']).unwrap_or(terme);
    let (nom, reste) = terme.split_at(terme.find([':', '/']).unwrap_or(terme.len()));
    let (cible, masque) = match reste.strip_prefix(':') {
        Some(valeur) => {
            let (cible, masque) = valeur.split_at(valeur.find('/').unwrap_or(valeur.len()));
            (Some(cible), masque)
        }
        None => (None, reste),
    };
    let borne = |longueur: &str, max: u8| {
        longueur.bytes().all(|o| o.is_ascii_digit())
            && longueur.parse::<u8>().is_ok_and(|n| n <= max)
    };
    let prefixe = |masque: &str, max: u8| {
        masque.is_empty() || masque.strip_prefix('/').is_some_and(|l| borne(l, max))
    };
    match (nom.to_ascii_lowercase().as_str(), cible) {
        ("ip4", Some(ip)) => ip.parse::<Ipv4Addr>().is_ok() && prefixe(masque, 32),
        ("ip6", Some(ip)) => ip.parse::<Ipv6Addr>().is_ok() && prefixe(masque, 128),
        ("include" | "exists", Some(domaine)) => domaine_fourni(domaine) && masque.is_empty(),
        ("a" | "mx", domaine) => {
            let (v4, v6) = masque
                .split_once("//")
                .map_or((masque, None), |(v4, v6)| (v4, Some(v6)));
            domaine.is_none_or(domaine_fourni)
                && prefixe(v4, 32)
                && v6.is_none_or(|l| borne(l, 128))
        }
        _ => false,
    }
}

fn domaine_fourni(domaine: &str) -> bool {
    let domaine = domaine.strip_suffix('.').unwrap_or(domaine);
    domaine.contains('.')
        && domaine.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|o| o.is_ascii_alphanumeric() || o == b'-' || o == b'_')
        })
}

fn spf(
    gabarit: &Gabarit,
    valeurs: &[String],
    parametres: &Parametres,
) -> Result<Brouillon, CorrectifError> {
    let existant = match valeurs {
        [] => None,
        [unique] if recopiable(unique) => Some(unique),
        [_] => {
            return Ok(Brouillon::ARevoir(
                "enregistrement SPF avec des caractères inattendus".into(),
            ))
        }
        _ => {
            return Ok(Brouillon::ARevoir(
                "plusieurs enregistrements SPF (RFC 7208 §3.2) : leur fusion est à décider".into(),
            ))
        }
    };
    let mut termes: Vec<&str> = existant
        .map(|e| e.split_whitespace().skip(1).collect())
        .unwrap_or_default();
    let tout = termes.iter().find(|t| mecanisme(t) == "all").copied();
    if tout.is_some_and(|t| t.starts_with(['-', '~'])) {
        return Ok(Brouillon::DejaEnPlace);
    }
    if tout.is_none() && termes.iter().any(|t| mecanisme(t) == "redirect") {
        return Ok(Brouillon::ARevoir(
            "redirect= : la politique se corrige sur le domaine cible".into(),
        ));
    }
    termes.retain(|t| mecanisme(t) != "all");
    let mut remarques = Vec::new();
    let mut fin = gabarit.valeur.as_str();
    // `exp=` n'autorise personne.
    if termes.iter().all(|t| mecanisme(t) == "exp") {
        match &parametres.emetteurs {
            Some(Emetteurs::Aucun) => {
                fin = "-all";
                remarques.push("Domaine déclaré sans courriel : tout envoi sera refusé.".into());
            }
            Some(Emetteurs::Mecanismes(fournis)) if !fournis.is_empty() => {
                if let Some(refuse) = fournis.iter().find(|t| !mecanisme_fourni(t)) {
                    return Err(CorrectifError::Parametre(format!(
                        "mécanisme SPF : {refuse:?}"
                    )));
                }
                termes.splice(0..0, fournis.iter().map(String::as_str));
            }
            _ => {
                return Ok(Brouillon::ARevoir(
                    "aucun émetteur publié : indiquez les émetteurs autorisés, ou que le domaine \
                     n'envoie aucun courriel"
                        .into(),
                ))
            }
        }
    }
    if fin == "~all" {
        remarques.push(
            "~all signale sans refuser ; passer à -all est à décider une fois les émetteurs \
             confirmés."
                .into(),
        );
    }
    termes.push(fin);
    Ok(Brouillon::Texte(
        format!("v=spf1 {}", termes.join(" ")),
        remarques,
    ))
}

/// Balises `nom=valeur` dans l'ordre ; `None` si l'enregistrement est mal formé ou répète une balise.
fn balises(enregistrement: &str) -> Option<IndexMap<String, (String, String)>> {
    let mut lues = IndexMap::new();
    for balise in enregistrement.split(';').map(str::trim) {
        if balise.is_empty() {
            continue;
        }
        let (nom, valeur) = balise.split_once('=')?;
        let (nom, valeur) = (nom.trim(), valeur.trim());
        let cle = nom.to_ascii_lowercase();
        if lues
            .insert(cle, (nom.to_owned(), valeur.to_owned()))
            .is_some()
        {
            return None;
        }
    }
    Some(lues)
}

/// En mode test (`t=y`), la politique n'est pas appliquée (RFC 9989).
fn en_test(lues: &IndexMap<String, (String, String)>) -> bool {
    lues.get("t")
        .is_some_and(|(_, v)| v.eq_ignore_ascii_case("y"))
}

fn adresse(rua: &str) -> Result<String, CorrectifError> {
    let partie = |p: &str| {
        !p.is_empty()
            && p.bytes()
                .all(|o| o.is_ascii_alphanumeric() || b".-_+".contains(&o))
    };
    match rua.split_once('@') {
        Some((local, domaine)) if partie(local) && partie(domaine) && domaine.contains('.') => {
            Ok(format!("mailto:{rua}"))
        }
        _ => Err(CorrectifError::Parametre(format!(
            "adresse rua, attendue sous la forme nom@domaine : {rua:?}"
        ))),
    }
}

fn uris(liste: &str) -> Vec<String> {
    liste
        .split(',')
        .map(|u| u.trim().to_ascii_lowercase())
        .filter(|u| !u.is_empty())
        .collect()
}

fn dmarc(
    gabarit: &Gabarit,
    valeurs: &[String],
    cible: &Cible,
    parametres: &Parametres,
) -> Result<Brouillon, CorrectifError> {
    let rua = parametres.rua.as_deref().map(adresse).transpose()?;
    let existant =
        match valeurs {
            [] => None,
            [unique] if recopiable(unique) => Some(unique),
            [_] => {
                return Ok(Brouillon::ARevoir(
                    "enregistrement DMARC avec des caractères inattendus".into(),
                ))
            }
            _ => return Ok(Brouillon::ARevoir(
                "plusieurs enregistrements DMARC, tous ignorés (RFC 9989 §4.10) : lequel garder \
                 est à décider"
                    .into(),
            )),
        };
    let Some(mut lues) = balises(existant.map_or("v=DMARC1", String::as_str)) else {
        return Ok(Brouillon::ARevoir("enregistrement DMARC mal formé".into()));
    };
    let publiee = match lues.get("p") {
        Some((_, valeur)) => match Politique::lire(valeur) {
            Some(politique) => Some(politique),
            None => {
                return Ok(Brouillon::ARevoir(format!(
                    "politique inconnue : p={valeur}"
                )))
            }
        },
        None => None,
    };
    let Some(defaut) = Politique::lire(&gabarit.valeur) else {
        return Err(CorrectifError::Donnees("politique DMARC inconnue".into()));
    };
    let voulue = parametres.politique.max(publiee).unwrap_or(defaut);
    let mut change = publiee != Some(voulue);
    let mut remarques = Vec::new();
    // Sortir du mode test applique la politique : seulement si le titulaire l'a nommée.
    let mut essai = voulue != Politique::None && en_test(&lues);
    if essai && parametres.politique == Some(voulue) {
        lues.shift_remove("t");
        remarques.push("t=y retiré : la politique demandée sera appliquée.".to_owned());
        essai = false;
        change = true;
    }
    if change {
        match lues.get_mut("p") {
            Some((_, valeur)) => *valeur = voulue.texte().into(),
            None => {
                // `v=DMARC1` est toujours en première position : il est parsé en premier et
                // n'est jamais retiré. RFC 9989 : seule la position de `v` est imposée,
                // l'ordre des autres balises est libre ; `min` couvre un enregistrement vide.
                let rang = 1.min(lues.len());
                lues.shift_insert(rang, "p".into(), ("p".into(), voulue.texte().into()));
            }
        }
    }
    if let Some(rua) = &rua {
        let (_, liste) = lues
            .entry("rua".into())
            .or_insert_with(|| ("rua".into(), String::new()));
        if !uris(liste).contains(&rua.to_ascii_lowercase()) {
            if !liste.is_empty() {
                liste.push(',');
            }
            liste.push_str(rua);
            change = true;
        }
    }
    if !change {
        if essai {
            return Ok(Brouillon::ARevoir(
                "t=y : la politique publiée est en mode test ; indiquez la politique voulue pour \
                 la faire appliquer"
                    .into(),
            ));
        }
        return Ok(if voulue == Politique::None {
            Brouillon::ARevoir(
                "p=none est publié : passer à quarantine ou reject se décide après lecture des \
                 rapports ; indiquez la politique voulue"
                    .into(),
            )
        } else {
            Brouillon::DejaEnPlace
        });
    }
    if essai {
        remarques.push("t=y conservé : la politique n'est pas appliquée en mode test.".to_owned());
    }
    if !lues.contains_key("rua") {
        remarques.push(
            "Aucune adresse de rapport : sans rua, aucun rapport agrégé n'est envoyé. \
             Fournissez l'adresse."
                .into(),
        );
    }
    let externe = parametres.rua.as_deref().and_then(|a| a.split_once('@'));
    if let (Some((_, hote)), Some(domaine)) = (externe, cible.domaine.as_deref()) {
        let hote = hote.to_ascii_lowercase();
        if hote != domaine && !hote.ends_with(&format!(".{domaine}")) {
            remarques.push(format!(
                "{hote} est hors de {domaine} : ce destinataire doit autoriser les rapports en \
                 DNS (RFC 9990)."
            ));
        }
    }
    let enregistrement: Vec<String> = lues
        .values()
        .map(|(nom, valeur)| format!("{nom}={valeur}"))
        .collect();
    Ok(Brouillon::Texte(enregistrement.join("; "), remarques))
}

/// RFC 6797 §6.1.1 et §6.2 : la valeur de `max-age` peut être entre guillemets.
fn max_age(valeur: &str) -> Option<u64> {
    valeur.split(';').find_map(|directive| {
        let (nom, age) = directive.split_once('=')?;
        if !nom.trim().eq_ignore_ascii_case("max-age") {
            return None;
        }
        age.trim().trim_matches('"').parse().ok()
    })
}

/// Les sources du premier `frame-ancestors` de chaque politique reçue.
fn ancetres(valeurs: &[String]) -> impl Iterator<Item = Vec<String>> + '_ {
    valeurs.iter().flat_map(|v| v.split(',')).filter_map(|p| {
        p.split(';').find_map(|directive| {
            let mut mots = directive.split_whitespace();
            mots.next()?
                .eq_ignore_ascii_case("frame-ancestors")
                .then(|| mots.map(str::to_ascii_lowercase).collect())
        })
    })
}

/// L'en-tête reçu protège-t-il déjà ? Sert à la proposition et à la vérification.
fn satisfait(controle: Controle, gabarit: &Gabarit, valeurs: &[String]) -> bool {
    let mut jetons = valeurs
        .iter()
        .flat_map(|v| v.split(','))
        .map(|j| j.trim().to_ascii_lowercase());
    match controle {
        // RFC 6797 §8.1 : seul le premier en-tête compte.
        Controle::Hsts => valeurs.first().and_then(|v| max_age(v)) >= gabarit.max_age_minimal,
        Controle::Nosniff => jetons.next().as_deref() == Some("nosniff"),
        // Referrer Policy : la dernière politique reconnue l'emporte.
        Controle::ReferrerPolicy => jetons
            .rfind(|j| POLITIQUES_REFERRER.contains(&j.as_str()))
            .is_some_and(|j| gabarit.acceptees.contains(&j)),
        // Une liste d'hôtes est un choix du site ; `*` ou un schéma seul laissent tout encadrer.
        Controle::FrameAncestors => ancetres(valeurs).any(|sources| {
            !sources.iter().any(|s| {
                matches!(
                    s.as_str(),
                    "*" | "http:" | "https:" | "http://*" | "https://*"
                )
            })
        }),
        Controle::Spf | Controle::Dmarc => false,
    }
}

fn en_tete(controle: Controle, gabarit: &Gabarit, valeurs: &[String]) -> Brouillon {
    if satisfait(controle, gabarit, valeurs) {
        return Brouillon::DejaEnPlace;
    }
    let mut attendu = gabarit.valeur.clone();
    let mut remarques = Vec::new();
    match controle {
        Controle::Hsts => {
            let publiees = valeurs.first().map(String::as_str).unwrap_or_default();
            for option in ["includeSubDomains", "preload"] {
                if publiees
                    .split(';')
                    .any(|d| d.trim().eq_ignore_ascii_case(option))
                {
                    attendu = format!("{attendu}; {option}");
                }
            }
            remarques.push(
                "À envoyer en HTTPS seulement ; les navigateurs retiennent la règle pendant \
                 toute la durée max-age. includeSubDomains et preload ne sont pas ajoutés : \
                 ils sont conservés s'ils sont déjà publiés."
                    .into(),
            );
        }
        Controle::FrameAncestors => remarques.push(
            "Politique ajoutée à côté de la CSP existante. Elle prime sur X-Frame-Options : si \
             le site envoie DENY, écrire 'none' ; s'il est encadré par un tiers, l'ajouter."
                .into(),
        ),
        _ => {}
    }
    // Pour CSP on ajoute une politique ; ailleurs un second en-tête ne remplacerait pas le premier.
    if !valeurs.is_empty() && controle != Controle::FrameAncestors {
        remarques.push(
            "L'en-tête est déjà envoyé : remplacer la directive qui le produit, sans en ajouter \
             une seconde."
                .into(),
        );
    }
    Brouillon::Texte(attendu, remarques)
}

fn annoter(prefixe: &str, remarques: &[String], corps: &str) -> String {
    let mut texte = format!("{prefixe} {MARQUE}\n");
    for remarque in remarques {
        texte.push_str(&format!("{prefixe} {remarque}\n"));
    }
    texte.push_str(corps);
    texte
}

fn variantes_dns(nom: &str, attendu: &str, remarques: &[String]) -> IndexMap<String, String> {
    // Une chaîne TXT est limitée à 255 octets (RFC 7208 §3.3) ; `attendu` est de l'ASCII.
    // Le résolveur concatène les chaînes dans l'ordre, sans espace : couper au milieu d'un
    // jeton ne change donc pas l'enregistrement lu (voir le test de découpe en chaînes de 255).
    let chaines: Vec<String> = attendu
        .as_bytes()
        .chunks(255)
        .map(|c| format!("\"{}\"", String::from_utf8_lossy(c)))
        .collect();
    let zone = format!("{nom} IN TXT {}", chaines.join(" "));
    let valeur = format!("Nom : {nom}\nType : TXT\nValeur : {attendu}");
    IndexMap::from([
        ("zone".into(), annoter(";", remarques, &zone)),
        ("valeur".into(), annoter("#", remarques, &valeur)),
    ])
}

fn variantes_http(
    controle: Controle,
    nom: &str,
    attendu: &str,
    remarques: &[String],
) -> IndexMap<String, String> {
    let apache = if controle == Controle::FrameAncestors {
        "add"
    } else {
        "set"
    };
    let mut nginx = remarques.to_vec();
    nginx.push(
        "nginx : un add_header dans un bloc enfant annule ceux hérités du parent.".to_owned(),
    );
    IndexMap::from([
        (
            "nginx".into(),
            annoter(
                "#",
                &nginx,
                &format!("add_header {nom} \"{attendu}\" always;"),
            ),
        ),
        (
            "apache".into(),
            annoter(
                "#",
                remarques,
                &format!("Header always {apache} {nom} \"{attendu}\""),
            ),
        ),
        (
            "en-tete".into(),
            annoter("#", remarques, &format!("{nom}: {attendu}")),
        ),
    ])
}

/// Re-collecte d'une URL ; simulée dans les tests.
pub trait Collecteur {
    fn collecter(&self, url: &str) -> impl Future<Output = Result<Collecte, CollecteError>> + Send;
}

/// Le collecteur Domaine (F-MES-2) avec son résolveur.
pub struct CollecteurPublic<'a, R>(pub &'a R);

impl<R: ResolveurDns> Collecteur for CollecteurPublic<'_, R> {
    async fn collecter(&self, url: &str) -> Result<Collecte, CollecteError> {
        CollecteurDomaine::collecter(url, self.0).await
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    EnPlace,
    /// Ce qui est publié à la place.
    PasEnPlace(Vec<String>),
    /// Rien n'a pu être observé.
    ARevoir(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verification {
    pub verdict: Verdict,
    /// Empreinte de la re-collecte, preuve du verdict.
    pub sha256: String,
}

fn spf_en_place(attendu: &str, publie: &str) -> bool {
    let termes = |texte: &str| -> Vec<String> {
        texte
            .split_whitespace()
            .map(str::to_ascii_lowercase)
            .collect()
    };
    let (attendu, mut publie) = (termes(attendu), termes(publie));
    // Plus strict que proposé reste en place.
    if attendu.last().is_some_and(|t| t == "~all") && publie.last().is_some_and(|t| t == "-all") {
        publie.pop();
        publie.push("~all".into());
    }
    attendu == publie
}

fn dmarc_en_place(attendu: &str, publie: &str) -> bool {
    let (Some(attendu), Some(publie)) = (balises(attendu), balises(publie)) else {
        return false;
    };
    if en_test(&publie) && !en_test(&attendu) {
        return false;
    }
    attendu.iter().all(|(cle, (_, voulue))| {
        let Some((_, lue)) = publie.get(cle) else {
            return false;
        };
        match cle.as_str() {
            "p" => Politique::lire(lue) >= Politique::lire(voulue),
            "rua" => uris(voulue).iter().all(|u| uris(lue).contains(u)),
            _ => lue.eq_ignore_ascii_case(voulue),
        }
    })
}

impl Correctifs {
    /// Le correctif est-il visible dans cette preuve ?
    #[must_use = "le verdict est le résultat de la vérification"]
    pub fn verifier(correctif: &Correctif, preuve: &Preuve) -> Result<Verdict, CorrectifError> {
        let controle = correctif.controle;
        let valeurs = match Constat::depuis(controle, preuve)?.valeur {
            Lecture::Lue(valeurs) => valeurs,
            Lecture::NonApplicable => return Ok(Verdict::ARevoir("lecture non applicable".into())),
            Lecture::Echec(raison) => {
                return Ok(Verdict::ARevoir(format!("lecture impossible : {raison}")))
            }
        };
        let en_place = match controle {
            Controle::Spf => {
                matches!(valeurs.as_slice(), [v] if spf_en_place(&correctif.attendu, v))
            }
            Controle::Dmarc => {
                matches!(valeurs.as_slice(), [v] if dmarc_en_place(&correctif.attendu, v))
            }
            _ => satisfait(controle, gabarit(controle)?, &valeurs),
        };
        Ok(if en_place {
            Verdict::EnPlace
        } else {
            Verdict::PasEnPlace(valeurs)
        })
    }

    /// Re-collecte la cible du correctif et dit s'il est en place.
    #[must_use = "le verdict est le résultat de la vérification"]
    pub async fn reverifier<C: Collecteur>(
        correctif: &Correctif,
        collecteur: &C,
    ) -> Result<Verification, CorrectifError> {
        let collecte = collecteur.collecter(&correctif.cible.url).await?;
        Ok(Verification {
            verdict: Self::verifier(correctif, &collecte.preuve)?,
            sha256: collecte.sha256,
        })
    }
}
