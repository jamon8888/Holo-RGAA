//! Cycle de vie d'une opportunité (F-OPP-5), indicateur O2 et offres phares (F-OPP-6).
//!
//! Tout est saisi par l'agence ; aucune fonction ici n'appelle de LLM ni ne porte de montant (R9).

use std::{cmp::Ordering, collections::BTreeMap};

use chrono::{DateTime, Utc};
use rgaa_catalogue::{citable_offers, Catalogue};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Longueur maximale d'un motif de perte, en caractères.
pub const MAX_MOTIF_CHARS: usize = 500;
/// Nombre maximal d'offres phares suggérées.
pub const MAX_OFFRES_PHARES: usize = 3;

/// État d'une opportunité : `proposée → présentée → devis → gagnée | perdue`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Etat {
    Proposee,
    Presentee,
    Devis,
    Gagnee,
    Perdue,
}

impl Etat {
    /// Forme persistée, identique à la forme sérialisée.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Proposee => "proposee",
            Self::Presentee => "presentee",
            Self::Devis => "devis",
            Self::Gagnee => "gagnee",
            Self::Perdue => "perdue",
        }
    }
}

/// Refus d'une transition ; l'opportunité reste alors inchangée.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ErreurTransition {
    #[error("transition interdite : {} → {}", depuis.code(), vers.code())]
    Interdite { depuis: Etat, vers: Etat },
    #[error("le motif de perte est obligatoire")]
    MotifManquant,
    #[error("un motif de perte n'est accepté que pour « perdue »")]
    MotifInattendu,
    #[error("le motif de perte dépasse {MAX_MOTIF_CHARS} caractères")]
    MotifTropLong,
}

/// Suivi commercial d'une opportunité : état courant et horodatage de chaque transition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Suivi {
    pub offre_id: String,
    pub etat: Etat,
    pub proposee_le: DateTime<Utc>,
    pub presentee_le: Option<DateTime<Utc>>,
    pub devis_le: Option<DateTime<Utc>>,
    /// Date du passage à « gagnée » ou « perdue ».
    pub cloture_le: Option<DateTime<Utc>>,
    pub motif_perte: Option<String>,
}

impl Suivi {
    #[must_use]
    pub fn nouveau(offre_id: impl Into<String>, maintenant: DateTime<Utc>) -> Self {
        Self {
            offre_id: offre_id.into(),
            etat: Etat::Proposee,
            proposee_le: maintenant,
            presentee_le: None,
            devis_le: None,
            cloture_le: None,
            motif_perte: None,
        }
    }

    /// Applique une transition légale et l'horodate.
    #[must_use = "une transition refusée doit être signalée"]
    pub fn avancer(
        &mut self,
        vers: Etat,
        motif_perte: Option<&str>,
        maintenant: DateTime<Utc>,
    ) -> Result<(), ErreurTransition> {
        if !matches!(
            (self.etat, vers),
            (Etat::Proposee, Etat::Presentee)
                | (Etat::Presentee, Etat::Devis)
                | (Etat::Devis, Etat::Gagnee | Etat::Perdue)
        ) {
            return Err(ErreurTransition::Interdite {
                depuis: self.etat,
                vers,
            });
        }
        let motif = motif_perte.map(str::trim).filter(|m| !m.is_empty());
        match (vers, motif) {
            (Etat::Perdue, None) => return Err(ErreurTransition::MotifManquant),
            (Etat::Perdue, Some(m)) if m.chars().count() > MAX_MOTIF_CHARS => {
                return Err(ErreurTransition::MotifTropLong)
            }
            (Etat::Perdue, Some(m)) => self.motif_perte = Some(m.to_owned()),
            (_, Some(_)) => return Err(ErreurTransition::MotifInattendu),
            (_, None) => {}
        }
        match vers {
            Etat::Presentee => self.presentee_le = Some(maintenant),
            Etat::Devis => self.devis_le = Some(maintenant),
            Etat::Gagnee | Etat::Perdue => self.cloture_le = Some(maintenant),
            Etat::Proposee => {}
        }
        self.etat = vers;
        Ok(())
    }
}

/// Indicateur O2 (PRD Compte §5) : opportunités présentées ayant atteint `devis`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IndicateurO2 {
    pub opportunites: usize,
    pub presentees: usize,
    pub devis: usize,
    /// `devis / presentees` ; absent tant que rien n'a été présenté.
    pub taux: Option<f64>,
}

