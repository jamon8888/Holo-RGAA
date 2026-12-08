//! Propositions de mise à jour du registre (PRD F-VEI-5, R13).
//!
//! Une proposition vit à côté du registre publié et ne le modifie jamais :
//! seule la décision humaine (`rgaa leviers approve`) appelle [`appliquer`]
//! pour publier. Son identifiant est l'empreinte SHA-256 de ses octets : ce
//! que le relecteur a lu est ce qu'il approuve.

use crate::{charger, parse_date, validate, ErreurChargement, Levier, Registre, Violation};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use thiserror::Error;
use toml_edit::{value, Array, ArrayOfTables, DocumentMut, Item, RawString, Table};

/// Taille maximale d'une proposition sérialisée.
pub const MAX_PROPOSITION_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Ajout,
    Modification,
    Retrait,
}

/// Contenu proposé pour un levier. La date de revue humaine n'en fait pas
/// partie : elle est posée à l'approbation, jamais par le déposant.
#[derive(Debug, Clone)]
pub struct Contenu {
    pub texte: String,
    pub etat: String,
    pub date: String,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposition {
    pub levier_id: String,
    /// Page consultée par le déposant.
    pub source_url: String,
    pub consulte_le: String,
    /// Levier publié au moment du dépôt (`None` : ajout).
    pub avant: Option<Levier>,
    /// Levier proposé (`None` : retrait).
    pub apres: Option<Levier>,
}

#[derive(Debug, Error)]
pub enum Refus {
    #[error("source absente ou invalide : une URL http(s) est exigée")]
    Source,
    #[error("date de consultation invalide ou dans le futur (AAAA-MM-JJ)")]
    Consultation,
    #[error("identifiant, texte, état et source du levier sont obligatoires")]
    ChampVide,
    #[error("un ajout ou une modification exige un contenu, un retrait n'en prend pas")]
    Contenu,
    #[error("le levier existe déjà")]
    DejaPublie,
    #[error("levier absent du registre")]
    Absent,
    #[error("le registre a changé depuis le dépôt : déposer une nouvelle proposition")]
    Perimee,
    #[error("proposition illisible, trop volumineuse ou altérée")]
    Illisible,
    #[error("format de registre non modifiable : les leviers doivent être des tables [[leviers]]")]
    Format,
    #[error("la proposition casse les invariants du registre : {0}")]
    Invariants(String),
    #[error(transparent)]
    Registre(#[from] ErreurChargement),
}

/// Dossier des propositions d'un registre : `<registre>.propositions/`.
pub fn dossier_propositions(registre: &Path) -> PathBuf {
    let mut chemin = registre.as_os_str().to_owned();
    chemin.push(".propositions");
    PathBuf::from(chemin)
}

/// Identifiant d'une proposition : SHA-256 hexadécimal de ses octets.
pub fn identifiant(octets: &[u8]) -> String {
    Sha256::digest(octets)
        .iter()
        .map(|octet| format!("{octet:02x}"))
        .collect()
}

/// Construit une proposition contre le registre publié et refuse celle qui,
/// une fois approuvée aujourd'hui, casserait ses invariants.
#[must_use = "une proposition refusée ne doit pas être déposée"]
pub fn preparer(
    registre_toml: &str,
    operation: Operation,
    levier_id: &str,
    contenu: Option<Contenu>,
    source_url: &str,
    consulte_le: &str,
    aujourd_hui: NaiveDate,
) -> Result<Proposition, Refus> {
    let registre = charger(registre_toml)?;
    let avant = publie(&registre, levier_id).cloned();
    match operation {
        Operation::Ajout if avant.is_some() => return Err(Refus::DejaPublie),
        Operation::Modification | Operation::Retrait if avant.is_none() => {
            return Err(Refus::Absent)
        }
        _ => {}
    }
    if contenu.is_none() != (operation == Operation::Retrait) {
        return Err(Refus::Contenu);
    }
    let proposition = Proposition {
        levier_id: levier_id.to_string(),
        source_url: source_url.to_string(),
        consulte_le: consulte_le.to_string(),
        avant,
        apres: contenu.map(|contenu| Levier {
            id: levier_id.to_string(),
            texte: contenu.texte,
            etat: contenu.etat,
            date: contenu.date,
            source: contenu.source,
            date_revue_humaine: None,
        }),
    };
    appliquer(registre_toml, &proposition, aujourd_hui)?;
    Ok(proposition)
}

/// Registre TOML résultant de l'approbation de `proposition` le `date_revue`.
/// Revalide tout : le fichier de proposition n'est pas de confiance.
#[must_use = "le registre résultant doit être publié ou écarté"]
pub fn appliquer(
    registre_toml: &str,
    proposition: &Proposition,
    date_revue: NaiveDate,
) -> Result<String, Refus> {
    verifier(proposition, date_revue)?;
    let registre = charger(registre_toml)?;
    if publie(&registre, &proposition.levier_id) != proposition.avant.as_ref() {
        return Err(Refus::Perimee);
    }

    // `toml_edit` conserve les commentaires et la mise en forme du registre.
    let mut document: DocumentMut = registre_toml.parse().map_err(|_| Refus::Format)?;
    // `leviers = []` devient des tables `[[leviers]]`. La clé est recréée (son
    // décor casserait l'en-tête) et son commentaire passe sur la table ajoutée.
    let mut commentaire = None;
    if document
        .get("leviers")
        .and_then(Item::as_array)
        .is_some_and(Array::is_empty)
    {
        commentaire = document
            .key("leviers")
            .and_then(|cle| cle.leaf_decor().prefix())
            .and_then(RawString::as_str)
            .filter(|texte| !texte.is_empty())
            .map(|texte| format!("\n{texte}"));
        document.remove("leviers");
        document.insert("leviers", Item::ArrayOfTables(ArrayOfTables::new()));
    }
    let tables = document["leviers"]
        .as_array_of_tables_mut()
        .ok_or(Refus::Format)?;
    let position = tables
        .iter()
        .position(|table| table.get("id").and_then(Item::as_str) == Some(&proposition.levier_id));
    match (&proposition.apres, position) {
        (None, Some(position)) => {
            tables.remove(position);
        }
        (None, None) => return Err(Refus::Absent),
        (Some(levier), position) => {
            let position = position.unwrap_or_else(|| {
                tables.push(Table::new());
                tables.len() - 1
            });
            let table = tables.get_mut(position).ok_or(Refus::Format)?;
            if let Some(commentaire) = commentaire {
                table.decor_mut().set_prefix(commentaire);
            }
            let date_revue = date_revue.to_string();
            for (cle, texte) in champs(levier)
                .into_iter()
                .chain([("date_revue_humaine", date_revue.as_str())])
            {
                if table.get(cle).and_then(Item::as_str) != Some(texte) {
                    table[cle] = value(texte);
                }
            }
        }
    }
    if tables.is_empty() {
        document.remove("leviers");
        document.insert("leviers", value(Array::new()));
    }

    let resultat = document.to_string();
    validate(&charger(&resultat)?).map_err(|violations| Refus::Invariants(decrire(&violations)))?;
    Ok(resultat)
}

impl Proposition {
    /// Relit les octets d'une proposition déposée sous `id`.
    #[must_use = "une proposition illisible ne doit pas être traitée"]
    pub fn lire(octets: &[u8], id: &str) -> Result<Self, Refus> {
        if octets.len() > MAX_PROPOSITION_BYTES || identifiant(octets) != id {
            return Err(Refus::Illisible);
        }
        serde_json::from_slice(octets).map_err(|_| Refus::Illisible)
    }

