//! Inventaire des traceurs appelés par une page chargée sans consentement (F-AUD-7).
//!
//! Crate à part : un auditeur de domaine consomme la capture de `rgaa-obscura` sans la piloter,
//! et embarque ses listes (CC BY-SA, voir `listes/`). Aucun appel réseau, aucun LLM.
//!
//! Le parcours accepter / refuser (F-MES-6) vit dans [`consentement`].

pub mod consentement;

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use rgaa_core::CriterionStatus;
use rgaa_obscura::{CapturedCookie, NetworkCapture, NetworkRequest};
use serde::Serialize;
use sha2::{Digest, Sha256};

/// Identifiant déclaré dans `controles.toml`.
pub const CONTROLE_ID: &str = "traceurs.avant-consentement";

/// Listes vendorisées ; la première qui nomme un domaine donne sa catégorie.
const LISTES: [&str; 6] = [
    include_str!("../listes/fanboy_social_thirdparty.txt"),
    include_str!("../listes/easylist_adservers.txt"),
    include_str!("../listes/easyprivacy_trackingservers.txt"),
    include_str!("../listes/easyprivacy_trackingservers_general.txt"),
    include_str!("../listes/easyprivacy_trackingservers_thirdparty.txt"),
    include_str!("../listes/easyprivacy_trackingservers_international.txt"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TraceurConnu {
    /// Domaine tel qu'écrit dans la liste (l'hôte appelé peut en être un sous-domaine).
    pub domaine: &'static str,
    pub categorie: &'static str,
    /// Adresse versionnée de la liste d'origine.
    pub source: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Nature {
    TraceurConnu(TraceurConnu),
    /// Tiers absent des listes : rien ne permet de le qualifier de traceur.
    TiersInconnu,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RequeteTierce {
    pub url: String,
    pub hote: String,
    pub nature: Nature,
    /// [`empreinte_requete`] de la requête capturée.
    pub empreinte: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CookieDepose {
    #[serde(flatten)]
    pub cookie: CapturedCookie,
    pub empreinte: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Inventaire {
    pub controle: &'static str,
    /// `Fail` : traceur connu observé ; `Pass` : aucun sur une page chargée ;
    /// `NeedsReview` : page non observée.
    pub statut: CriterionStatus,
    /// Phrase de restitution ; elle présente toujours l'inventaire comme un minimum.
    pub libelle: String,
    pub requetes_tierces: Vec<RequeteTierce>,
    /// `None` : le navigateur n'a pas rendu ses cookies.
    pub cookies: Option<Vec<CookieDepose>>,
    /// Empreinte de toute la capture, preuve du verdict même sans constat.
    pub empreinte_capture: String,
    /// Adresses versionnées des listes consultées, même quand aucune n'a rien reconnu.
    pub listes: Vec<&'static str>,
}

pub struct TraceursAuditor;

impl TraceursAuditor {
    /// `capture` doit venir d'une page chargée sans aucune interaction avec la bannière.
    #[must_use]
    pub fn auditer(capture: &NetworkCapture) -> Inventaire {
        let mut empreintes = Vec::new();
        let mut requetes_tierces = Vec::new();
        let mut page_chargee = false;
        for requete in &capture.requests {
            let empreinte = empreinte_requete(requete);
            empreintes.push(empreinte.clone());
            page_chargee |= !requete.third_party
                && requete.resource_type.as_deref() == Some("Document")
                && requete
                    .status
                    .is_some_and(|code| (200..300).contains(&code));
            let Some(hote) = reqwest::Url::parse(&requete.url)
                .ok()
                .and_then(|url| url.host_str().map(str::to_owned))
                .filter(|_| requete.third_party)
            else {
                continue;
            };
            requetes_tierces.push(RequeteTierce {
                url: requete.url.clone(),
                nature: traceur_connu(&hote)
                    .map_or(Nature::TiersInconnu, |t| Nature::TraceurConnu(*t)),
                hote,
                empreinte,
            });
        }
        let cookies = capture.cookies.as_ref().map(|cookies| {
            cookies
                .iter()
                .map(|cookie| CookieDepose {
                    cookie: cookie.clone(),
                    empreinte: sha256(&serde_json::json!(cookie)),
                })
                .collect::<Vec<_>>()
        });
        empreintes.extend(cookies.iter().flatten().map(|c| c.empreinte.clone()));
        empreintes.sort();
        requetes_tierces.sort_by(|a, b| (&a.url, &a.empreinte).cmp(&(&b.url, &b.empreinte)));

        let traceurs = requetes_tierces
            .iter()
            .filter(|r| r.nature != Nature::TiersInconnu)
            .count();
        let statut = if traceurs > 0 {
            CriterionStatus::Fail
        } else if page_chargee {
            CriterionStatus::Pass
        } else {
            CriterionStatus::NeedsReview
        };
        let deposes = cookies.as_ref().map_or_else(
            || "cookies non relevés".to_owned(),
            |c| format!("{} cookie(s) déposé(s)", c.len()),
        );
        let observation = if statut == CriterionStatus::NeedsReview {
            "page non observée, à revoir. "
        } else {
            ""
        };
        let libelle = format!(
            "Inventaire minimum avant consentement : {observation}Au moins {traceurs} requête(s) \
             vers un traceur connu, {inconnus} vers un tiers inconnu, {deposes}. Le navigateur ne \
             charge pas tous les scripts et les listes ne sont pas exhaustives : l'absence d'un \
             traceur ici ne prouve pas son absence sur la page.",
            inconnus = requetes_tierces.len() - traceurs,
        );

        Inventaire {
            controle: CONTROLE_ID,
            statut,
            libelle,
            requetes_tierces,
            cookies,
            empreinte_capture: sha256(&serde_json::json!(empreintes)),
            listes: LISTES.map(|l| entete(l, "! source: ")).to_vec(),
        }
    }
}

/// Empreinte vérifiable d'une requête capturée, indépendante de l'ordre de ses en-têtes.
#[must_use]
pub fn empreinte_requete(requete: &NetworkRequest) -> String {
    let entetes: BTreeMap<_, _> = requete.response_headers.iter().collect();
    sha256(&serde_json::json!([
        requete.id,
        requete.url,
        requete.status,
        requete.resource_type,
        requete.transferred_bytes,
        requete.decoded_bytes,
        requete.third_party,
        entetes,
    ]))
}

fn sha256(valeur: &serde_json::Value) -> String {
    format!("sha256:{:x}", Sha256::digest(valeur.to_string().as_bytes()))
}

/// Cherche l'hôte puis ses domaines parents dans les listes.
#[must_use]
pub fn traceur_connu(hote: &str) -> Option<&'static TraceurConnu> {
    let mut suffixe = hote.trim_end_matches('.');
    loop {
        if let Some(traceur) = index().get(suffixe) {
            return Some(traceur);
        }
        suffixe = suffixe.split_once('.')?.1;
    }
}

fn entete(liste: &'static str, cle: &str) -> &'static str {
    liste
        .lines()
        .find_map(|ligne| ligne.strip_prefix(cle))
        .unwrap_or_default()
}

fn index() -> &'static HashMap<&'static str, TraceurConnu> {
    static INDEX: OnceLock<HashMap<&str, TraceurConnu>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut index = HashMap::new();
        for liste in LISTES {
            let (categorie, source) = (entete(liste, "! categorie: "), entete(liste, "! source: "));
            for domaine in liste.lines().filter_map(domaine_de_regle) {
                index.entry(domaine).or_insert(TraceurConnu {
                    domaine,
                    categorie,
                    source,
                });
            }
        }
        index
    })
}

// shortcut: seules les règles `||domaine^` sont lues (ni chemins, ni jokers, ni listes
// d'exceptions, ni CNAME) ; leurs restrictions de type de ressource sont ignorées. Lire la
// syntaxe complète quand des traceurs servis sur un chemin devront être reconnus.
fn domaine_de_regle(ligne: &str) -> Option<&str> {
    let (domaine, options) = ligne.trim_end().strip_prefix("||")?.split_once('^')?;
    // Une règle limitée à certains sites ne qualifie pas le domaine en général.
    let generale = match options.strip_prefix('$') {
        None => options.is_empty(),
        Some(options) => options
            .split(',')
            .all(|o| !o.starts_with('~') && !o.starts_with("domain=")),
    };
    let hote = domaine.contains('.')
        && domaine
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-_".contains(&b));
    (generale && hote).then_some(domaine)
}
