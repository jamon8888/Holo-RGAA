//! Connecteurs sous mandat (PRD Compte F-DIST-5) : appel direct des API
//! officielles, scopes en lecture seule, un OAuth par compte client.
//!
//! Selon DC-10, tout ceci s'exécute sur le poste de l'agence. Le jeton de
//! rafraîchissement est rangé dans [`MagasinJetons`] (F-CPT-6) avec
//! l'autorisation du compte client : les révoquer efface les deux.

mod catalogue;
mod connecteur;
mod oauth;

pub use catalogue::{Catalogue, Definition, Fournisseur, CATALOGUE};
pub use connecteur::{
    Connecteur, CrmGenerique, DemandeGa4, DemandeRecherche, Ga4, LigneGa4, LigneRecherche, Periode,
    RapportGa4, RapportRecherche, RapportRechercheComplet, SearchConsole, ValeurGa4,
    DECALAGE_FRAICHEUR_JOURS, JOURS_BASELINE, JOURS_COURANT, LIGNES_PAR_JOUR_MAX,
    LIGNES_PAR_PAGE_MAX,
};
pub use oauth::{Application, Autorisation, Connecteurs, Consentement};
pub use rgaa_local_store::{JetonAcces, MagasinJetons};

use rgaa_local_store::ErreurJeton;

/// Aucun message ne reprend un jeton, un code d'autorisation ni le corps d'une réponse.
#[derive(Debug, thiserror::Error)]
pub enum Erreur {
    #[error("catalogue des connecteurs invalide : {0}")]
    Catalogue(String),
    #[error("scope refusé, seule la lecture est permise : {0}")]
    ScopeEcriture(String),
    #[error("connecteur inconnu")]
    Inconnu,
    #[error("connecteur désactivé")]
    Desactive,
    #[error("autorisation explicite du compte client absente ou incomplète")]
    SansAutorisation,
    #[error("autorisation retirée ou expirée chez le fournisseur : à redemander")]
    AutorisationRetiree,
    #[error("réponse OAuth refusée : paramètre `state` différent")]
    Etat,
    #[error("les scopes accordés diffèrent des scopes demandés")]
    ScopesAccordes,
    #[error("le fournisseur n'a pas rendu de jeton de rafraîchissement")]
    SansRafraichissement,
    #[error("demande invalide : {0}")]
    Demande(&'static str),
    #[error("le fournisseur a répondu HTTP {0}")]
    Http(u16),
    #[error("réponse illisible du fournisseur")]
    Reponse,
    #[error("fournisseur injoignable")]
    Reseau,
    #[error(
        "jeton effacé ici, mais pas révoqué chez le fournisseur : \
         retirer l'accès depuis le compte du client"
    )]
    RevocationFournisseur,
    #[error("générateur aléatoire indisponible")]
    Alea,
    #[error(transparent)]
    Jeton(#[from] ErreurJeton),
}