    /// Octets à déposer.
    #[must_use = "les octets doivent être déposés"]
    pub fn octets(&self) -> Result<Vec<u8>, Refus> {
        let octets = serde_json::to_vec_pretty(self).map_err(|_| Refus::Illisible)?;
        if octets.len() > MAX_PROPOSITION_BYTES {
            return Err(Refus::Illisible);
        }
        Ok(octets)
    }

    /// Diff lisible. Les valeurs sont échappées (`{:?}`) : un texte proposé ne
    /// peut pas maquiller l'affichage du relecteur.
    pub fn diff(&self) -> String {
        let operation = match (&self.avant, &self.apres) {
            (None, _) => "ajout",
            (_, None) => "retrait",
            _ => "modification",
        };
        let mut lignes = vec![
            format!("{operation} du levier {:?}", self.levier_id),
            format!(
                "source consultée : {:?} le {:?}",
                self.source_url, self.consulte_le
            ),
        ];
        let avant = self.avant.as_ref().map(champs);
        let apres = self.apres.as_ref().map(champs);
        for index in 1..5 {
            let ancien = avant.map(|champs| champs[index]);
            let nouveau = apres.map(|champs| champs[index]);
            if ancien == nouveau {
                continue;
            }
            if let Some((cle, texte)) = ancien {
                lignes.push(format!("- {cle} = {texte:?}"));
            }
            if let Some((cle, texte)) = nouveau {
                lignes.push(format!("+ {cle} = {texte:?}"));
            }
        }
        lignes.join("\n")
    }
}

fn publie<'a>(registre: &'a Registre, id: &str) -> Option<&'a Levier> {
    registre.leviers.iter().find(|levier| levier.id == id)
}

