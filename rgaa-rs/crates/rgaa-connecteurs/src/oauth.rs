//! OAuth 2.0 (code d'autorisation + PKCE S256) et appel des API, un
//! consentement par compte client et par connecteur.

use crate::{Catalogue, Connecteur, Erreur, JetonAcces, MagasinJetons};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::NaiveDate;
use rgaa_local_store::ErreurJeton;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::Duration;
use url::Url;
use uuid::Uuid;

/// L'application OAuth déclarée chez le fournisseur.
pub struct Application {
    pub client_id: String,
    pub client_secret: Option<JetonAcces>,
    /// L'adresse de retour déclarée, par exemple `http://127.0.0.1:9004`.
    pub redirection: String,
}

/// L'accord écrit du compte client pour un connecteur. L'appelant le tire du
/// mandat (portée `connector`, F-CPT-2) après avoir vérifié que le compte
/// appartient à son organisation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Autorisation {
    pub compte: Uuid,
    pub connecteur: String,
    pub signataire: String,
    pub reference_document: String,
    pub date: NaiveDate,
}

impl Autorisation {
    fn verifier(&self) -> Result<(), Erreur> {
        if self.signataire.trim().is_empty()
            || self.reference_document.trim().is_empty()
            || self.date > chrono::Utc::now().date_naive()
        {
            return Err(Erreur::SansAutorisation);
        }
        Ok(())
    }
}

/// Un consentement en cours : envoyer [`Consentement::url`] à la personne du
/// compte client, puis passer le `state` et le `code` reçus à
/// [`Connecteurs::conclure`].
pub struct Consentement {
    pub url: Url,
    etat: String,
    verificateur: String,
    autorisation: Autorisation,
}

impl Consentement {
    /// La valeur `state` attendue au retour.
    #[must_use]
    pub fn etat(&self) -> &str {
        &self.etat
    }
}

/// Ce qui est rangé dans le magasin de jetons.
#[derive(Serialize, Deserialize)]
struct Accord {
    rafraichissement: String,
    autorisation: Autorisation,
}

// Sans `Debug` : porte les jetons.
#[derive(Deserialize)]
struct ReponseJeton {
    access_token: String,
    refresh_token: Option<String>,
    scope: Option<String>,
}

pub struct Connecteurs {
    catalogue: Catalogue,
    application: Application,
    magasin: MagasinJetons,
    http: reqwest::Client,
}

