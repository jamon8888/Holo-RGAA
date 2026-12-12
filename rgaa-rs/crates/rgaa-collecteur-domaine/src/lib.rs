//! Collecteur Domaine (F-MES-2, F-MES-3) : la preuve que lisent les auditeurs
//! délivrabilité (F-AUD-2), sécurité passive (F-AUD-3) et lisibilité par les moteurs IA
//! (F-AUD-6, collecte à part des `robots.txt`).
//!
//! Observation passive au sens de R12 : lectures DNS publiques et visite `GET` anonyme.
//! Ce crate **ne rend aucun verdict**.
//!
//! La détection de stack (F-CAR-3, [`DetecteurStack`]) lit une page déjà observée, sans réseau.
//!
//! ```no_run
//! # async fn exemple() -> Result<(), rgaa_collecteur_domaine::CollecteError> {
//! use rgaa_collecteur_domaine::{CollecteurDomaine, Lecture, ResolveurPublic};
//!
//! let resolveur = ResolveurPublic::cloudflare()?;
//! let collecte = CollecteurDomaine::collecter("https://www.exemple.fr/", &resolveur).await?;
//! match &collecte.preuve.spf {
//!     Lecture::Lue(spf) if spf.is_empty() => { /* absent */ }
//!     Lecture::Lue(_spf) => { /* présent ; plus d'un enregistrement est possible */ }
//!     Lecture::NonApplicable => { /* pas de nom de domaine (URL à adresse IP) */ }
//!     Lecture::Echec(_raison) => { /* non lu : « à revoir », jamais « absent » */ }
//! }
//! assert_eq!(collecte.preuve.sha256()?, collecte.sha256);
//! # Ok(())
//! # }
//! ```

mod dns;
mod http;
mod llms_txt;
mod robots;
mod stack;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::{Host, Url};

pub use dns::{Mx, ResolveurDns, ResolveurPublic};
pub use http::{Certificat, ReponseHttp};
pub use llms_txt::{
    collecter_llms_txt, CollecteLlmsTxt, EtatLlmsTxt, PreuveLlmsTxt, LIMITE_OCTETS_DECODED,
};
pub use robots::{CollecteRobots, FichierRobots, PreuveRobots, ReponseRobots};
pub use stack::{Composant, DetecteurStack, Observation, SourceStack};

#[derive(Debug, thiserror::Error)]
pub enum CollecteError {
    #[error("URL refusée : seule une URL HTTP(S) publique, sans identifiants, est collectée")]
    UrlRefusee,
    #[error("résolveur DNS : {0}")]
    Resolveur(String),
    #[error("aucune page à collecter")]
    AucunePage,
    #[error("client HTTP : {0}")]
    Client(String),
    #[error("sérialisation de la preuve : {0}")]
    Serialisation(#[from] serde_json::Error),
}

/// Issue d'une lecture. Pour les enregistrements DNS, `Lue` d'une liste vide vaut « absent ».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "etat", content = "valeur")]
pub enum Lecture<T> {
    Lue(T),
    /// La question n'a pas de sens pour cette URL.
    NonApplicable,
    /// Rien n'a pu être observé ; la raison est conservée.
    Echec(String),
}

/// Le contenu haché d'une collecte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preuve {
    /// URL demandée, normalisée.
    pub url: String,
    /// Domaine enregistrable (liste des suffixes publics) interrogé en DNS :
    /// `www.exemple.co.uk` donne `exemple.co.uk`.
    pub domaine: Option<String>,
    /// Serveurs DNS interrogés.
    pub resolveur: String,
    /// Enregistrements TXT `v=spf1` du domaine, triés.
    pub spf: Lecture<Vec<String>>,
    /// Enregistrements TXT `v=DMARC1` de `_dmarc.<domaine>`, triés.
    pub dmarc: Lecture<Vec<String>>,
    pub mx: Lecture<Vec<Mx>>,
    /// Certificat du premier saut HTTPS ; `NonApplicable` si tout est en HTTP.
    pub certificat: Lecture<Certificat>,
    pub http: Lecture<ReponseHttp>,
}

impl Preuve {
    /// SHA-256 hexadécimal de la sérialisation JSON : ordre des champs fixe, listes et
    /// en-têtes triés.
    pub fn sha256(&self) -> Result<String, CollecteError> {
        empreinte(self)
    }
}

fn empreinte(preuve: &impl Serialize) -> Result<String, CollecteError> {
    let octets = serde_json::to_vec(preuve)?;
    Ok(format!("{:x}", Sha256::digest(octets)))
}

