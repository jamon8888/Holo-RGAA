//! Montées de version de dépendances proposées en PR sur le dépôt du compte client (F-REM-3).
//!
//! Deux temps, chacun refusé sans mandat `open_pull_request` (R12) :
//! 1. [`Montees::proposer`] applique la montée dans la copie locale du dépôt (poste de l'agence, DC-10),
//!    lance les tests du dépôt, restaure le manifeste et ne rend une [`PatchProposal`] que si
//!    les tests sont verts ;
//! 2. [`Montees::ouvrir_pr`] n'appelle l'hôte Git que pour une proposition approuvée par le relecteur
//!    (`rgaa approve`, R10) : l'approbation est liée au diff par son empreinte.

use std::{
    fs,
    path::{Component, Path},
    process::Command,
};

use rgaa_collecteur_depot::Dependance;
use rgaa_remediation::{ApprovalKey, PatchProposal};
use thiserror::Error;

use crate::compte::{ensure_mandate, ActiveAction, CompteMandate};

/// Une montée de version : dans `manifeste`, la contrainte `de` de `nom` devient `vers`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Montee {
    /// Chemin du manifeste relatif à la racine du dépôt.
    pub manifeste: String,
    pub nom: String,
    pub de: String,
    pub vers: String,
}

impl Montee {
    /// Montée d'une dépendance directe relevée par le collecteur Dépôt (F-MES-5).
    pub fn depuis(dependance: &Dependance, vers: impl Into<String>) -> Option<Self> {
        Some(Self {
            manifeste: dependance.manifeste.clone(),
            nom: dependance.nom.clone(),
            de: dependance
                .contrainte
                .clone()
                .filter(|_| dependance.directe)?,
            vers: vers.into(),
        })
    }
}

/// Le dépôt du compte client, cloné sur le poste de l'agence.
pub struct DepotLocal<'a> {
    pub racine: &'a Path,
    /// Commande des tests du dépôt, lancée à sa racine (ex. `["cargo", "test"]`).
    pub commande_tests: &'a [String],
}

/// L'hôte Git du compte client (GitHub, GitLab…) ; simulé en test, aucun appel réseau en CI.
pub trait HoteGit {
    /// Ouvre la PR portant la proposition et rend son adresse.
    fn ouvrir_pr(&self, proposition: &PatchProposal) -> Result<String, String>;
}

