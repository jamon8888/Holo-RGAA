//! Lecture des `robots.txt` des pages auditées (F-AUD-6), selon la RFC 9309 §2.3 à §2.5.
//!
//! Collecte à part de [`crate::Preuve`] : elle porte sur des pages, pas sur un domaine, et
//! n'altère pas l'empreinte des preuves déjà citées.

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use reqwest::header::{CONTENT_ENCODING, LOCATION};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{http, CollecteError, CollecteurDomaine, Lecture};

/// Le minimum qu'impose la RFC 9309 §2.5.
const MAX_OCTETS: usize = 500 * 1024;
/// RFC 9309 §2.3.1.2 : au moins cinq redirections, au-delà le fichier est « indisponible ».
const MAX_REDIRECTIONS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReponseRobots {
    pub statut: u16,
    /// Vide hors réponse 2xx.
    pub contenu: String,
    /// Fichier plus long que la limite : les lignes au-delà ne sont pas lues.
    pub tronque: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FichierRobots {
    /// URL demandée ; ses règles valent pour cette origine, même après redirection.
    pub url: String,
    pub reponse: Lecture<ReponseRobots>,
}

/// Le contenu haché d'une collecte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreuveRobots {
    /// Pages auditées, normalisées, sans fragment, triées.
    pub pages: Vec<String>,
    /// Un fichier par origine, trié par URL.
    pub fichiers: Vec<FichierRobots>,
}

