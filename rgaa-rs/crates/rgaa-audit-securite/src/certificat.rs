//! Règles sur le certificat feuille, datées de la collecte.

use std::net::IpAddr;

use chrono::{DateTime, TimeDelta, Utc};
use rgaa_collecteur_domaine::Certificat;
use rgaa_core::CriterionStatus::{Fail, NeedsReview, NotApplicable, Pass};

use crate::Issue;

fn periode(certificat: &Certificat) -> [String; 1] {
    [format!(
        "valide du {} au {}",
        certificat.pas_avant.to_rfc3339(),
        certificat.pas_apres.to_rfc3339()
    )]
}

fn en_cours(certificat: &Certificat, date: DateTime<Utc>) -> bool {
    (certificat.pas_avant..=certificat.pas_apres).contains(&date)
}

pub(crate) fn validite(certificat: &Certificat, date: DateTime<Utc>) -> Issue {
    let (statut, constat) = if date > certificat.pas_apres {
        (Fail, "certificat expiré")
    } else if date < certificat.pas_avant {
        (Fail, "certificat pas encore valide")
    } else {
        (Pass, "certificat en cours de validité")
    };
    Issue::new(statut, constat).avec(periode(certificat))
}

pub(crate) fn echeance(certificat: &Certificat, date: DateTime<Utc>, jours: Option<u16>) -> Issue {
    if !en_cours(certificat, date) {
        return Issue::new(
            NotApplicable,
            "certificat déjà hors de sa période de validité",
        );
    }
    let reste = certificat.pas_apres - date;
    let n = reste.num_days();
    let (statut, constat) = match jours {
        None => (
            NeedsReview,
            format!("expire dans {n} jours ; seuil à fixer par l'agence"),
        ),
        Some(seuil) if reste < TimeDelta::days(seuil.into()) => (
            Fail,
            format!("expire dans {n} jours, sous le seuil de {seuil}"),
        ),
        Some(seuil) => (Pass, format!("expire dans {n} jours (seuil {seuil})")),
    };
    Issue::new(statut, constat).avec(periode(certificat))
}

/// RFC 9525 : le joker ne couvre qu'un libellé entier, le plus à gauche ; le CN est ignoré.
fn couvre(san: &str, hote: &str) -> bool {
    match san.strip_prefix("*.") {
        Some(suffixe) => hote.split_once('.').is_some_and(|(libelle, reste)| {
            !libelle.is_empty() && reste.eq_ignore_ascii_case(suffixe)
        }),
        None => san.eq_ignore_ascii_case(hote),
    }
}

pub(crate) fn nom_hote(certificat: &Certificat) -> Issue {
    let hote = certificat.hote.trim_end_matches('.');
    // `Url` écrit les adresses IPv6 entre crochets.
    let couvert = match hote.trim_matches(['[', ']']).parse::<IpAddr>() {
        Ok(ip) => certificat
            .san
            .iter()
            .any(|san| san.parse::<IpAddr>() == Ok(ip)),
        Err(_) => certificat.san.iter().any(|san| couvre(san, hote)),
    };
    let (statut, constat) = if couvert {
        (Pass, format!("{hote} figure dans les SAN"))
    } else {
        (Fail, format!("{hote} absent des SAN"))
    };
    Issue::new(statut, constat).avec(certificat.san.clone())
}
