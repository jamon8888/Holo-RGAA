//! Chargement et validation du catalogue d'offres d'une agence.

use std::{collections::HashSet, fmt, fs::File, io::Read, path::Path};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Gabarits d'offres neutres livrés avec le catalogue.
#[must_use = "handle template catalogue parsing errors"]
pub fn gabarits() -> Result<Catalogue, CatalogueError> {
    depuis_toml(concat!(
        include_str!("../gabarits/maintenance-prouvee.toml"),
        "\n",
        include_str!("../gabarits/conformite-eaa-ecommerce.toml"),
        "\n",
        include_str!("../gabarits/delivrabilite.toml"),
        "\n",
        include_str!("../gabarits/mesure-consentement.toml"),
        "\n",
        include_str!("../gabarits/assistants-ia.toml"),
        "\n",
        include_str!("../gabarits/lisibilite-moteurs-ia.toml"),
        "\n",
        include_str!("../gabarits/sous-titrage.toml"),
        "\n",
        include_str!("../gabarits/design-system.toml"),
        "\n",
        include_str!("../gabarits/dossier-marches-publics.toml"),
    ))
}

/// Taille maximale acceptée pour `catalogue.toml`.
pub const MAX_CATALOGUE_BYTES: usize = 1_048_576;

/// Une offre proposée dans le catalogue de l'agence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offre {
    pub id: String,
    pub intitule: String,
    pub description: String,
    pub unite: String,
    #[serde(default)]
    pub validation: Option<Validation>,
    #[serde(default)]
    pub prix: Option<FourchettePrix>,
}

/// Fourchette tarifaire, présente uniquement si elle est explicitement renseignée.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FourchettePrix {
    pub minimum: i64,
    pub maximum: i64,
    pub devise: String,
    #[serde(default)]
    pub validation: Option<Validation>,
}

/// Validation explicite par un relecteur de l'agence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Validation {
    pub relecteur: String,
    pub date: DateTime<Utc>,
}

/// Catalogue des offres d'une agence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalogue {
    pub offres: Vec<Offre>,
}

/// Erreurs de lecture ou de décodage du catalogue.
#[derive(Debug, Error)]
pub enum CatalogueError {
    #[error("le catalogue dépasse la taille maximale de {MAX_CATALOGUE_BYTES} octets")]
    TropVolumineux,
    #[error("impossible de lire le catalogue: {0}")]
    Lecture(#[from] std::io::Error),
    #[error("catalogue TOML invalide: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("brouillon de catalogue invalide: {0:?}")]
    BrouillonInvalide(Vec<Violation>),
    #[error("provenance de brouillon invalide: {0:?}")]
    ProvenanceInvalide(Vec<String>),
    #[error("impossible de sérialiser le catalogue: {0}")]
    Serialisation(String),
}

/// Provenance d'une offre dans le fichier compagnon `catalogue.provenance.toml`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProvenanceBrouillon {
    sources: std::collections::HashMap<String, String>,
}

/// Offre extraite par l'onboarding depuis une source de l'agence.
///
/// Le type ne contient volontairement aucun prix : un brouillon ne peut donc
/// pas en inventer. Le relecteur ajoute ensuite les prix dans le catalogue
/// validé, sur la page de revue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffreSource {
    pub id: String,
    pub intitule: String,
    pub description: String,
    pub unite: String,
    pub source: String,
}

/// Produit les deux fichiers TOML de l'onboarding en une seule passe.
///
/// Les offres sont copiées telles qu'extraites et leurs prix restent absents.
/// Les invariants du catalogue et la provenance sont contrôlés avant retour.
#[must_use = "handle catalogue draft generation errors"]
pub fn generer_brouillon(offres: &[OffreSource]) -> Result<(String, String), CatalogueError> {
    let catalogue = Catalogue {
        offres: offres
            .iter()
            .map(|offre| Offre {
                id: offre.id.clone(),
                intitule: offre.intitule.clone(),
                description: offre.description.clone(),
                unite: offre.unite.clone(),
                validation: None,
                prix: None,
            })
            .collect(),
    };
    if let Err(violations) = validate(&catalogue) {
        return Err(CatalogueError::BrouillonInvalide(violations));
    }
    let provenance = ProvenanceBrouillon {
        sources: offres
            .iter()
            .map(|offre| (offre.id.clone(), offre.source.clone()))
            .collect(),
    };
    let catalogue_toml = toml::to_string(&catalogue)
        .map_err(|error| CatalogueError::Serialisation(error.to_string()))?;
    let provenance_toml = toml::to_string(&provenance)
        .map_err(|error| CatalogueError::Serialisation(error.to_string()))?;
    let rapport = verifier_brouillon(&catalogue_toml, &provenance_toml)?;
    if !rapport.est_valide() {
        return Err(CatalogueError::ProvenanceInvalide(rapport.violations));
    }
    Ok((catalogue_toml, provenance_toml))
}

