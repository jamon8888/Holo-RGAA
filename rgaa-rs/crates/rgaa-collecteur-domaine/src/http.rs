//! Visite HTTP : en-têtes de la page et certificat TLS du serveur.

use std::collections::BTreeMap;
use std::error::Error;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::header::{HeaderMap, LOCATION, SET_COOKIE};
use serde::{Deserialize, Serialize};
use url::Url;
use x509_cert::certificate::{CertificateInner, Raw};
use x509_cert::der::Decode;
use x509_cert::ext::pkix::name::GeneralName;
use x509_cert::ext::pkix::SubjectAltName;
use x509_cert::time::Time;

use crate::{CollecteError, Lecture};

const DELAI: Duration = Duration::from_secs(20);
const MAX_REDIRECTIONS: usize = 10;

/// Certificat feuille présenté par le serveur, **sans validation** : il est lu même expiré,
/// auto-signé ou émis pour un autre nom. La confiance de la chaîne n'est donc pas établie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Certificat {
    /// Hôte qui a présenté le certificat.
    pub hote: String,
    /// Nom distinctif de l'émetteur (RFC 4514).
    pub emetteur: String,
    pub pas_avant: DateTime<Utc>,
    pub pas_apres: DateTime<Utc>,
    /// Noms DNS et adresses IP du SAN, triés.
    pub san: Vec<String>,
}

/// Réponse finale, après redirections.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReponseHttp {
    pub url_finale: String,
    pub statut: u16,
    /// Noms en minuscules ; valeurs répétées dans l'ordre reçu. Les valeurs des cookies sont
    /// masquées, leurs attributs conservés.
    pub en_tetes: BTreeMap<String, Vec<String>>,
}

pub(crate) struct LecturesHttp {
    pub certificat: Lecture<Certificat>,
    pub reponse: Lecture<ReponseHttp>,
}

/// Client commun, sans garde réseau : l'appelant ajoute `PublicResolver`.
pub(crate) fn client() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .tls_backend_rustls()
        // Observation seule, aucun secret envoyé : un certificat invalide doit être lu, pas rejeté.
        .tls_danger_accept_invalid_certs(true)
        .tls_info(true)
        // Un proxy ou une redirection automatique contourneraient la garde.
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        // La décompression retirerait `content-encoding` et `content-length`.
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .timeout(DELAI)
        .user_agent(concat!(
            "Mozilla/5.0 (compatible; ",
            env!("CARGO_PKG_NAME"),
            ")"
        ))
}

pub(crate) fn client_public() -> Result<reqwest::Client, CollecteError> {
    client()
        .dns_resolver(Arc::new(rgaa_spider::PublicResolver))
        .build()
        .map_err(|e| CollecteError::Client(e.to_string()))
}

/// Client de lecture dont les chunks de réponse sont décompressés par reqwest.
pub(crate) fn client_public_decoded() -> Result<reqwest::Client, CollecteError> {
    reqwest::Client::builder()
        .tls_backend_rustls()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .gzip(true)
        .brotli(true)
        .deflate(true)
        .zstd(true)
        .timeout(DELAI)
        .dns_resolver(Arc::new(rgaa_spider::PublicResolver))
        .user_agent(concat!(
            "Mozilla/5.0 (compatible; ",
            env!("CARGO_PKG_NAME"),
            ")"
        ))
        .build()
        .map_err(|e| CollecteError::Client(e.to_string()))
}

pub(crate) fn raison(erreur: &dyn Error) -> String {
    let mut texte = erreur.to_string();
    let mut source = erreur.source();
    while let Some(cause) = source {
        texte = format!("{texte} : {cause}");
        source = cause.source();
    }
    texte
}

/// Suit les redirections une à une, chaque destination repassant par `autorisee`.
/// Le certificat retenu est celui du premier saut HTTPS : c'est celui que le visiteur
/// rencontre sur l'URL demandée.
pub(crate) async fn visiter(
    client: &reqwest::Client,
    mut url: Url,
    autorisee: fn(&str) -> bool,
) -> LecturesHttp {
    let mut certificat = None;
    let mut issue = Lecture::Echec(format!("plus de {MAX_REDIRECTIONS} redirections"));
    for _ in 0..=MAX_REDIRECTIONS {
        let reponse = match client.get(url.clone()).send().await {
            Ok(reponse) => reponse,
            Err(erreur) => {
                let texte = raison(&erreur);
                if url.scheme() == "https" {
                    certificat.get_or_insert_with(|| Lecture::Echec(texte.clone()));
                }
                issue = Lecture::Echec(texte);
                break;
            }
        };
        if url.scheme() == "https" {
            certificat.get_or_insert_with(|| lire_certificat(&url, &reponse));
        }
        let suivante = reponse
            .status()
            .is_redirection()
            .then(|| reponse.headers().get(LOCATION))
            .flatten();
        let Some(suivante) = suivante else {
            issue = Lecture::Lue(ReponseHttp {
                url_finale: url.to_string(),
                statut: reponse.status().as_u16(),
                en_tetes: en_tetes(reponse.headers()),
            });
            break;
        };
        let suivante = suivante.to_str().ok().and_then(|s| url.join(s).ok());
        match suivante {
            Some(suivante) if autorisee(suivante.as_str()) => url = suivante,
            _ => {
                issue = Lecture::Echec("redirection refusée".into());
                break;
            }
        }
    }
    LecturesHttp {
        // Aucun saut HTTPS : pas de certificat à lire.
        certificat: certificat.unwrap_or(match issue {
            Lecture::Echec(ref texte) => Lecture::Echec(texte.clone()),
            _ => Lecture::NonApplicable,
        }),
        reponse: issue,
    }
}