fn champs(levier: &Levier) -> [(&'static str, &str); 5] {
    [
        ("id", &levier.id),
        ("texte", &levier.texte),
        ("etat", &levier.etat),
        ("date", &levier.date),
        ("source", &levier.source),
    ]
}

fn verifier(proposition: &Proposition, aujourd_hui: NaiveDate) -> Result<(), Refus> {
    let url = &proposition.source_url;
    let hote = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .and_then(|reste| reste.split(['/', '?', '#']).next());
    if hote.map_or(true, str::is_empty) || url.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(Refus::Source);
    }
    if parse_date(&proposition.consulte_le).map_or(true, |date| date > aujourd_hui) {
        return Err(Refus::Consultation);
    }
    if proposition.levier_id.trim().is_empty() {
        return Err(Refus::ChampVide);
    }
    match &proposition.apres {
        None if proposition.avant.is_none() => Err(Refus::Contenu),
        None => Ok(()),
        Some(levier) if levier.id != proposition.levier_id => Err(Refus::Illisible),
        Some(levier) if levier.date_revue_humaine.is_some() => Err(Refus::Illisible),
        Some(levier) if champs(levier).iter().any(|(_, t)| t.trim().is_empty()) => {
            Err(Refus::ChampVide)
        }
        Some(_) => Ok(()),
    }
}