#[must_use]
pub fn indicateur_o2(suivis: &[Suivi]) -> IndicateurO2 {
    let presentees = suivis.iter().filter(|s| s.presentee_le.is_some()).count();
    let devis = suivis.iter().filter(|s| s.devis_le.is_some()).count();
    IndicateurO2 {
        opportunites: suivis.len(),
        presentees,
        devis,
        taux: (presentees > 0).then(|| devis as f64 / presentees as f64),
    }
}

/// Offre suggérée, avec les comptes qui justifient son rang.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OffrePhare {
    pub offre_id: String,
    pub frequence: usize,
    pub gagnees: usize,
    pub perdues: usize,
}

impl OffrePhare {
    /// Compare `fréquence × gagnées / (gagnées + perdues)` en entiers, sans arrondi.
    fn comparer_score(&self, autre: &Self) -> Ordering {
        let produit = |a: &Self, b: &Self| {
            a.frequence as u128 * a.gagnees as u128 * (b.gagnees + b.perdues) as u128
        };
        produit(self, autre).cmp(&produit(autre, self))
    }
}

/// Les offres phares du portefeuille, au plus [`MAX_OFFRES_PHARES`].
///
/// Score : fréquence (opportunités de l'offre, tous états) × taux de gain (gagnées /
/// closes). Ex æquo : fréquence décroissante puis identifiant. Seules les offres encore
/// citables au catalogue (R9) et gagnées au moins une fois sont suggérées : la liste peut
/// donc compter moins de deux offres, sans taux supposé pour combler.
#[must_use]
pub fn offres_phares(suivis: &[Suivi], catalogue: &Catalogue) -> Vec<OffrePhare> {
    let mut par_offre: BTreeMap<&str, OffrePhare> = citable_offers(catalogue)
        .map(|offre| {
            let phare = OffrePhare {
                offre_id: offre.id.clone(),
                frequence: 0,
                gagnees: 0,
                perdues: 0,
            };
            (offre.id.as_str(), phare)
        })
        .collect();
    for suivi in suivis {
        if let Some(phare) = par_offre.get_mut(suivi.offre_id.as_str()) {
            phare.frequence += 1;
            phare.gagnees += usize::from(suivi.etat == Etat::Gagnee);
            phare.perdues += usize::from(suivi.etat == Etat::Perdue);
        }
    }
    let mut phares: Vec<_> = par_offre.into_values().filter(|p| p.gagnees > 0).collect();
    // Tri stable : l'ordre par identifiant de la BTreeMap départage les ex æquo restants.
    phares.sort_by(|a, b| {
        b.comparer_score(a)
            .then_with(|| b.frequence.cmp(&a.frequence))
    });
    phares.truncate(MAX_OFFRES_PHARES);
    phares
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgaa_catalogue::{Offre, Validation};

    const ETATS: [Etat; 5] = [
        Etat::Proposee,
        Etat::Presentee,
        Etat::Devis,
        Etat::Gagnee,
        Etat::Perdue,
    ];

    fn instant(secondes: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secondes, 0).unwrap()
    }

    /// Suivi amené à `etat` par le seul chemin légal.
    fn suivi(offre: &str, etat: Etat) -> Suivi {
        let mut suivi = Suivi::nouveau(offre, instant(0));
        let chemin: &[Etat] = match etat {
            Etat::Proposee => &[],
            Etat::Presentee => &[Etat::Presentee],
            Etat::Devis => &[Etat::Presentee, Etat::Devis],
            Etat::Gagnee => &[Etat::Presentee, Etat::Devis, Etat::Gagnee],
            Etat::Perdue => &[Etat::Presentee, Etat::Devis, Etat::Perdue],
        };
        for (rang, vers) in chemin.iter().enumerate() {
            let motif = (*vers == Etat::Perdue).then_some("motif fictif");
            suivi
                .avancer(*vers, motif, instant(rang as i64 + 1))
                .unwrap();
        }
        suivi
    }

    #[test]
    fn chaque_couple_d_etats_est_legal_ou_refuse_sans_effet() {
        let legales = [
            (Etat::Proposee, Etat::Presentee),
            (Etat::Presentee, Etat::Devis),
            (Etat::Devis, Etat::Gagnee),
            (Etat::Devis, Etat::Perdue),
        ];
        for depuis in ETATS {
            for vers in ETATS {
                let avant = suivi("offre", depuis);
                let mut apres = avant.clone();
                let motif = (vers == Etat::Perdue).then_some("motif fictif");
                let resultat = apres.avancer(vers, motif, instant(10));
                if legales.contains(&(depuis, vers)) {
                    assert_eq!(resultat, Ok(()), "{depuis:?} → {vers:?}");
                    assert_eq!(apres.etat, vers);
                } else {
                    assert_eq!(
                        resultat,
                        Err(ErreurTransition::Interdite { depuis, vers }),
                        "{depuis:?} → {vers:?}"
                    );
                    assert_eq!(apres, avant);
                }
            }
        }
    }

    #[test]
    fn chaque_transition_est_horodatee() {
        let gagnee = suivi("offre", Etat::Gagnee);
        assert_eq!(gagnee.proposee_le, instant(0));
        assert_eq!(gagnee.presentee_le, Some(instant(1)));
        assert_eq!(gagnee.devis_le, Some(instant(2)));
        assert_eq!(gagnee.cloture_le, Some(instant(3)));
    }

    #[test]
    fn perdue_sans_motif_refusee() {
        let mut courant = suivi("offre", Etat::Devis);
        for motif in [None, Some(""), Some("   ")] {
            assert_eq!(
                courant.avancer(Etat::Perdue, motif, instant(9)),
                Err(ErreurTransition::MotifManquant)
            );
        }
        let long = "é".repeat(MAX_MOTIF_CHARS + 1);
        assert_eq!(
            courant.avancer(Etat::Perdue, Some(&long), instant(9)),
            Err(ErreurTransition::MotifTropLong)
        );
        assert_eq!(
            courant.avancer(Etat::Gagnee, Some("motif"), instant(9)),
            Err(ErreurTransition::MotifInattendu)
        );
        assert_eq!(courant, suivi("offre", Etat::Devis));
        courant
            .avancer(Etat::Perdue, Some("  budget  "), instant(9))
            .unwrap();
        assert_eq!(courant.motif_perte.as_deref(), Some("budget"));
    }

    #[test]
    fn code_persiste_identique_a_la_forme_serialisee() {
        for etat in ETATS {
            let json = format!("\"{}\"", etat.code());
            assert_eq!(serde_json::to_string(&etat).unwrap(), json);
        }
    }

    #[test]
    fn o2_sur_un_portefeuille_fixture() {
        assert_eq!(indicateur_o2(&[]).taux, None);
        assert_eq!(indicateur_o2(&[suivi("a", Etat::Proposee)]).taux, None);
        let portefeuille = ETATS.map(|etat| suivi("a", etat));
        assert_eq!(
            indicateur_o2(&portefeuille),
            IndicateurO2 {
                opportunites: 5,
                presentees: 4,
                devis: 3,
                taux: Some(0.75),
            }
        );
    }

    fn catalogue(offres: &[(&str, bool)]) -> Catalogue {
        Catalogue {
            offres: offres
                .iter()
                .map(|(id, validee)| Offre {
                    id: (*id).into(),
                    intitule: "offre fictive".into(),
                    description: "fixture fictive".into(),
                    unite: "test".into(),
                    validation: validee.then(|| Validation {
                        relecteur: "relecteur-fixture".into(),
                        date: instant(0),
                    }),
                    prix: None,
                })
                .collect(),
        }
    }

    #[test]
    fn classement_des_offres_phares_deterministe() {
        use Etat::{Gagnee, Perdue, Proposee};
        let catalogue = catalogue(&[
            ("e-egalite", true),
            ("a-egalite", true),
            ("forte", true),
            ("frequente", true),
            ("jamais-gagnee", true),
            ("non-validee", false),
        ]);
        // (offre, état) ; scores : forte 3×1, frequente 4×1/2, a et e 1×1.
        let mut portefeuille: Vec<Suivi> = [
            ("e-egalite", Gagnee),
            ("a-egalite", Gagnee),
            ("frequente", Gagnee),
            ("frequente", Perdue),
            ("frequente", Proposee),
            ("frequente", Proposee),
            ("forte", Gagnee),
            ("forte", Gagnee),
            ("forte", Gagnee),
            ("jamais-gagnee", Perdue),
            ("non-validee", Gagnee),
            ("hors-catalogue", Gagnee),
        ]
        .iter()
        .map(|(offre, etat)| suivi(offre, *etat))
        .collect();
        let ids = |s: &[Suivi]| -> Vec<String> {
            offres_phares(s, &catalogue)
                .into_iter()
                .map(|p| p.offre_id)
                .collect()
        };
        assert_eq!(ids(&portefeuille), ["forte", "frequente", "a-egalite"]);
        portefeuille.reverse();
        assert_eq!(ids(&portefeuille), ["forte", "frequente", "a-egalite"]);
        assert!(ids(&[]).is_empty());
    }
}