/// Rapport déterministe de vérification d'un brouillon.
#[derive(Debug, PartialEq, Eq)]
pub struct RapportBrouillon {
    pub offres: Vec<String>,
    pub prix_absents: Vec<String>,
    pub violations: Vec<String>,
}

impl RapportBrouillon {
    /// Indique si le brouillon respecte les invariants du catalogue et du brouillon.
    #[must_use]
    pub fn est_valide(&self) -> bool {
        self.violations.is_empty()
    }
}

impl fmt::Display for RapportBrouillon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Offres ({}):", self.offres.len())?;
        for offre in &self.offres {
            writeln!(f, "- {offre}")?;
        }
        writeln!(f, "Prix absents ({}):", self.prix_absents.len())?;
        for offre in &self.prix_absents {
            writeln!(f, "- {offre}")?;
        }
        writeln!(f, "Violations ({}):", self.violations.len())?;
        for violation in &self.violations {
            writeln!(f, "- {violation}")?;
        }
        Ok(())
    }
}

/// Charge et vérifie un brouillon et son fichier compagnon de provenance.
///
/// Le fichier de provenance utilise `[sources]` avec un identifiant d'offre par clé.
/// Chaque valeur doit être une URL ou un nom de document source.
///
/// # Errors
/// Renvoie une erreur si l'un des deux fichiers TOML est invalide ou trop volumineux.
#[must_use = "handle draft verification report"]
pub fn verifier_brouillon(
    catalogue_toml: &str,
    provenance_toml: &str,
) -> Result<RapportBrouillon, CatalogueError> {
    let catalogue = depuis_toml(catalogue_toml)?;
    if provenance_toml.len() > MAX_CATALOGUE_BYTES {
        return Err(CatalogueError::TropVolumineux);
    }
    let provenance: ProvenanceBrouillon = toml::from_str(provenance_toml)?;
    let mut rapport = RapportBrouillon {
        offres: Vec::with_capacity(catalogue.offres.len()),
        prix_absents: Vec::new(),
        violations: Vec::new(),
    };

    if let Err(violations) = validate(&catalogue) {
        rapport.violations.extend(
            violations
                .into_iter()
                .map(|violation| format!("catalogue: {violation:?}")),
        );
    }
    for offre in &catalogue.offres {
        rapport
            .offres
            .push(format!("{} — {}", offre.id, offre.intitule));
        if offre.prix.is_none() {
            rapport.prix_absents.push(offre.id.clone());
        } else if !provenance
            .sources
            .get(&offre.id)
            .is_some_and(|source| !source.trim().is_empty())
        {
            rapport
                .violations
                .push(format!("{}: prix présent sans source", offre.id));
        }
        if !provenance
            .sources
            .get(&offre.id)
            .is_some_and(|source| !source.trim().is_empty())
        {
            rapport
                .violations
                .push(format!("{}: source absente", offre.id));
        }
        if offre.validation.is_some()
            || offre
                .prix
                .as_ref()
                .is_some_and(|prix| prix.validation.is_some())
        {
            rapport.violations.push(format!(
                "{}: validation interdite dans un brouillon",
                offre.id
            ));
        }
    }
    Ok(rapport)
}

/// Charge un catalogue TOML après contrôle de sa taille.
#[must_use = "handle catalogue parsing errors"]
pub fn depuis_toml(contenu: &str) -> Result<Catalogue, CatalogueError> {
    if contenu.len() > MAX_CATALOGUE_BYTES {
        return Err(CatalogueError::TropVolumineux);
    }
    Ok(toml::from_str(contenu)?)
}

/// Charge un catalogue depuis un fichier borné en taille.
#[must_use = "handle catalogue loading errors"]
pub fn charger(chemin: impl AsRef<Path>) -> Result<Catalogue, CatalogueError> {
    let metadata = std::fs::metadata(chemin.as_ref())?;
    if metadata.len() > MAX_CATALOGUE_BYTES as u64 {
        return Err(CatalogueError::TropVolumineux);
    }
    let mut contenu = String::new();
    File::open(chemin)?
        .take((MAX_CATALOGUE_BYTES + 1) as u64)
        .read_to_string(&mut contenu)?;
    depuis_toml(&contenu)
}

