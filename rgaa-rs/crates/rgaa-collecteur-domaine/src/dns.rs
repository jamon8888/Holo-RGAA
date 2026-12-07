//! Lecture DNS : SPF, DMARC, MX, auprès d'un résolveur public explicite.

use std::future::Future;
use std::net::IpAddr;

use hickory_resolver::config::{NameServerConfig, ResolverConfig, CLOUDFLARE};
use hickory_resolver::net::runtime::TokioRuntimeProvider;
use hickory_resolver::net::NetError;
use hickory_resolver::proto::rr::RData;
use hickory_resolver::TokioResolver;
use serde::{Deserialize, Serialize};

use crate::{CollecteError, Lecture};

/// Un enregistrement MX. Un `serveur` égal à `.` est un « null MX » (RFC 7505).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Mx {
    pub preference: u16,
    pub serveur: String,
}

/// Résolveur DNS injectable.
///
/// Contrat : `Ok(vec![])` signifie « aucun enregistrement » (NXDOMAIN ou réponse vide) ;
/// `Err` signifie « lecture impossible » et ne doit jamais devenir une absence.
pub trait ResolveurDns: Sync {
    /// Identité du résolveur, versée à la preuve.
    fn nom(&self) -> String;
    /// Enregistrements TXT, chaque enregistrement recollé (RFC 7208 §3.3).
    fn txt(&self, nom: &str) -> impl Future<Output = Result<Vec<String>, String>> + Send;
    fn mx(&self, nom: &str) -> impl Future<Output = Result<Vec<Mx>, String>> + Send;
}

/// Résolveur `hickory` interrogeant des serveurs désignés, jamais ceux du système.
pub struct ResolveurPublic {
    resolveur: TokioResolver,
    serveurs: Vec<IpAddr>,
}

impl ResolveurPublic {
    /// Cloudflare (1.1.1.1) : ne filtre pas les réponses.
    pub fn cloudflare() -> Result<Self, CollecteError> {
        Self::new(CLOUDFLARE.ips)
    }

    pub fn new(serveurs: &[IpAddr]) -> Result<Self, CollecteError> {
        Self::depuis(
            serveurs
                .iter()
                .map(|&ip| NameServerConfig::udp_and_tcp(ip))
                .collect(),
        )
    }

    fn depuis(serveurs: Vec<NameServerConfig>) -> Result<Self, CollecteError> {
        let ips = serveurs.iter().map(|s| s.ip).collect();
        let mut constructeur = TokioResolver::builder_with_config(
            ResolverConfig::from_parts(None, vec![], serveurs),
            TokioRuntimeProvider::default(),
        );
        // hickory 0.26 : avec deux serveurs en parallèle, deux réponses tronquées font abandonner
        // avant tout essai en TCP (gros TXT SPF illisibles). Un serveur à la fois.
        constructeur.options_mut().num_concurrent_reqs = 1;
        let resolveur = constructeur
            .build()
            .map_err(|e| CollecteError::Resolveur(e.to_string()))?;
        Ok(Self {
            resolveur,
            serveurs: ips,
        })
    }
}

fn absent_ou_echec<T>(erreur: NetError) -> Result<Vec<T>, String> {
    if erreur.is_no_records_found() {
        Ok(Vec::new())
    } else {
        Err(erreur.to_string())
    }
}

impl ResolveurDns for ResolveurPublic {
    fn nom(&self) -> String {
        let ips: Vec<String> = self.serveurs.iter().map(IpAddr::to_string).collect();
        ips.join(",")
    }

    async fn txt(&self, nom: &str) -> Result<Vec<String>, String> {
        match self.resolveur.txt_lookup(nom).await {
            Ok(reponse) => Ok(reponse
                .answers()
                .iter()
                .filter_map(|r| match &r.data {
                    RData::TXT(txt) => {
                        Some(String::from_utf8_lossy(&txt.txt_data.concat()).into_owned())
                    }
                    _ => None,
                })
                .collect()),
            Err(erreur) => absent_ou_echec(erreur),
        }
    }

    async fn mx(&self, nom: &str) -> Result<Vec<Mx>, String> {
        match self.resolveur.mx_lookup(nom).await {
            Ok(reponse) => Ok(reponse
                .answers()
                .iter()
                .filter_map(|r| match &r.data {
                    RData::MX(mx) => Some(Mx {
                        preference: mx.preference,
                        serveur: mx.exchange.to_ascii(),
                    }),
                    _ => None,
                })
                .collect()),
            Err(erreur) => absent_ou_echec(erreur),
        }
    }
}