fn decrire(violations: &[Violation]) -> String {
    violations
        .iter()
        .map(|v| format!("{:?} : {}", v.levier_id.as_deref().unwrap_or(""), v.message))
        .collect::<Vec<_>>()
        .join(" ; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGISTRE: &str = r#"# Registre de l'instance
schema_version = 1

# Commentaire à conserver
[[leviers]]
id = "levier-test"
texte = "Ancien texte fictif"
etat = "levier-test" # état fictif
date = "2026-01-01"
source = "https://example.invalid/levier-test"
date_revue_humaine = "2026-01-02"
"#;
    const URL: &str = "https://example.invalid/veille";

    fn jour() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 3, 1).expect("date fixture valide")
    }

    fn contenu(texte: &str) -> Option<Contenu> {
        Some(Contenu {
            texte: texte.into(),
            etat: "levier-test".into(),
            date: "2026-01-01".into(),
            source: "https://example.invalid/levier-test".into(),
        })
    }

    fn deposer(
        operation: Operation,
        id: &str,
        contenu: Option<Contenu>,
    ) -> Result<Proposition, Refus> {
        preparer(REGISTRE, operation, id, contenu, URL, "2026-02-28", jour())
    }

    #[test]
    fn refuse_une_proposition_sans_source_ou_non_consultee() {
        for (url, consulte_le) in [
            ("", "2026-02-28"),
            ("pas une url", "2026-02-28"),
            ("https://", "2026-02-28"),
            ("https:///chemin", "2026-02-28"),
            (URL, ""),
            (URL, "2026-03-02"),
        ] {
            assert!(
                preparer(
                    REGISTRE,
                    Operation::Retrait,
                    "levier-test",
                    None,
                    url,
                    consulte_le,
                    jour()
                )
                .is_err(),
                "{url:?} {consulte_le:?}"
            );
        }
    }

    #[test]
    fn refuse_ce_qui_casse_le_registre() {
        let mut sans_source = contenu("x").expect("fixture");
        sans_source.source = " ".into();
        let mut date_invalide = contenu("x").expect("fixture");
        date_invalide.date = "2026-13-01".into();
        let mut posterieure_a_la_revue = contenu("x").expect("fixture");
        posterieure_a_la_revue.date = "2027-01-01".into();
        for (operation, id, contenu) in [
            (Operation::Ajout, "levier-test", contenu("doublon")),
            (Operation::Modification, "inconnu", contenu("x")),
            (Operation::Retrait, "inconnu", None),
            (Operation::Retrait, "levier-test", contenu("x")),
            (Operation::Ajout, "nouveau", None),
            (Operation::Ajout, " ", contenu("x")),
            (Operation::Ajout, "nouveau", Some(sans_source)),
            (Operation::Ajout, "nouveau", Some(date_invalide)),
            (Operation::Ajout, "nouveau", Some(posterieure_a_la_revue)),
        ] {
            assert!(
                deposer(operation, id, contenu).is_err(),
                "{operation:?} {id}"
            );
        }
    }

    #[test]
    fn applique_en_conservant_les_commentaires_et_date_la_revue() {
        let proposition = deposer(
            Operation::Modification,
            "levier-test",
            contenu("Nouveau texte fictif"),
        )
        .expect("proposition valide");
        let resultat = appliquer(REGISTRE, &proposition, jour()).expect("application");
        for attendu in [
            "# Registre de l'instance",
            "# Commentaire à conserver",
            "# état fictif",
            "texte = \"Nouveau texte fictif\"",
            "date_revue_humaine = \"2026-03-01\"",
        ] {
            assert!(resultat.contains(attendu), "{attendu} absent de {resultat}");
        }
        assert_eq!(
            proposition.diff(),
            "modification du levier \"levier-test\"\n\
             source consultée : \"https://example.invalid/veille\" le \"2026-02-28\"\n\
             - texte = \"Ancien texte fictif\"\n\
             + texte = \"Nouveau texte fictif\""
        );
        // Le registre a bougé : la même proposition ne s'applique plus.
        assert!(matches!(
            appliquer(&resultat, &proposition, jour()),
            Err(Refus::Perimee)
        ));
    }

    #[test]
    fn retrait_du_dernier_levier_puis_ajout() {
        let retrait = deposer(Operation::Retrait, "levier-test", None).expect("retrait valide");
        let vide = appliquer(REGISTRE, &retrait, jour()).expect("retrait appliqué");
        assert!(vide.contains("\nleviers = []\n"), "{vide}");
        assert!(charger(&vide)
            .expect("registre relisible")
            .leviers
            .is_empty());

        let ajout = preparer(
            &vide,
            Operation::Ajout,
            "nouveau",
            contenu("Texte fictif"),
            URL,
            "2026-02-28",
            jour(),
        )
        .expect("ajout valide");
        let resultat = appliquer(&vide, &ajout, jour()).expect("ajout appliqué");
        assert!(resultat.contains("\n[[leviers]]\n"), "{resultat}");
        assert!(resultat.contains("# Registre de l'instance"), "{resultat}");
        let commente = "schema_version = 1\n# Aucun levier pour l'instant\nleviers = []\n";
        let annote = appliquer(commente, &ajout, jour()).expect("ajout appliqué");
        assert!(
            annote.contains("# Aucun levier pour l'instant\n[[leviers]]\n"),
            "{annote}"
        );
        let registre = charger(&resultat).expect("registre relisible");
        assert_eq!(registre.leviers[0].id, "nouveau");
        assert_eq!(
            registre.leviers[0].date_revue_humaine.as_deref(),
            Some("2026-03-01")
        );
    }

    #[test]
    fn une_proposition_alteree_ou_prerevue_est_refusee() {
        let mut proposition = deposer(Operation::Ajout, "nouveau", contenu("Texte fictif"))
            .expect("proposition valide");
        let octets = proposition.octets().expect("sérialisable");
        let id = identifiant(&octets);
        assert_eq!(
            Proposition::lire(&octets, &id).expect("relecture"),
            proposition
        );
        assert!(Proposition::lire(&[octets.as_slice(), b" "].concat(), &id).is_err());

        if let Some(levier) = proposition.apres.as_mut() {
            levier.date_revue_humaine = Some("2026-01-02".into());
        }
        assert!(appliquer(REGISTRE, &proposition, jour()).is_err());
    }

    #[test]
    fn le_diff_echappe_les_sequences_de_controle() {
        let proposition = deposer(Operation::Ajout, "nouveau", contenu("a\x1b[2K\n+ b"))
            .expect("proposition valide");
        assert!(!proposition.diff().contains('\x1b'));
        assert_eq!(proposition.diff().lines().count(), 6);
    }
}