/// Une preuve, son empreinte et sa date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collecte {
    pub preuve: Preuve,
    pub sha256: String,
    /// Hors empreinte, comme `captured_at` des citations. Date de référence pour l'expiration.
    pub collectee_le: DateTime<Utc>,
}

pub struct CollecteurDomaine;

impl CollecteurDomaine {
    /// Collecte DNS, certificat et en-têtes d'une URL publique.
    ///
    /// Une lecture qui échoue est consignée dans la preuve ([`Lecture::Echec`]) ; seule une
    /// URL refusée ou un défaut interne rend une erreur, avant tout accès réseau.
    pub async fn collecter<R: ResolveurDns>(
        url: &str,
        resolveur: &R,
    ) -> Result<Collecte, CollecteError> {
        if !rgaa_spider::public_http_url(url) {
            return Err(CollecteError::UrlRefusee);
        }
        let url = Url::parse(url).map_err(|_| CollecteError::UrlRefusee)?;
        let domaine = domaine_enregistrable(&url);
        let client = http::client_public()?;
        let (dns, visite) = tokio::join!(
            dns::lire(resolveur, domaine.as_deref()),
            http::visiter(&client, url.clone(), rgaa_spider::public_http_url)
        );
        let preuve = Preuve {
            url: url.to_string(),
            domaine,
            resolveur: resolveur.nom(),
            spf: dns.spf,
            dmarc: dns.dmarc,
            mx: dns.mx,
            certificat: visite.certificat,
            http: visite.reponse,
        };
        Ok(Collecte {
            sha256: preuve.sha256()?,
            preuve,
            collectee_le: Utc::now(),
        })
    }
}

fn domaine_enregistrable(url: &Url) -> Option<String> {
    match url.host() {
        Some(Host::Domain(hote)) => psl::domain_str(hote.trim_end_matches('.')).map(str::to_owned),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct JamaisAppele;

    impl ResolveurDns for JamaisAppele {
        fn nom(&self) -> String {
            unreachable!("URL refusée avant toute lecture")
        }
        async fn txt(&self, _nom: &str) -> Result<Vec<String>, String> {
            unreachable!("URL refusée avant toute lecture")
        }
        async fn mx(&self, _nom: &str) -> Result<Vec<Mx>, String> {
            unreachable!("URL refusée avant toute lecture")
        }
    }

    #[tokio::test]
    async fn adresses_privees_et_hotes_internes_refuses() {
        for url in [
            "http://127.0.0.1/",
            "https://10.0.0.1/",
            "https://192.168.1.1/",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]/",
            "http://0x7f000001/",
            "http://localhost/",
            "ftp://exemple.fr/",
        ] {
            let issue = CollecteurDomaine::collecter(url, &JamaisAppele).await;
            assert!(matches!(issue, Err(CollecteError::UrlRefusee)), "{url}");
        }
    }

    #[test]
    fn domaine_enregistrable_selon_les_suffixes_publics() {
        let domaine = |u| domaine_enregistrable(&Url::parse(u).unwrap());
        assert_eq!(
            domaine("https://www.exemple.fr./a").as_deref(),
            Some("exemple.fr")
        );
        assert_eq!(
            domaine("https://a.b.exemple.co.uk/").as_deref(),
            Some("exemple.co.uk")
        );
        assert_eq!(domaine("https://93.184.216.34/"), None);
    }

    #[test]
    fn empreinte_stable_et_sensible_au_contenu() {
        let mut preuve = Preuve {
            url: "https://exemple.fr/".into(),
            domaine: Some("exemple.fr".into()),
            resolveur: "1.1.1.1".into(),
            spf: Lecture::Lue(vec!["v=spf1 -all".into()]),
            dmarc: Lecture::Lue(vec![]),
            mx: Lecture::Echec("SERVFAIL".into()),
            certificat: Lecture::NonApplicable,
            http: Lecture::NonApplicable,
        };
        let empreinte = preuve.sha256().unwrap();
        // Valeur figée : un changement de sérialisation invaliderait les preuves déjà citées.
        assert_eq!(
            empreinte,
            "5953c539cd9c3863f9f60d080fff89f5d535d8fc7c2b10d71f20d517d6efc46c"
        );

        let relue: Preuve = serde_json::from_str(&serde_json::to_string(&preuve).unwrap()).unwrap();
        assert_eq!(relue.sha256().unwrap(), empreinte);

        preuve.dmarc = Lecture::Lue(vec!["v=DMARC1; p=reject".into()]);
        assert_ne!(preuve.sha256().unwrap(), empreinte);
    }
}