fn lire_certificat(url: &Url, reponse: &reqwest::Response) -> Lecture<Certificat> {
    let der = reponse
        .extensions()
        .get::<reqwest::tls::TlsInfo>()
        .and_then(|info| info.peer_certificate());
    let (Some(der), Some(hote)) = (der, url.host_str()) else {
        return Lecture::Echec("le serveur n'a présenté aucun certificat".into());
    };
    match analyser_certificat(hote, der) {
        Ok(certificat) => Lecture::Lue(certificat),
        Err(erreur) => Lecture::Echec(format!("certificat illisible : {erreur}")),
    }
}

fn analyser_certificat(hote: &str, der: &[u8]) -> Result<Certificat, x509_cert::der::Error> {
    // `Raw` : on observe aussi les certificats hors profil RFC 5280.
    let certificat = CertificateInner::<Raw>::from_der(der)?;
    let tbs = certificat.tbs_certificate();
    let date = |t: &Time| DateTime::<Utc>::from(std::time::UNIX_EPOCH + t.to_unix_duration());
    let mut san: Vec<String> = tbs
        .get_extension::<SubjectAltName>()?
        .map(|(_, noms)| noms.0)
        .unwrap_or_default()
        .iter()
        .filter_map(|nom| match nom {
            GeneralName::DnsName(dns) => Some(dns.as_str().to_owned()),
            GeneralName::IpAddress(octets) => {
                let octets = octets.as_bytes();
                <[u8; 4]>::try_from(octets)
                    .map(IpAddr::from)
                    .or_else(|_| <[u8; 16]>::try_from(octets).map(IpAddr::from))
                    .ok()
                    .map(|ip| ip.to_string())
            }
            _ => None,
        })
        .collect();
    san.sort();
    Ok(Certificat {
        hote: hote.to_owned(),
        emetteur: tbs.issuer().to_string(),
        pas_avant: date(&tbs.validity().not_before),
        pas_apres: date(&tbs.validity().not_after),
        san,
    })
}

fn en_tetes(brut: &HeaderMap) -> BTreeMap<String, Vec<String>> {
    let mut en_tetes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (nom, valeur) in brut {
        let mut valeur = String::from_utf8_lossy(valeur.as_bytes()).into_owned();
        if nom == SET_COOKIE {
            valeur = masquer_cookie(&valeur);
        }
        en_tetes.entry(nom.to_string()).or_default().push(valeur);
    }
    en_tetes
}