impl Connecteurs {
    /// # Errors
    /// Client HTTP impossible à construire.
    pub fn new(
        catalogue: Catalogue,
        application: Application,
        magasin: MagasinJetons,
    ) -> Result<Self, Erreur> {
        // Sans redirection : ni le jeton ni le code ne partent ailleurs.
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| Erreur::Reseau)?;
        Ok(Self {
            catalogue,
            application,
            magasin,
            http,
        })
    }

    /// Prépare l'écran de consentement du fournisseur.
    ///
    /// # Errors
    /// Autorisation incomplète, connecteur inconnu ou désactivé.
    pub fn demander_consentement(
        &self,
        autorisation: Autorisation,
    ) -> Result<Consentement, Erreur> {
        autorisation.verifier()?;
        let definition = self.catalogue.actif(&autorisation.connecteur)?;
        let etat = aleatoire()?;
        let verificateur = aleatoire()?;
        let defi = URL_SAFE_NO_PAD.encode(Sha256::digest(verificateur.as_bytes()));
        let mut url = self.catalogue.oauth.autorisation.clone();
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &self.application.client_id)
            .append_pair("redirect_uri", &self.application.redirection)
            .append_pair("scope", &definition.scopes.join(" "))
            .append_pair("state", &etat)
            .append_pair("code_challenge", &defi)
            .append_pair("code_challenge_method", "S256")
            // Jeton de rafraîchissement : la veille tourne sans le client.
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent");
        Ok(Consentement {
            url,
            etat,
            verificateur,
            autorisation,
        })
    }

    /// Échange le code reçu et range le jeton du compte client.
    ///
    /// # Errors
    /// `state` différent, scopes accordés autres que ceux demandés, échange
    /// refusé ou stockage impossible.
    pub async fn conclure(
        &self,
        consentement: Consentement,
        etat: &str,
        code: &str,
    ) -> Result<(), Erreur> {
        if etat != consentement.etat {
            return Err(Erreur::Etat);
        }
        let autorisation = consentement.autorisation;
        let definition = self.catalogue.actif(&autorisation.connecteur)?;
        let reponse = self
            .jeton(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("code_verifier", &consentement.verificateur),
                ("redirect_uri", &self.application.redirection),
            ])
            .await?;
        // La personne peut décocher un scope ; le fournisseur ne doit pas en ajouter.
        let accordes: Vec<&str> = reponse
            .scope
            .as_deref()
            .unwrap_or_default()
            .split_whitespace()
            .collect();
        if accordes
            .iter()
            .any(|a| !definition.scopes.iter().any(|d| d == a))
            || definition
                .scopes
                .iter()
                .any(|d| !accordes.contains(&d.as_str()))
        {
            return Err(Erreur::ScopesAccordes);
        }
        let accord = Accord {
            rafraichissement: reponse.refresh_token.ok_or(Erreur::SansRafraichissement)?,
            autorisation,
        };
        let valeur = serde_json::to_string(&accord).map_err(|_| Erreur::Reponse)?;
        self.magasin.enregistrer(
            accord.autorisation.compte,
            &accord.autorisation.connecteur,
            &JetonAcces::new(valeur)?,
        )?;
        Ok(())
    }

    /// Lit un rapport pour un compte client qui l'a autorisé.
    ///
    /// # Errors
    /// [`Erreur::SansAutorisation`] sans accord rangé pour ce compte client et
    /// ce connecteur ; sinon l'échec de la demande ou du fournisseur.
    pub async fn interroger<C: Connecteur>(
        &self,
        compte: Uuid,
        demande: &C::Demande,
    ) -> Result<C::Rapport, Erreur> {
        let definition = self.catalogue.actif(C::ID)?;
        let api = definition.api.as_ref().ok_or(Erreur::Desactive)?;
        let accord = self.accord(compte, C::ID)?;
        let (url, corps) = C::appel(api, demande)?;
        // shortcut: un jeton d'accès par requête, sans cache ; à garder en
        // mémoire si la veille en enchaîne beaucoup.
        let acces = self
            .jeton(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &accord.rafraichissement),
            ])
            .await?
            .access_token;
        tracing::info!(%compte, connecteur = C::ID, "lecture sous mandat");
        let reponse = self
            .http
            .post(url)
            .bearer_auth(acces)
            .json(&corps)
            .send()
            .await
            .map_err(|_| Erreur::Reseau)?;
        if !reponse.status().is_success() {
            return Err(Erreur::Http(reponse.status().as_u16()));
        }
        reponse.json().await.map_err(|_| Erreur::Reponse)
    }

    /// Retire l'autorisation : efface le jeton ici, puis le révoque chez le
    /// fournisseur. Chez Google, cela retire aussi les autres scopes accordés à
    /// l'application par la même personne (Search Console et GA4 ensemble).
    ///
    /// # Errors
    /// [`Erreur::SansAutorisation`] s'il n'y avait rien à retirer,
    /// [`Erreur::RevocationFournisseur`] si seul l'effacement local a réussi.
    pub async fn revoquer(&self, compte: Uuid, connecteur: &str) -> Result<(), Erreur> {
        let accord = self.accord(compte, connecteur);
        // L'effacement local ne dépend ni du réseau ni d'un fichier lisible.
        self.magasin
            .revoquer(compte, connecteur)
            .map_err(sans_accord)?;
        let accord = accord.map_err(|_| Erreur::RevocationFournisseur)?;
        let reponse = self
            .http
            .post(self.catalogue.oauth.revocation.clone())
            .form(&[("token", accord.rafraichissement.as_str())])
            .send()
            .await
            .map_err(|_| Erreur::RevocationFournisseur)?;
        if !reponse.status().is_success() {
            return Err(Erreur::RevocationFournisseur);
        }
        Ok(())
    }

    fn accord(&self, compte: Uuid, connecteur: &str) -> Result<Accord, Erreur> {
        let jeton = self.magasin.lire(compte, connecteur).map_err(sans_accord)?;
        let accord: Accord =
            serde_json::from_str(jeton.exposer()).map_err(|_| Erreur::SansAutorisation)?;
        let autorisation = &accord.autorisation;
        // Un fichier recopié d'un autre compte ou connecteur n'autorise rien.
        if autorisation.compte != compte || autorisation.connecteur != connecteur {
            return Err(Erreur::SansAutorisation);
        }
        autorisation.verifier()?;
        Ok(accord)
    }

    async fn jeton(&self, champs: &[(&str, &str)]) -> Result<ReponseJeton, Erreur> {
        let mut formulaire = champs.to_vec();
        formulaire.push(("client_id", &self.application.client_id));
        if let Some(secret) = &self.application.client_secret {
            formulaire.push(("client_secret", secret.exposer()));
        }
        let reponse = self
            .http
            .post(self.catalogue.oauth.jeton.clone())
            .form(&formulaire)
            .send()
            .await
            .map_err(|_| Erreur::Reseau)?;
        let statut = reponse.status();
        if !statut.is_success() {
            #[derive(Deserialize)]
            struct Refus {
                error: String,
            }
            return Err(match reponse.json::<Refus>().await {
                Ok(refus) if refus.error == "invalid_grant" => Erreur::AutorisationRetiree,
                _ => Erreur::Http(statut.as_u16()),
            });
        }
        reponse.json().await.map_err(|_| Erreur::Reponse)
    }
}

fn sans_accord(erreur: ErreurJeton) -> Erreur {
    match erreur {
        ErreurJeton::Absent => Erreur::SansAutorisation,
        autre => autre.into(),
    }
}

/// 32 octets aléatoires en base64url : 43 caractères, le minimum d'un
/// `code_verifier`.
fn aleatoire() -> Result<String, Erreur> {
    let mut octets = [0u8; 32];
    getrandom::getrandom(&mut octets).map_err(|_| Erreur::Alea)?;
    Ok(URL_SAFE_NO_PAD.encode(octets))
}