/// Invariants du catalogue qui empêchent les prix ou offres non validés d'être utilisés.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    IdentifiantVide { index: usize },
    IntituleVide { index: usize },
    IdentifiantDuplique { id: String },
    PrixNegatif { id: String },
    FourchetteInversee { id: String },
    DeviseVide { id: String },
    OffreNonValideeAvecPrix { id: String },
    PrixNonValide { id: String },
    RelecteurVide { id: String },
}

/// Renvoie toutes les violations des invariants du catalogue.
#[must_use = "handle catalogue validation violations"]
pub fn validate(catalogue: &Catalogue) -> Result<(), Vec<Violation>> {
    let mut violations = Vec::new();
    let mut identifiants = HashSet::with_capacity(catalogue.offres.len());

    for (index, offre) in catalogue.offres.iter().enumerate() {
        if offre.id.trim().is_empty() {
            violations.push(Violation::IdentifiantVide { index });
        }
        if offre.intitule.trim().is_empty() {
            violations.push(Violation::IntituleVide { index });
        }
        if !offre.id.trim().is_empty() && !identifiants.insert(&offre.id) {
            violations.push(Violation::IdentifiantDuplique {
                id: offre.id.clone(),
            });
        }
        if let Some(validation) = &offre.validation {
            if validation.relecteur.trim().is_empty() {
                violations.push(Violation::RelecteurVide {
                    id: offre.id.clone(),
                });
            }
        }
        if let Some(prix) = &offre.prix {
            if prix.minimum < 0 || prix.maximum < 0 {
                violations.push(Violation::PrixNegatif {
                    id: offre.id.clone(),
                });
            }
            if prix.minimum > prix.maximum {
                violations.push(Violation::FourchetteInversee {
                    id: offre.id.clone(),
                });
            }
            if prix.devise.trim().is_empty() {
                violations.push(Violation::DeviseVide {
                    id: offre.id.clone(),
                });
            }
            if offre.validation.is_none() {
                violations.push(Violation::OffreNonValideeAvecPrix {
                    id: offre.id.clone(),
                });
            }
            match &prix.validation {
                None => violations.push(Violation::PrixNonValide {
                    id: offre.id.clone(),
                }),
                Some(validation) if validation.relecteur.trim().is_empty() => {
                    violations.push(Violation::RelecteurVide {
                        id: offre.id.clone(),
                    });
                }
                Some(_) => {}
            }
        }
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// Parcourt uniquement les offres validées par un relecteur de l'agence.
pub fn citable_offers(catalogue: &Catalogue) -> impl Iterator<Item = &Offre> {
    catalogue.offres.iter().filter(|offre| {
        offre.validation.is_some()
            && offre
                .prix
                .as_ref()
                .map_or(true, |prix| prix.validation.is_some())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gabarits_livres_valides_sans_prix_ni_validation() {
        let catalogue = gabarits().unwrap();
        let attendus = [
            "maintenance-prouvee",
            "conformite-eaa-ecommerce",
            "delivrabilite",
            "mesure-consentement",
            "assistants-ia",
            "lisibilite-moteurs-ia",
            "sous-titrage",
            "design-system",
            "dossier-marches-publics",
        ];

        assert_eq!(catalogue.offres.len(), attendus.len());
        assert_eq!(validate(&catalogue), Ok(()));
        assert_eq!(
            catalogue
                .offres
                .iter()
                .map(|offre| offre.id.as_str())
                .collect::<HashSet<_>>(),
            attendus.into_iter().collect()
        );
        assert!(catalogue.offres.iter().all(|offre| offre.prix.is_none()));
        assert!(catalogue
            .offres
            .iter()
            .all(|offre| offre.validation.is_none()));
        assert_eq!(citable_offers(&catalogue).count(), 0);
    }

    fn validation() -> Validation {
        Validation {
            relecteur: "relecteur-offre-test".into(),
            date: "2026-12-01T12:00:00Z".parse().unwrap(),
        }
    }

    fn offre_test(id: &str) -> Offre {
        Offre {
            id: id.into(),
            intitule: "offre-test fictive".into(),
            description: "fixture offre-test, sans contenu commercial".into(),
            unite: "unité-test".into(),
            validation: Some(validation()),
            prix: None,
        }
    }

    fn catalogue(offres: Vec<Offre>) -> Catalogue {
        Catalogue { offres }
    }

    fn avec_prix(mut offre: Offre) -> Offre {
        offre.prix = Some(FourchettePrix {
            minimum: 0,
            maximum: 0,
            devise: "EUR".into(),
            validation: Some(validation()),
        });
        offre
    }

    #[test]
    fn invariants_du_catalogue() {
        let mut sans_id = offre_test("");
        let mut sans_intitule = offre_test("offre-test-2");
        sans_intitule.intitule.clear();
        let duplique = vec![offre_test("offre-test-3"), offre_test("offre-test-3")];
        let mut prix_negatif = avec_prix(offre_test("offre-test-4"));
        prix_negatif.prix.as_mut().unwrap().minimum = -1;
        let mut fourchette_inversee = avec_prix(offre_test("offre-test-5"));
        fourchette_inversee.prix.as_mut().unwrap().minimum = 1;
        let mut devise_absente = avec_prix(offre_test("offre-test-6"));
        devise_absente.prix.as_mut().unwrap().devise.clear();
        let mut prix_non_valide = avec_prix(offre_test("offre-test-7"));
        prix_non_valide.prix.as_mut().unwrap().validation = None;
        let mut offre_non_validee = avec_prix(offre_test("offre-test-8"));
        offre_non_validee.validation = None;
        sans_id.id.clear();

        let cas = [
            (
                "valide, sans prix",
                catalogue(vec![offre_test("offre-test-0")]),
                None,
            ),
            (
                "identifiant vide",
                catalogue(vec![sans_id]),
                Some(Violation::IdentifiantVide { index: 0 }),
            ),
            (
                "intitulé vide",
                catalogue(vec![sans_intitule]),
                Some(Violation::IntituleVide { index: 0 }),
            ),
            (
                "identifiant dupliqué",
                catalogue(duplique),
                Some(Violation::IdentifiantDuplique {
                    id: "offre-test-3".into(),
                }),
            ),
            (
                "prix négatif",
                catalogue(vec![prix_negatif]),
                Some(Violation::PrixNegatif {
                    id: "offre-test-4".into(),
                }),
            ),
            (
                "fourchette inversée",
                catalogue(vec![fourchette_inversee]),
                Some(Violation::FourchetteInversee {
                    id: "offre-test-5".into(),
                }),
            ),
            (
                "devise absente",
                catalogue(vec![devise_absente]),
                Some(Violation::DeviseVide {
                    id: "offre-test-6".into(),
                }),
            ),
            (
                "prix non validé",
                catalogue(vec![prix_non_valide]),
                Some(Violation::PrixNonValide {
                    id: "offre-test-7".into(),
                }),
            ),
            (
                "prix sur offre non validée",
                catalogue(vec![offre_non_validee]),
                Some(Violation::OffreNonValideeAvecPrix {
                    id: "offre-test-8".into(),
                }),
            ),
        ];

        for (nom, catalogue, attendu) in cas {
            let resultat = validate(&catalogue);
            match attendu {
                None => assert!(resultat.is_ok(), "cas: {nom}: {resultat:?}"),
                Some(attendu) => assert!(resultat.unwrap_err().contains(&attendu), "cas: {nom}"),
            }
        }
    }

    #[test]
    fn valide_relecteur_et_date_sont_requis_si_validation_presente() {
        let mut offre = offre_test("offre-test-9");
        offre.validation.as_mut().unwrap().relecteur.clear();
        assert!(validate(&catalogue(vec![offre])).unwrap_err().contains(
            &Violation::RelecteurVide {
                id: "offre-test-9".into()
            }
        ));
    }

    #[test]
    fn charge_toml_depuis_une_chaine() {
        let toml = r#"
            [[offres]]
            id = "offre-test-toml"
            intitule = "offre-test fictive"
            description = "fixture sans contenu commercial"
            unite = "unité-test"
        "#;
        let catalogue = depuis_toml(toml).unwrap();
        assert_eq!(catalogue.offres[0].id, "offre-test-toml");
        assert!(catalogue.offres[0].prix.is_none());
    }

    #[test]
    fn brouillon_depuis_sources_ne_contient_jamais_de_prix() {
        let (catalogue, provenance) = generer_brouillon(&[OffreSource {
            id: "audit-site".into(),
            intitule: "Audit du site".into(),
            description: "Description issue du document agence".into(),
            unite: "forfait".into(),
            source: "https://agence.test/offres".into(),
        }])
        .expect("valid draft");
        assert!(!catalogue.contains("prix"));
        assert!(provenance.contains("audit-site"));
        let rapport = verifier_brouillon(&catalogue, &provenance).expect("valid provenance");
        assert!(rapport.violations.is_empty());
        assert_eq!(rapport.prix_absents, vec!["audit-site"]);
    }

    #[test]
    fn brouillon_refuse_une_source_absente() {
        let erreur = generer_brouillon(&[OffreSource {
            id: "audit-site".into(),
            intitule: "Audit du site".into(),
            description: "Description".into(),
            unite: "forfait".into(),
            source: " ".into(),
        }])
        .expect_err("source required");
        assert!(matches!(erreur, CatalogueError::ProvenanceInvalide(_)));
    }

    #[test]
    fn offre_avec_prix_non_valide_n_est_pas_citable() {
        let mut offre = avec_prix(offre_test("offre-test-non-citable"));
        offre.prix.as_mut().expect("prix").validation = None;
        assert_eq!(citable_offers(&catalogue(vec![offre])).count(), 0);
    }

    #[test]
    fn charge_validation_et_prix_depuis_toml() {
        let toml = r#"
            [[offres]]
            id = "offre-test-validee"
            intitule = "offre-test fictive"
            description = "fixture sans contenu commercial"
            unite = "unité-test"

            [offres.validation]
            relecteur = "relecteur-offre-test"
            date = "2026-12-01T12:00:00Z"

            [offres.prix]
            minimum = 0
            maximum = 0
            devise = "EUR"

            [offres.prix.validation]
            relecteur = "relecteur-offre-test"
            date = "2026-12-01T12:00:00Z"
        "#;
        let catalogue = depuis_toml(toml).unwrap();
        assert_eq!(validate(&catalogue), Ok(()));
    }

    #[test]
    fn rejette_les_champs_inconnus() {
        let toml = r#"
            [[offres]]
            id = "offre-test-inconnue"
            intitule = "offre-test fictive"
            description = "fixture"
            unite = "unité-test"
            prix_magique = 42
        "#;
        assert!(matches!(depuis_toml(toml), Err(CatalogueError::Toml(_))));
    }

    #[test]
    fn une_offre_non_validee_n_est_jamais_citable() {
        let mut brouillon = offre_test("offre-test-brouillon");
        brouillon.validation = None;
        let catalogue = catalogue(vec![brouillon, offre_test("offre-test-validee")]);
        let citees: Vec<_> = citable_offers(&catalogue).collect();
        assert_eq!(citees.len(), 1);
        assert_eq!(citees[0].id, "offre-test-validee");
    }

    #[test]
    fn refuse_un_catalogue_trop_volumineux() {
        let contenu = " ".repeat(MAX_CATALOGUE_BYTES + 1);
        assert!(matches!(
            depuis_toml(&contenu),
            Err(CatalogueError::TropVolumineux)
        ));
    }

    #[test]
    fn brouillon_valide_sans_prix() {
        let rapport = verifier_brouillon(
            r#"[[offres]]
id = "audit-site"
intitule = "Audit de site"
description = "Description issue des sources"
unite = "jour"
"#,
            "[sources]\naudit-site = \"https://agence.example/offres\"",
        )
        .unwrap();
        assert!(rapport.est_valide(), "{rapport}");
        assert_eq!(rapport.prix_absents, ["audit-site"]);
    }

    #[test]
    fn brouillon_avec_prix_sans_source_est_refuse() {
        let rapport = verifier_brouillon(
            r#"[[offres]]
id = "audit-site"
intitule = "Audit de site"
description = "Description issue des sources"
unite = "jour"
prix = { minimum = 100, maximum = 200, devise = "EUR" }
"#,
            "[sources]",
        )
        .unwrap();
        assert!(!rapport.est_valide());
        assert!(rapport
            .violations
            .iter()
            .any(|v| v.contains("prix présent sans source")));
    }

    #[test]
    fn brouillon_refuse_une_validation_posee_par_l_agent() {
        let rapport = verifier_brouillon(
            r#"[[offres]]
id = "audit-site"
intitule = "Audit de site"
description = "Description issue des sources"
unite = "jour"
validation = { relecteur = "agent", date = "2026-12-01T12:00:00Z" }
"#,
            "[sources]\naudit-site = \"fiche.pdf\"",
        )
        .unwrap();
        assert!(!rapport.est_valide());
        assert!(rapport
            .violations
            .iter()
            .any(|v| v.contains("validation interdite")));
    }

    #[test]
    fn brouillon_refuse_un_champ_inconnu() {
        assert!(verifier_brouillon(
            r#"[[offres]]
id = "audit-site"
intitule = "Audit de site"
description = "Description issue des sources"
unite = "jour"
tarif_estime = 100
"#,
            "[sources]\naudit-site = \"fiche.pdf\"",
        )
        .is_err());
    }
}
