//! Parcours de consentement accepter / refuser (F-MES-6).
//!
//! Trois chargements de la même page, chacun dans un contexte navigateur neuf : sans action, puis
//! après « refuser », puis après « accepter ». Le rapport sépare les traceurs appelés **avant**
//! consentement, **malgré** le refus et après acceptation. Passif au sens de R12 : le seul clic est
//! celui d'un visiteur anonyme sur un bouton de bannière listé dans `cmp.toml`. Une bannière
//! absente de cette liste, ambiguë ou sans bouton direct n'est jamais cliquée : « à revoir ».

use std::collections::HashSet;
use std::sync::OnceLock;

use rgaa_core::CriterionStatus;
use rgaa_obscura::{ActionCapture, NetworkCapture, ObscuraBridge};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{CookieDepose, Nature, RequeteTierce, TraceursAuditor};

/// Identifiant déclaré dans `controles.toml`.
pub const CONTROLE_ID: &str = "traceurs.consentement";

/// Évalué dans la page : clique le bouton de la seule bannière reconnue, sinon explique pourquoi pas.
const SCRIPT: &str = r"(cmps, action) => {
  const visible = (el) => el.getClientRects().length > 0;
  const first = (selectors) => {
    for (const s of selectors) for (const el of document.querySelectorAll(s)) if (visible(el)) return el;
    return null;
  };
  const presentes = cmps.filter((c) => first(c.banniere));
  if (presentes.length === 0) return { fait: false, motif: 'aucune_banniere_reconnue' };
  if (presentes.length > 1) return { fait: false, motif: 'plusieurs_bannieres', cmp: presentes.map((c) => c.nom).join(',') };
  const cmp = presentes[0];
  const bouton = first(cmp[action]);
  if (!bouton) return { fait: false, motif: 'bouton_absent', cmp: cmp.nom };
  if (action === 'refuser' && cmp.refus_payant && new RegExp(cmp.refus_payant, 'i').test(bouton.textContent))
    return { fait: false, motif: 'refus_payant', cmp: cmp.nom };
  bouton.click();
  return { fait: true, cmp: cmp.nom };
}";

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Cmp {
    pub nom: String,
    /// Adresse versionnée d'où viennent les sélecteurs.
    pub source: String,
    pub banniere: Vec<String>,
    pub accepter: Vec<String>,
    pub refuser: Vec<String>,
    /// Expression régulière : un bouton de refus dont le texte la satisfait n'est pas cliqué.
    #[serde(default)]
    pub refus_payant: Option<String>,
}

#[derive(Debug, Error)]
pub enum ErreurConsentement {
    #[error("cmp.toml illisible : {0}")]
    Donnees(String),
    #[error("script du parcours : {0}")]
    Script(String),
    #[error("navigateur : {0}")]
    Navigateur(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Refuser,
    Accepter,
}

impl Action {
    fn cle(self) -> &'static str {
        match self {
            Self::Refuser => "refuser",
            Self::Accepter => "accepter",
        }
    }
}

/// Les CMP reconnues, lues une fois depuis `cmp.toml`.
pub fn cmps() -> Result<&'static [Cmp], ErreurConsentement> {
    #[derive(Deserialize)]
    struct Donnees {
        cmp: Vec<Cmp>,
    }
    static CMPS: OnceLock<Result<Vec<Cmp>, String>> = OnceLock::new();
    CMPS.get_or_init(|| {
        toml::from_str::<Donnees>(include_str!("../cmp.toml"))
            .map(|d| d.cmp)
            .map_err(|e| e.to_string())
    })
    .as_deref()
    .map_err(|e| ErreurConsentement::Donnees(e.clone()))
}

/// Script à évaluer dans la page pour `action`.
pub fn script(action: Action) -> Result<String, ErreurConsentement> {
    let cmps =
        serde_json::to_string(cmps()?).map_err(|e| ErreurConsentement::Script(e.to_string()))?;
    Ok(format!("({SCRIPT})({cmps}, \"{}\")", action.cle()))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "etat", rename_all = "snake_case")]