/// Un identifiant de session n'a rien à faire dans un dossier de preuves.
fn masquer_cookie(valeur: &str) -> String {
    let fin = valeur.find(';').unwrap_or(valeur.len());
    let (paire, attributs) = valeur.split_at(fin);
    let nom = paire.split_once('=').map_or("", |(nom, _)| nom);
    format!("{nom}=***{attributs}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_rustls::rustls::crypto::aws_lc_rs;
    use tokio_rustls::rustls::pki_types::pem::PemObject;
    use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};
    use tokio_rustls::rustls::ServerConfig;
    use tokio_rustls::TlsAcceptor;

    const OK: &str = "HTTP/1.1 200 OK\r\ncontent-length: 0\r\ncontent-encoding: gzip\r\n\
        Strict-Transport-Security: max-age=1\r\nset-cookie: sid=secret; Secure; HttpOnly\r\n\
        connection: close\r\n\r\n";

    async fn repondre<S: AsyncRead + AsyncWrite + Unpin>(mut flux: S, reponse: &str) {
        let mut tampon = [0; 4096];
        if flux.read(&mut tampon).await.is_ok() {
            let _ = flux.write_all(reponse.as_bytes()).await;
            let _ = flux.shutdown().await;
        }
    }

    async fn serveur_tls(cert: &str, cle: &str) -> Url {
        let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from_pem_slice(cert.as_bytes()).unwrap()],
                PrivateKeyDer::from_pem_slice(cle.as_bytes()).unwrap(),
            )
            .unwrap();
        let accepteur = TlsAcceptor::from(Arc::new(config));
        let ecoute = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("https://{}/", ecoute.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((tcp, _)) = ecoute.accept().await {
                if let Ok(flux) = accepteur.accept(tcp).await {
                    repondre(flux, OK).await;
                }
            }
        });
        Url::parse(&url).unwrap()
    }

    async fn serveur_http(reponse: String) -> Url {
        let ecoute = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", ecoute.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((tcp, _)) = ecoute.accept().await {
                repondre(tcp, &reponse).await;
            }
        });
        Url::parse(&url).unwrap()
    }

    fn vers(destination: &str) -> String {
        format!("HTTP/1.1 301 Moved\r\nlocation: {destination}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
    }

    // La garde publique refuserait 127.0.0.1 : les serveurs locaux passent par le client nu.
    async fn visiter_local(url: Url, autorisee: fn(&str) -> bool) -> LecturesHttp {
        visiter(&client().build().unwrap(), url, autorisee).await
    }

    fn certificat(lectures: &LecturesHttp) -> &Certificat {
        match &lectures.certificat {
            Lecture::Lue(certificat) => certificat,
            autre => panic!("certificat attendu : {autre:?}"),
        }
    }

    fn reponse(lectures: &LecturesHttp) -> &ReponseHttp {
        match &lectures.reponse {
            Lecture::Lue(reponse) => reponse,
            autre => panic!("réponse attendue : {autre:?}"),
        }
    }

    #[tokio::test]
    async fn certificat_valide_et_en_tetes() {
        let url = serveur_tls(
            include_str!("../tests/fixtures/valide.pem"),
            include_str!("../tests/fixtures/valide.key.pem"),
        )
        .await;
        let lu = visiter_local(url, |_| true).await;
        let cert = certificat(&lu);
        assert_eq!(cert.hote, "127.0.0.1");
        assert_eq!(cert.emetteur, "CN=Autorite de test valide");
        assert_eq!(cert.pas_avant.to_rfc3339(), "2020-01-01T00:00:00+00:00");
        assert_eq!(cert.pas_apres.to_rfc3339(), "2049-01-01T00:00:00+00:00");
        assert_eq!(cert.san, ["127.0.0.1", "valide.test"]);

        let page = reponse(&lu);
        assert_eq!(page.statut, 200);
        assert_eq!(page.en_tetes["strict-transport-security"], ["max-age=1"]);
        assert_eq!(page.en_tetes["content-encoding"], ["gzip"]);
        assert_eq!(page.en_tetes["set-cookie"], ["sid=***; Secure; HttpOnly"]);
    }

    #[tokio::test]
    async fn certificat_expire_lu_quand_meme() {
        let url = serveur_tls(
            include_str!("../tests/fixtures/expire.pem"),
            include_str!("../tests/fixtures/expire.key.pem"),
        )
        .await;
        let lu = visiter_local(url, |_| true).await;
        let cert = certificat(&lu);
        assert_eq!(cert.pas_apres.to_rfc3339(), "2001-01-01T00:00:00+00:00");
        assert!(cert.pas_apres < Utc::now());
        assert_eq!(reponse(&lu).statut, 200);
    }

    #[tokio::test]
    async fn en_http_pas_de_certificat_puis_celui_de_la_redirection() {
        let page = serveur_http(OK.into()).await;
        let lu = visiter_local(page, |_| true).await;
        assert_eq!(lu.certificat, Lecture::NonApplicable);

        let cible = serveur_tls(
            include_str!("../tests/fixtures/expire.pem"),
            include_str!("../tests/fixtures/expire.key.pem"),
        )
        .await;
        let depart = serveur_http(vers(cible.as_str())).await;
        let lu = visiter_local(depart, |_| true).await;
        assert_eq!(reponse(&lu).url_finale, cible.as_str());
        assert_eq!(certificat(&lu).emetteur, "CN=Autorite de test expiree");
    }

    #[tokio::test]
    async fn redirection_vers_une_ip_privee_refusee() {
        let depart = serveur_http(vers("http://10.0.0.1/")).await;
        let lu = visiter_local(depart, rgaa_spider::public_http_url).await;
        let refus = "redirection refusée".to_owned();
        assert_eq!(lu.reponse, Lecture::Echec(refus.clone()));
        assert_eq!(lu.certificat, Lecture::Echec(refus));
    }

    #[tokio::test]
    async fn le_client_public_refuse_un_nom_qui_resout_en_local() {
        let mut url = serveur_http(OK.into()).await;
        url.set_host(Some("localhost")).unwrap();
        let lu = visiter(&client_public().unwrap(), url, |_| true).await;
        let Lecture::Echec(refus) = lu.reponse else {
            panic!("le serveur local ne doit pas être joint");
        };
        assert!(refus.contains("forbidden host"), "{refus}");
    }

    #[tokio::test]
    async fn serveur_injoignable_est_un_echec() {
        let ferme = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("https://{}/", ferme.local_addr().unwrap());
        drop(ferme);
        let lu = visiter_local(Url::parse(&url).unwrap(), |_| true).await;
        assert!(matches!(lu.certificat, Lecture::Echec(_)));
        assert!(matches!(lu.reponse, Lecture::Echec(_)));
    }

    #[test]
    fn un_cookie_sans_nom_est_entierement_masque() {
        assert_eq!(masquer_cookie("secret"), "=***");
    }
}