impl PreuveRobots {
    pub fn sha256(&self) -> Result<String, CollecteError> {
        crate::empreinte(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollecteRobots {
    pub preuve: PreuveRobots,
    pub sha256: String,
    pub collectee_le: DateTime<Utc>,
}

impl CollecteurDomaine {
    /// Le `robots.txt` de chaque origine des pages. Une page non publique refuse toute la
    /// collecte, avant tout accès réseau.
    pub async fn collecter_robots(pages: &[&str]) -> Result<CollecteRobots, CollecteError> {
        let mut urls = BTreeSet::new();
        for page in pages {
            if !rgaa_spider::public_http_url(page) {
                return Err(CollecteError::UrlRefusee);
            }
            let mut url = Url::parse(page).map_err(|_| CollecteError::UrlRefusee)?;
            url.set_fragment(None);
            urls.insert(url);
        }
        if urls.is_empty() {
            return Err(CollecteError::AucunePage);
        }
        let origines = urls
            .iter()
            .map(|url| url.join("/robots.txt"))
            .collect::<Result<BTreeSet<_>, _>>()
            .map_err(|_| CollecteError::UrlRefusee)?;
        let client = http::client_public()?;
        let mut fichiers = Vec::new();
        for url in origines {
            fichiers.push(FichierRobots {
                url: url.to_string(),
                reponse: lire(&client, url, rgaa_spider::public_http_url).await,
            });
        }
        let preuve = PreuveRobots {
            pages: urls.iter().map(Url::to_string).collect(),
            fichiers,
        };
        Ok(CollecteRobots {
            sha256: preuve.sha256()?,
            preuve,
            collectee_le: Utc::now(),
        })
    }
}

async fn lire(
    client: &reqwest::Client,
    mut url: Url,
    autorisee: fn(&str) -> bool,
) -> Lecture<ReponseRobots> {
    let mut redirections = 0;
    let mut reponse = loop {
        let reponse = match client.get(url.clone()).send().await {
            Ok(reponse) => reponse,
            Err(erreur) => return Lecture::Echec(http::raison(&erreur)),
        };
        let suivante = reponse
            .status()
            .is_redirection()
            .then(|| reponse.headers().get(LOCATION))
            .flatten();
        let Some(suivante) = suivante.filter(|_| redirections < MAX_REDIRECTIONS) else {
            break reponse;
        };
        match suivante.to_str().ok().and_then(|s| url.join(s).ok()) {
            Some(suivante) if autorisee(suivante.as_str()) => url = suivante,
            _ => return Lecture::Echec("redirection refusée".into()),
        }
        redirections += 1;
    };
    let statut = reponse.status().as_u16();
    let mut octets = Vec::new();
    let mut tronque = false;
    if reponse.status().is_success() {
        // Le client ne décompresse pas et n'annonce aucun encodage : en recevoir un
        // donnerait un fichier illisible, qui passerait pour un fichier sans règle.
        if reponse
            .headers()
            .get(CONTENT_ENCODING)
            .is_some_and(|valeur| valeur != "identity")
        {
            return Lecture::Echec("robots.txt compressé sans qu'on l'ait demandé".into());
        }
        loop {
            match reponse.chunk().await {
                Ok(Some(morceau)) => octets.extend_from_slice(&morceau),
                Ok(None) => break,
                Err(erreur) => return Lecture::Echec(http::raison(&erreur)),
            }
            if octets.len() > MAX_OCTETS {
                // La dernière ligne, coupée, dirait autre chose que le fichier.
                let fin = octets[..MAX_OCTETS]
                    .iter()
                    .rposition(|&o| o == b'\n' || o == b'\r')
                    .unwrap_or(0);
                octets.truncate(fin);
                tronque = true;
                break;
            }
        }
    }
    Lecture::Lue(ReponseRobots {
        statut,
        contenu: String::from_utf8_lossy(&octets).into_owned(),
        tronque,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Sert `reponses[chemin /N]` ; `/robots.txt` vaut 0.
    async fn serveur(reponses: Vec<String>) -> Url {
        let ecoute = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/robots.txt", ecoute.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut tcp, _)) = ecoute.accept().await {
                let mut tampon = [0; 4096];
                let lus = tcp.read(&mut tampon).await.unwrap_or(0);
                let rang = String::from_utf8_lossy(&tampon[..lus])
                    .split_whitespace()
                    .nth(1)
                    .and_then(|chemin| chemin.trim_start_matches('/').parse::<usize>().ok())
                    .unwrap_or(0);
                if let Some(reponse) = reponses.get(rang) {
                    let _ = tcp.write_all(reponse.as_bytes()).await;
                    let _ = tcp.shutdown().await;
                }
            }
        });
        Url::parse(&url).unwrap()
    }

    fn page(statut: &str, en_tetes: &str, corps: &str) -> String {
        format!(
            "HTTP/1.1 {statut}\r\n{en_tetes}content-length: {}\r\nconnection: close\r\n\r\n{corps}",
            corps.len()
        )
    }

    fn vers(destination: &str) -> String {
        page("301 Moved", &format!("location: {destination}\r\n"), "")
    }

    // La garde publique refuserait 127.0.0.1 : les serveurs locaux passent par le client nu.
    async fn lire_local(reponses: Vec<String>) -> Lecture<ReponseRobots> {
        let url = serveur(reponses).await;
        lire(&http::client().build().unwrap(), url, |_| true).await
    }

    fn lue(statut: u16, contenu: &str, tronque: bool) -> Lecture<ReponseRobots> {
        Lecture::Lue(ReponseRobots {
            statut,
            contenu: contenu.into(),
            tronque,
        })
    }

    #[tokio::test]
    async fn contenu_lu_apres_cinq_redirections() {
        let mut reponses: Vec<String> = (1..=5).map(|n| vers(&format!("/{n}"))).collect();
        reponses.push(page("200 OK", "", "User-agent: *\n"));
        assert_eq!(
            lire_local(reponses).await,
            lue(200, "User-agent: *\n", false)
        );
    }

    #[tokio::test]
    async fn une_sixieme_redirection_n_est_pas_suivie() {
        let reponses = (1..=6).map(|n| vers(&format!("/{n}"))).collect();
        assert_eq!(lire_local(reponses).await, lue(301, "", false));
    }

    #[tokio::test]
    async fn le_statut_d_erreur_est_conserve_sans_corps() {
        for (ligne, statut) in [("404 Not Found", 404), ("503 Unavailable", 503)] {
            let reponses = vec![page(ligne, "", "<html>")];
            assert_eq!(lire_local(reponses).await, lue(statut, "", false));
        }
    }

    #[tokio::test]
    async fn fichier_trop_long_coupe_a_la_derniere_ligne_entiere() {
        let debut = "User-agent: *\n";
        let corps = format!("{debut}Disallow: /{}\n", "a".repeat(MAX_OCTETS));
        let lu = lire_local(vec![page("200 OK", "", &corps)]).await;
        assert_eq!(lu, lue(200, debut.trim_end(), true));
    }

    #[tokio::test]
    async fn encodage_non_demande_et_redirection_privee_sont_des_echecs() {
        let compresse = vec![page("200 OK", "content-encoding: gzip\r\n", "x")];
        assert!(matches!(lire_local(compresse).await, Lecture::Echec(_)));

        let url = serveur(vec![vers("http://10.0.0.1/robots.txt")]).await;
        let client = http::client().build().unwrap();
        let lu = lire(&client, url, rgaa_spider::public_http_url).await;
        assert_eq!(lu, Lecture::Echec("redirection refusée".into()));
    }

    #[tokio::test]
    async fn pages_privees_ou_absentes_refusees_avant_le_reseau() {
        let refus =
            CollecteurDomaine::collecter_robots(&["https://exemple.fr/", "http://127.0.0.1/admin"])
                .await;
        assert!(matches!(refus, Err(CollecteError::UrlRefusee)));
        let vide = CollecteurDomaine::collecter_robots(&[]).await;
        assert!(matches!(vide, Err(CollecteError::AucunePage)));
    }
}