pub enum Banniere {
    Reconnue {
        cmp: String,
        source: String,
    },
    /// Aucun clic n'a eu lieu. `motif` : `aucune_banniere_reconnue`, `plusieurs_bannieres`,
    /// `bouton_absent`, `refus_payant` ou `pas_de_reponse`, par action.
    NonReconnue {
        motif: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RapportConsentement {
    pub controle: &'static str,
    /// `Fail` : traceur connu avant consentement ou malgré le refus ; `Pass` : aucun, bannière
    /// reconnue et parcours complet ; `NeedsReview` : parcours impossible ou page non observée.
    pub statut: CriterionStatus,
    pub libelle: String,
    pub banniere: Banniere,
    /// Chargement sans action (F-AUD-7).
    pub avant: crate::Inventaire,
    /// Tiers appelés après le clic sur « refuser ».
    pub malgre_refus: Vec<RequeteTierce>,
    /// Tiers appelés après le clic sur « accepter ».
    pub apres_acceptation: Vec<RequeteTierce>,
    /// Cookies apparus après le refus. Jamais qualifiés : la CMP mémorise elle-même le choix.
    pub cookies_apres_refus: Option<Vec<CookieDepose>>,
    pub cookies_apres_acceptation: Option<Vec<CookieDepose>>,
}

pub struct ParcoursConsentement;

impl ParcoursConsentement {
    /// Trois sessions navigateur séparées. `host_is_public` est la garde SSRF de l'appelant.
    pub async fn parcourir(
        bridge: &ObscuraBridge,
        url: &str,
        host_is_public: Option<&(dyn Fn(&str) -> bool + Sync)>,
    ) -> Result<RapportConsentement, ErreurConsentement> {
        let erreur = ErreurConsentement::Navigateur;
        let avant = bridge
            .capture_network_with_cookies(url, host_is_public)
            .await
            .map_err(erreur)?;
        let refus = bridge
            .capture_network_around_action(url, host_is_public, &script(Action::Refuser)?)
            .await
            .map_err(ErreurConsentement::Navigateur)?;
        let accept = bridge
            .capture_network_around_action(url, host_is_public, &script(Action::Accepter)?)
            .await
            .map_err(ErreurConsentement::Navigateur)?;
        Ok(Self::analyser(&avant, &refus, &accept))
    }

    #[must_use]
    pub fn analyser(
        avant: &NetworkCapture,
        refus: &ActionCapture,
        accept: &ActionCapture,
    ) -> RapportConsentement {
        let avant = TraceursAuditor::auditer(avant);
        let banniere = banniere(refus, accept);
        let malgre_refus = tierces(refus.apres.as_ref());
        let apres_acceptation = tierces(accept.apres.as_ref());
        let connus = |requetes: &[RequeteTierce]| {
            requetes
                .iter()
                .filter(|r| matches!(r.nature, Nature::TraceurConnu(_)))
                .count()
        };
        let (n_avant, n_refus, n_accept) = (
            connus(&avant.requetes_tierces),
            connus(&malgre_refus),
            connus(&apres_acceptation),
        );
        let reconnue = matches!(banniere, Banniere::Reconnue { .. });
        let statut = if n_avant + n_refus > 0 {
            CriterionStatus::Fail
        } else if reconnue && avant.statut == CriterionStatus::Pass {
            CriterionStatus::Pass
        } else {
            CriterionStatus::NeedsReview
        };
        let parcours = match &banniere {
            Banniere::Reconnue { cmp, .. } => format!("bannière {cmp} reconnue"),
            Banniere::NonReconnue { motif } if motif.contains("aucune_banniere_reconnue") => {
                format!("bannière non reconnue, à revoir ({motif})")
            }
            Banniere::NonReconnue { motif } => {
                format!("bannière non exploitable, à revoir ({motif})")
            }
        };
        let libelle = format!(
            "Parcours de consentement, inventaire minimum : {parcours}. Au moins {n_avant} requête(s) \
             vers un traceur connu avant consentement, {n_refus} malgré le refus, {n_accept} après \
             acceptation. Le navigateur ne charge pas tous les scripts et les listes ne sont pas \
             exhaustives : l'absence d'un traceur ici ne prouve pas son absence sur la page."
        );
        RapportConsentement {
            controle: CONTROLE_ID,
            statut,
            libelle,
            cookies_apres_refus: nouveaux_cookies(refus),
            cookies_apres_acceptation: nouveaux_cookies(accept),
            banniere,
            avant,
            malgre_refus,
            apres_acceptation,
        }
    }
}

/// Requêtes tierces d'une capture, qualifiées par les listes de F-AUD-7.
fn tierces(capture: Option<&NetworkCapture>) -> Vec<RequeteTierce> {
    capture
        .map(|c| {
            TraceursAuditor::auditer(&NetworkCapture {
                requests: c.requests.clone(),
                cookies: None,
            })
            .requetes_tierces
        })
        .unwrap_or_default()
}

/// Cookies présents après l'action et absents avant.
fn nouveaux_cookies(session: &ActionCapture) -> Option<Vec<CookieDepose>> {
    let apres = session.apres.as_ref()?.cookies.as_ref()?;
    let cle = |c: &rgaa_obscura::CapturedCookie| (c.domain.clone(), c.name.clone(), c.path.clone());
    let avant: HashSet<_> = session.avant.cookies.as_ref()?.iter().map(cle).collect();
    let nouveaux = apres.iter().filter(|c| !avant.contains(&cle(c)));
    Some(
        TraceursAuditor::auditer(&NetworkCapture {
            requests: Vec::new(),
            cookies: Some(nouveaux.cloned().collect()),
        })
        .cookies
        .unwrap_or_default(),
    )
}

/// `Ok(nom de la CMP)` si le script a cliqué, `Err(motif)` sinon.
fn issue(session: &ActionCapture) -> Result<String, String> {
    let Some(reponse) = &session.resultat else {
        return Err("pas_de_reponse".into());
    };
    let texte = |cle: &str| reponse[cle].as_str().map(str::to_owned);
    if reponse["fait"] == serde_json::json!(true) {
        texte("cmp").ok_or_else(|| "pas_de_reponse".into())
    } else {
        Err(texte("motif").unwrap_or_else(|| "pas_de_reponse".into()))
    }
}

fn banniere(refus: &ActionCapture, accept: &ActionCapture) -> Banniere {
    match (issue(refus), issue(accept)) {
        (Ok(a), Ok(b)) if a == b => Banniere::Reconnue {
            source: cmps()
                .ok()
                .and_then(|cmps| cmps.iter().find(|c| c.nom == a))
                .map(|c| c.source.clone())
                .unwrap_or_default(),
            cmp: a,
        },
        (refus, accept) => Banniere::NonReconnue {
            motif: [("refuser", refus), ("accepter", accept)]
                .into_iter()
                .map(|(action, issue)| match issue {
                    Ok(cmp) => format!("{action}: cliqué ({cmp})"),
                    Err(motif) => format!("{action}: {motif}"),
                })
                .collect::<Vec<_>>()
                .join(" ; "),
        },
    }
}
