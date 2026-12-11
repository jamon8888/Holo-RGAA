//! OAuth 2.0 (code d'autorisation + PKCE S256) et appel des API, un
//! consentement par compte client et par connecteur.

use crate::{
    Catalogue, Connecteur, DemandeRecherche, Erreur, JetonAcces, LigneRecherche, MagasinJetons,
    RapportRecherche, RapportRechercheComplet, SearchConsole, LIGNES_PAR_JOUR_MAX,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::NaiveDate;
use rgaa_local_store::ErreurJeton;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, time::Duration};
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
        let acces = self.jeton_acces(&accord.rafraichissement).await?;
        tracing::info!(%compte, connecteur = C::ID, "lecture sous mandat");
        let valeur = self.lire_json(url, &corps, &acces).await?;
        serde_json::from_value(valeur).map_err(|_| Erreur::Reponse)
    }

    /// Lit un rapport Search Console **complet**, page par page, et joint la
    /// preuve de ce que l'API a renvoyé (F-AR-2, décisions D14/D15/D18).
    ///
    /// La pagination s'arrête sur une page vide, la borne
    /// `max_lignes` ou le plafond API de 50 000 lignes/jour/type. Le même jeton
    /// sert à toutes les pages d'un export.
    ///
    /// # Errors
    /// Sans accord rangé pour ce compte, demande invalide, ou échec du
    /// fournisseur sur l'une des pages.
    pub async fn interroger_recherche(
        &self,
        compte: Uuid,
        demande: &DemandeRecherche,
    ) -> Result<RapportRechercheComplet, Erreur> {
        let definition = self.catalogue.actif(SearchConsole::ID)?;
        let api = definition.api.as_ref().ok_or(Erreur::Desactive)?;
        let accord = self.accord(compte, SearchConsole::ID)?;
        // Valider avant tout appel réseau : une demande invalide ne consomme
        // ni jeton ni quota.
        SearchConsole::appel(api, demande)?;
        let mut acces = self.jeton_acces(&accord.rafraichissement).await?;
        tracing::info!(%compte, connecteur = SearchConsole::ID, "lecture sous mandat");

        let mut lignes = Vec::new();
        let mut brutes = Vec::new();
        let mut debut = demande.start_row as usize;
        let mut lues = 0usize;
        let mut appels = 0usize;
        let mut tronque = false;
        let mut cles_lues = HashSet::new();
        let mut derniere_ligne: Option<LigneRecherche> = None;

        loop {
            let reste_max = (demande.max_lignes as usize).saturating_sub(lues);
            let reste_google = (LIGNES_PAR_JOUR_MAX as usize).saturating_sub(lues);
            let demandees = (demande.row_limit as usize)
                .min(reste_max)
                .min(reste_google);
            if demandees == 0 {
                tronque = true;
                break;
            }
            let page_demande = DemandeRecherche {
                row_limit: demandees as u32,
                ..demande.page(debut as u32)
            };
            let (url, corps) = SearchConsole::appel(api, &page_demande)?;
            let valeur = match self.lire_json(url.clone(), &corps, &acces).await {
                Ok(valeur) => valeur,
                Err(Erreur::Http(401)) => {
                    acces = self.jeton_acces(&accord.rafraichissement).await?;
                    self.lire_json(url, &corps, &acces).await?
                }
                Err(erreur) => return Err(erreur),
            };
            appels += 1;
            let page: RapportRecherche =
                serde_json::from_value(valeur.clone()).map_err(|_| Erreur::Reponse)?;
            let lignes_brutes = valeur
                .get("rows")
                .or_else(|| valeur.get("lignes"))
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default();
            let recues = page.lignes.len();
            if recues > demandees || lignes_brutes.len() != recues {
                return Err(Erreur::Reponse);
            }
            if recues == 0 {
                break;
            }
            if derniere_ligne.as_ref().is_some_and(|derniere| {
                page.lignes
                    .first()
                    .is_some_and(|premiere| derniere.clicks == premiere.clicks)
            }) {
                // Search Console does not promise a stable order for tied clicks across offsets.
                tronque = true;
            }
            derniere_ligne = page.lignes.last().cloned();
            for (brute, ligne) in lignes_brutes.into_iter().zip(page.lignes) {
                if !cles_lues.insert(ligne.cles.clone()) {
                    tronque = true;
                    continue;
                }
                brutes.push(brute);
                lignes.push(ligne);
            }
            lues += recues;
            debut = debut
                .checked_add(recues)
                .filter(|offset| *offset <= u32::MAX as usize)
                .ok_or(Erreur::Demande("offset de pagination débordé"))?;
            if lues >= demande.max_lignes as usize || lues >= LIGNES_PAR_JOUR_MAX as usize {
                tronque = true;
                break;
            }
        }

        let contenu = serde_json::to_string(&brutes).map_err(|_| Erreur::Reponse)?;
        let nombre_lignes = lignes.len();
        Ok(RapportRechercheComplet {
            lignes,
            preuve_sha256: format!("{:x}", Sha256::digest(contenu.as_bytes())),
            nombre_lignes,
            nombre_appels: appels,
            tronque,
        })
    }

    async fn jeton_acces(&self, rafraichissement: &str) -> Result<String, Erreur> {
        Ok(self
            .jeton(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", rafraichissement),
            ])
            .await?
            .access_token)
    }

    async fn lire_json(
        &self,
        url: Url,
        corps: &serde_json::Value,
        acces: &str,
    ) -> Result<serde_json::Value, Erreur> {
        let reponse = self
            .http
            .post(url)
            .bearer_auth(acces)
            .json(corps)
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