/// `v=spf1` suivi d'une espace ou de la fin (RFC 7208 §4.5).
fn est_spf(txt: &str) -> bool {
    let version = txt.split(' ').next().unwrap_or_default();
    version.eq_ignore_ascii_case("v=spf1")
}

/// Première balise `v=DMARC1`, espaces tolérées (RFC 7489 §6.4).
fn est_dmarc(txt: &str) -> bool {
    let version: String = txt
        .split(';')
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .collect();
    version.eq_ignore_ascii_case("v=DMARC1")
}

fn lecture<T: Ord>(
    resultat: Result<Vec<T>, String>,
    garder: impl Fn(&T) -> bool,
) -> Lecture<Vec<T>> {
    match resultat {
        Ok(mut valeurs) => {
            valeurs.retain(garder);
            // Les serveurs DNS font tourner l'ordre des réponses ; le hachage ne doit pas en dépendre.
            valeurs.sort();
            Lecture::Lue(valeurs)
        }
        Err(raison) => Lecture::Echec(raison),
    }
}

pub(crate) struct LecturesDns {
    pub spf: Lecture<Vec<String>>,
    pub dmarc: Lecture<Vec<String>>,
    pub mx: Lecture<Vec<Mx>>,
}

pub(crate) async fn lire<R: ResolveurDns>(resolveur: &R, domaine: Option<&str>) -> LecturesDns {
    let Some(domaine) = domaine else {
        return LecturesDns {
            spf: Lecture::NonApplicable,
            dmarc: Lecture::NonApplicable,
            mx: Lecture::NonApplicable,
        };
    };
    // Le point final interdit tout suffixe de recherche.
    let apex = format!("{domaine}.");
    let politique = format!("_dmarc.{domaine}.");
    let (spf, dmarc, mx) = tokio::join!(
        resolveur.txt(&apex),
        resolveur.txt(&politique),
        resolveur.mx(&apex)
    );
    LecturesDns {
        spf: lecture(spf, |t| est_spf(t)),
        dmarc: lecture(dmarc, |t| est_dmarc(t)),
        mx: lecture(mx, |_| true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hickory_resolver::net::{DnsError, NoRecords};
    use hickory_resolver::proto::op::{Query, ResponseCode};
    use std::collections::HashMap;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, UdpSocket};

    #[derive(Default)]
    struct Simule {
        txt: HashMap<&'static str, Result<Vec<&'static str>, &'static str>>,
        mx: Vec<(u16, &'static str)>,
    }

    impl ResolveurDns for Simule {
        fn nom(&self) -> String {
            "simulé".into()
        }
        async fn txt(&self, nom: &str) -> Result<Vec<String>, String> {
            match self.txt.get(nom) {
                Some(Ok(v)) => Ok(v.iter().map(ToString::to_string).collect()),
                Some(Err(e)) => Err((*e).into()),
                None => Ok(Vec::new()),
            }
        }
        async fn mx(&self, _nom: &str) -> Result<Vec<Mx>, String> {
            Ok(self
                .mx
                .iter()
                .map(|&(preference, serveur)| Mx {
                    preference,
                    serveur: serveur.into(),
                })
                .collect())
        }
    }

    fn avec_txt(nom: &'static str, valeurs: Vec<&'static str>) -> Simule {
        Simule {
            txt: HashMap::from([(nom, Ok(valeurs))]),
            ..Simule::default()
        }
    }

    fn lues<T: Clone>(lecture: &Lecture<Vec<T>>) -> Vec<T> {
        match lecture {
            Lecture::Lue(v) => v.clone(),
            _ => panic!("lecture attendue"),
        }
    }

    #[tokio::test]
    async fn spf_present_absent_multiple() {
        let present = avec_txt(
            "exemple.fr.",
            vec!["google-site-verification=x", "v=spf1 -all", "v=spf10 -all"],
        );
        let lu = lire(&present, Some("exemple.fr")).await;
        assert_eq!(lues(&lu.spf), ["v=spf1 -all"]);

        let absent = lire(&Simule::default(), Some("exemple.fr")).await;
        assert!(lues(&absent.spf).is_empty());

        let multiple = avec_txt("exemple.fr.", vec!["v=spf1 ~all", "V=SPF1 -all"]);
        let lu = lire(&multiple, Some("exemple.fr")).await;
        assert_eq!(lues(&lu.spf), ["V=SPF1 -all", "v=spf1 ~all"]);
    }

    #[tokio::test]
    async fn dmarc_none_reject_absent() {
        for politique in ["v=DMARC1; p=none", "v = DMARC1 ; p=reject"] {
            let resolveur = avec_txt("_dmarc.exemple.fr.", vec![politique, "autre"]);
            let lu = lire(&resolveur, Some("exemple.fr")).await;
            assert_eq!(lues(&lu.dmarc), [politique]);
        }
        let absent = lire(&Simule::default(), Some("exemple.fr")).await;
        assert!(lues(&absent.dmarc).is_empty());
    }

    #[tokio::test]
    async fn mx_absent_ou_trie() {
        let absent = lire(&Simule::default(), Some("exemple.fr")).await;
        assert!(lues(&absent.mx).is_empty());

        let resolveur = Simule {
            mx: vec![(20, "b.exemple.fr."), (10, "a.exemple.fr.")],
            ..Simule::default()
        };
        let lu = lire(&resolveur, Some("exemple.fr")).await;
        assert_eq!(lues(&lu.mx)[0].serveur, "a.exemple.fr.");
    }

    #[tokio::test]
    async fn une_panne_n_est_pas_une_absence() {
        let resolveur = Simule {
            txt: HashMap::from([("exemple.fr.", Err("SERVFAIL"))]),
            ..Simule::default()
        };
        let lu = lire(&resolveur, Some("exemple.fr")).await;
        assert_eq!(lu.spf, Lecture::Echec("SERVFAIL".into()));
        assert!(lues(&lu.dmarc).is_empty());
    }

    #[test]
    fn seule_une_reponse_sans_enregistrement_vaut_absence() {
        let nxdomain = NoRecords::new(Query::new(), ResponseCode::NXDomain);
        let absent = absent_ou_echec::<String>(NetError::from(DnsError::NoRecordsFound(nxdomain)));
        assert_eq!(absent, Ok(vec![]));
        let servfail = NetError::from(DnsError::ResponseCode(ResponseCode::ServFail));
        assert!(absent_ou_echec::<String>(servfail).is_err());
        assert!(absent_ou_echec::<String>(NetError::Timeout).is_err());
    }

    /// Serveur DNS local : tronqué en UDP, un TXT SPF en TCP.
    async fn serveur_tronquant() -> NameServerConfig {
        // TCP d'abord : un port TCP libre l'est presque toujours en UDP, l'inverse non.
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = tcp.local_addr().unwrap().port();
        let udp = UdpSocket::bind(("127.0.0.1", port)).await.unwrap();
        tokio::spawn(async move {
            let mut question = [0; 512];
            while let Ok((lus, client)) = udp.recv_from(&mut question).await {
                let _ = udp.send_to(&repondre(&question[..lus], true), client).await;
            }
        });
        tokio::spawn(async move {
            while let Ok((mut flux, _)) = tcp.accept().await {
                let mut question = vec![0; usize::from(flux.read_u16().await.unwrap())];
                flux.read_exact(&mut question).await.unwrap();
                let reponse = repondre(&question, false);
                flux.write_u16(reponse.len() as u16).await.unwrap();
                flux.write_all(&reponse).await.unwrap();
            }
        });
        let mut serveur = NameServerConfig::udp_and_tcp([127, 0, 0, 1].into());
        serveur.connections.iter_mut().for_each(|c| c.port = port);
        serveur
    }

    fn repondre(question: &[u8], tronquee: bool) -> Vec<u8> {
        // En-tête (12 octets), nom terminé par 0, type et classe ; l'OPT d'EDNS est ignoré.
        let fin = 12 + question[12..].iter().position(|&o| o == 0).unwrap() + 5;
        let mut reponse = question[..2].to_vec();
        reponse.extend([if tronquee { 0x83 } else { 0x81 }, 0x80]);
        reponse.extend([0, 1, 0, u8::from(!tronquee), 0, 0, 0, 0]);
        reponse.extend(&question[12..fin]);
        if !tronquee {
            let texte = b"v=spf1 -all";
            reponse.extend([0xC0, 12, 0, 16, 0, 1, 0, 0, 0, 60]);
            reponse.extend([0, texte.len() as u8 + 1, texte.len() as u8]);
            reponse.extend(texte);
        }
        reponse
    }

    #[tokio::test]
    async fn une_reponse_tronquee_est_relue_en_tcp() {
        let serveurs = vec![serveur_tronquant().await, serveur_tronquant().await];
        let resolveur = ResolveurPublic::depuis(serveurs).unwrap();
        assert_eq!(resolveur.txt("exemple.fr.").await.unwrap(), ["v=spf1 -all"]);
    }

    #[test]
    fn le_resolveur_public_nomme_ses_serveurs() {
        let resolveur = ResolveurPublic::cloudflare().unwrap();
        assert!(resolveur.nom().starts_with("1.1.1.1,"));
    }
}