#[derive(Debug, Error)]
pub enum ErreurMontee {
    #[error("aucun mandat n'autorise l'ouverture d'une PR pour ce compte client")]
    SansMandat,
    #[error("proposition non approuvée par un relecteur")]
    NonApprouvee,
    #[error("montée inapplicable: {0}")]
    Inapplicable(String),
    #[error("tests du dépôt rouges après la montée, aucune proposition")]
    TestsRouges,
    #[error("tests du dépôt impossibles à lancer: {0}")]
    Tests(String),
    #[error("hôte Git: {0}")]
    Hote(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Service sans état des montées de version (F-REM-3).
pub struct Montees;

impl Montees {
    /// Applique la montée, lance les tests du dépôt et rend la proposition seulement s'ils sont verts.
    /// Le manifeste est restauré dans tous les cas : seul le diff quitte le poste.
    #[must_use = "la proposition doit être relue et approuvée avant toute PR"]
    pub fn proposer(
        compte: &CompteMandate<'_>,
        depot: &DepotLocal<'_>,
        montee: &Montee,
    ) -> Result<PatchProposal, ErreurMontee> {
        ensure_mandate(compte, ActiveAction::OpenPullRequest)
            .map_err(|_| ErreurMontee::SansMandat)?;
        let relatif = Path::new(&montee.manifeste);
        if !relatif
            .components()
            .all(|composant| matches!(composant, Component::Normal(_)))
        {
            return Err(ErreurMontee::Inapplicable(format!(
                "manifeste hors du dépôt: {}",
                montee.manifeste
            )));
        }
        let chemin = depot.racine.join(relatif);
        let avant = fs::read_to_string(&chemin)?;
        let (apres, diff) = appliquer(&avant, montee)?;

        fs::write(&chemin, &apres)?;
        let verts = lancer_tests(depot);
        fs::write(&chemin, &avant)?;
        if !verts? {
            return Err(ErreurMontee::TestsRouges);
        }

        Ok(PatchProposal::new(
            format!("montee-{}-{}", montee.nom, montee.vers),
            Vec::new(),
            diff,
            vec![montee.manifeste.clone()],
            format!(
                "Montée de {} de « {} » à « {} » ; tests du dépôt verts avec la montée.",
                montee.nom, montee.de, montee.vers
            ),
            vec!["Le fichier de verrouillage est régénéré par la CI du dépôt.".into()],
            depot.commande_tests.to_vec(),
            format!("{} {} en place de {}", montee.nom, montee.vers, montee.de),
        ))
    }

    /// Ouvre la PR, seulement sous mandat et pour une proposition approuvée sous `cle`.
    #[must_use = "l'adresse de la PR ou le refus doit être traité"]
    pub fn ouvrir_pr(
        compte: &CompteMandate<'_>,
        proposition: &PatchProposal,
        cle: &ApprovalKey,
        hote: &impl HoteGit,
    ) -> Result<String, ErreurMontee> {
        ensure_mandate(compte, ActiveAction::OpenPullRequest)
            .map_err(|_| ErreurMontee::SansMandat)?;
        proposition
            .ensure_approved(cle)
            .map_err(|_| ErreurMontee::NonApprouvee)?;
        hote.ouvrir_pr(proposition).map_err(ErreurMontee::Hote)
    }
}

/// Remplace la contrainte sur l'unique ligne qui déclare la dépendance ; rend le texte et le diff.
fn appliquer(texte: &str, montee: &Montee) -> Result<(String, String), ErreurMontee> {
    // `vers` est écrit tel quel entre guillemets : sans ce garde-fou, un `"` ou un saut de ligne
    // injecterait des lignes dans le manifeste (lancé par les tests avant relecture) et dans le diff.
    if montee.vers.is_empty()
        || montee
            .vers
            .chars()
            .any(|c| c == '"' || c == '\\' || c.is_control())
    {
        return Err(ErreurMontee::Inapplicable(format!(
            "version cible invalide: {:?}",
            montee.vers
        )));
    }
    let ancienne = format!("\"{}\"", montee.de);
    let nouvelle = format!("\"{}\"", montee.vers);
    let declare = |ligne: &str| {
        let ligne = ligne.trim_start();
        (ligne.starts_with(&format!("{} ", montee.nom))
            || ligne.starts_with(&format!("{}=", montee.nom))
            || ligne.starts_with(&format!("\"{}\"", montee.nom)))
            && ligne.matches(&ancienne).count() == 1
    };
    let lignes: Vec<&str> = texte.split_inclusive('\n').collect();
    let mut trouvees = (0..lignes.len()).filter(|&indice| declare(lignes[indice]));
    let (Some(indice), None) = (trouvees.next(), trouvees.next()) else {
        return Err(ErreurMontee::Inapplicable(format!(
            "{} « {} » introuvable ou ambigu dans {}",
            montee.nom, montee.de, montee.manifeste
        )));
    };
    let ligne = lignes[indice];
    let remplacee = ligne.replacen(&ancienne, &nouvelle, 1);
    let diff = format!(
        "--- a/{m}\n+++ b/{m}\n-{}\n+{}\n",
        ligne.trim_end_matches('\n'),
        remplacee.trim_end_matches('\n'),
        m = montee.manifeste
    );
    let mut apres = lignes.clone();
    apres[indice] = &remplacee;
    Ok((apres.concat(), diff))
}

// shortcut: pas de délai maximal sur les tests du dépôt ; en ajouter un quand ceci tourne sans opérateur.
fn lancer_tests(depot: &DepotLocal<'_>) -> Result<bool, ErreurMontee> {
    let (programme, arguments) = depot
        .commande_tests
        .split_first()
        .ok_or_else(|| ErreurMontee::Tests("commande vide".into()))?;
    Command::new(programme)
        .args(arguments)
        .current_dir(depot.racine)
        .status()
        .map(|statut| statut.success())
        .map_err(|erreur| ErreurMontee::Tests(erreur.to_string()))
}
