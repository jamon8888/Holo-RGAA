//! Export guardrails: refuse legally indefensible documents.
//!
//! Every check maps to a decided rule: 5-page sample with small-site
//! exception, mandatory feedback contact, 4 proofs per non-conformity,
//! complete derogations. Nothing here changes a legal status; it only
//! blocks the export of an undefendable file.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use rgaa_core::{AuditBundle, CriterionStatus};

use crate::ReportError;

/// Minimum sample pages (home, contact, legal, accessibility, sitemap).
pub const ECHANTILLON_MIN: usize = 5;

/// Minimum technical-documentation retention, in years (EAA 2019/882).
pub const CONSERVATION_MIN_ANS: u8 = 5;

/// Feedback contact of the declaration (UE 2018/1523, mandatory everywhere).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct Contact {
    /// Channel kind: email, form, phone.
    pub canal: String,
    pub email: Option<String>,
    pub telephone: Option<String>,
    pub formulaire: Option<String>,
    pub delai_reponse: Option<String>,
}

/// One disproportionate-burden derogation: all three fields or blocked.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct Derogation {
    pub contenu: String,
    pub motif: String,
    pub alternative: String,
    pub date_reexamen: String,
}

/// Technical-documentation retention (EAA 2019/882: five years). Distinct from
/// the 12-month review cycle of the national packs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct Conservation {
    /// Start of the retention period, as a calendar date `YYYY-MM-DD`.
    pub debut: String,
    /// Retention length in years; below [`CONSERVATION_MIN_ANS`] is blocked.
    pub duree_annees: u8,
}

/// Presumption of conformity claimed through a standard (EAA art. 15).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct PresomptionConformite {
    /// Standard relied upon, e.g. "EN 301 549".
    pub norme: String,
    /// Reference or version of that standard.
    pub reference: String,
}

/// Content outside the obligation (UE off-scope list + national extensions).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct ContenuNonSoumis {
    pub categorie: String,
    pub justification: String,
    pub alternative: Option<String>,
}

/// One sampled page of the regulatory sample.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct PageEchantillon {
    pub id: String,
    #[serde(rename = "type")]
    pub page_type: String,
    pub url: String,
}

/// Section Auto Research dans le pack d'export (F-AR-7, #828).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct RechercheAuto {
    /// Plan de recherche associé.
    pub plan_id: String,
    /// Statut du plan.
    pub statut: String,
    /// Clusters identifiés.
    #[serde(default)]
    pub clusters: Vec<ClusterResume>,
    /// Constats détectés (striking, cannibalisation, gap, robots-ia).
    #[serde(default)]
    pub constats: Vec<ConstatResume>,
    /// Opportunités générées (avec blockers F-AR-8).
    #[serde(default)]
    pub opportunites: Vec<OpportuniteResume>,
    /// Brief généré (markdown).
    #[serde(default)]
    pub brief_markdown: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct ClusterResume {
    pub requete_principale: String,
    pub requetes: Vec<String>,
    pub pages_communes: Vec<String>,
    pub impressions: u64,
    pub cible: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct ConstatResume {
    pub mecanisme: String,
    pub actif: String,
    pub empreinte_preuve: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct OpportuniteResume {
    pub regle_id: String,
    pub actif: String,
    pub levier_id: String,
    pub prix_min: Option<i64>,
    pub prix_max: Option<i64>,
    pub devise: Option<String>,
    #[serde(default)]
    pub blockers: Vec<BlockerResume>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct BlockerResume {
    pub type_bloqueur: String,
    pub severite: i32,
}

/// Declaration inputs beside the audit bundle. `extensions` holds one object
/// per country and never duplicates the core.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, JsonSchema)]
pub struct ExportPack {
    pub pages: Vec<PageEchantillon>,
    pub contact: Option<Contact>,
    #[serde(default)]
    pub derogations: Vec<Derogation>,
    #[serde(default)]
    pub non_soumis: Vec<ContenuNonSoumis>,
    /// Justification when the site holds fewer than [`ECHANTILLON_MIN`] pages.
    #[serde(default)]
    pub site_petit_justification: Option<String>,
    #[serde(default)]
    pub conservation: Option<Conservation>,
    #[serde(default)]
    pub presomption: Option<PresomptionConformite>,
    #[serde(default)]
    pub extensions: serde_json::Value,
    /// Section Auto Research (F-AR-7, #828).
    #[serde(default)]
    pub recherche_auto: Option<RechercheAuto>,
}

fn vide(value: &str) -> bool {
    value.trim().is_empty()
}

/// Feedback destination selected by the channel kind: `email` reads the
/// address, `telephone` the number, `formulaire` the form URL. Any other
/// kind accepts the first non-blank destination as fallback.
pub fn destination_contact(contact: &Contact) -> Option<&str> {
    match contact.canal.trim() {
        "email" => contact.email.as_deref().filter(|d| !vide(d)),
        "telephone" => contact.telephone.as_deref().filter(|d| !vide(d)),
        "formulaire" => contact.formulaire.as_deref().filter(|d| !vide(d)),
        _ => [
            contact.email.as_deref(),
            contact.telephone.as_deref(),
            contact.formulaire.as_deref(),
        ]
        .into_iter()
        .flatten()
        .find(|d| !vide(d)),
    }
}

/// Refuses the export when any guardrail fails. The first failure wins so
/// the caller fixes issues one precise message at a time.
pub fn validate_export(bundle: &AuditBundle, pack: &ExportPack) -> Result<(), ReportError> {
    let petit = pack
        .site_petit_justification
        .as_deref()
        .is_some_and(|j| !vide(j));
    if pack.pages.len() < ECHANTILLON_MIN && !petit {
        return Err(ReportError::invalid_input(format!(
            "échantillon insuffisant : {} pages, {} minimum (ou justification site petit)",
            pack.pages.len(),
            ECHANTILLON_MIN
        )));
    }
    let contact = pack.contact.as_ref().ok_or_else(|| {
        ReportError::invalid_input("contact de retour d'information manquant".to_string())
    })?;
    if destination_contact(contact).is_none() {
        return Err(ReportError::invalid_input(
            "destination du contact de retour d'information manquante".to_string(),
        ));
    }

    let findings = bundle
        .findings
        .iter()
        .chain(bundle.pages.iter().flat_map(|page| page.findings.iter()));
    for finding in findings {
        if !matches!(
            finding.status,
            CriterionStatus::Fail | CriterionStatus::Error
        ) {
            continue;
        }
        if finding.description.as_deref().is_some_and(|d| !vide(d))
            && !vide(&finding.url)
            && !finding.evidence.is_empty()
            && finding.remediation.as_deref().is_some_and(|r| !vide(r))
        {
            continue;
        }
        return Err(ReportError::invalid_input(format!(
            "preuve incomplète pour la non-conformité '{}' : intitulé, URL, DOM/capture et recommandation exigés",
            finding.id
        )));
    }

    for derogation in &pack.derogations {
        if vide(&derogation.contenu)
            || vide(&derogation.motif)
            || vide(&derogation.alternative)
            || vide(&derogation.date_reexamen)
        {
            return Err(ReportError::invalid_input(format!(
                "dérogation incomplète pour '{}' : motif, alternative et réexamen exigés",
                derogation.contenu
            )));
        }
    }
    if let Some(conservation) = &pack.conservation {
        if chrono::NaiveDate::parse_from_str(&conservation.debut, "%Y-%m-%d").is_err()
            || conservation.duree_annees < CONSERVATION_MIN_ANS
        {
            return Err(ReportError::invalid_input(format!(
                "conservation de la documentation technique : début au format YYYY-MM-DD et {CONSERVATION_MIN_ANS} ans minimum exigés"
            )));
        }
    }
    if let Some(presomption) = &pack.presomption {
        if vide(&presomption.norme) || vide(&presomption.reference) {
            return Err(ReportError::invalid_input(
                "présomption de conformité : norme et référence exigées".to_string(),
            ));
        }
    }
    Ok(())
}

/// JSON Schema of the pivot payload (core aligned to UE 2018/1523 plus
/// per-country `extensions`). The schema is derived, never hand-maintained.
#[must_use]
pub fn schema_export_pack() -> serde_json::Value {
    serde_json::to_value(schemars::schema_for!(ExportPack)).unwrap_or(serde_json::Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgaa_core::{AuditConfig, Finding};

    fn proved(url: &str) -> Finding {
        let mut finding = Finding::new("finding-1");
        finding.rule = "rgaa-1.1".into();
        finding.url = url.into();
        finding.target = "#main".into();
        finding.status = CriterionStatus::Fail;
        finding.description = Some("missing alternative text".into());
        finding.remediation = Some("add alt text".into());
        finding.evidence = vec![rgaa_core::EvidenceRef::new("dom", "abc123")];
        finding
    }

    fn pack() -> ExportPack {
        ExportPack {
            pages: (1..=5)
                .map(|i| PageEchantillon {
                    id: format!("P{i:02}"),
                    page_type: "Page".into(),
                    url: format!("https://example.test/{i}"),
                })
                .collect(),
            contact: Some(Contact {
                canal: "email".into(),
                email: Some("aide@example.test".into()),
                telephone: None,
                formulaire: None,
                delai_reponse: None,
            }),
            derogations: vec![Derogation {
                contenu: "carte interactive".into(),
                motif: "refonte chiffrée".into(),
                alternative: "tableau sur demande".into(),
                date_reexamen: "2027-09-19".into(),
            }],
            non_soumis: Vec::new(),
            site_petit_justification: None,
            conservation: None,
            presomption: None,
            extensions: serde_json::json!({}),
            recherche_auto: None,
        }
    }

    fn bundle_with(findings: Vec<Finding>) -> AuditBundle {
        let mut bundle =
            AuditBundle::new("audit-1", "https://example.test", AuditConfig::default());
        bundle.findings = findings;
        bundle
    }

    #[test]
    fn pack_complet_passe() {
        let bundle = bundle_with(vec![proved("https://example.test/contact")]);
        assert!(validate_export(&bundle, &pack()).is_ok());
    }

    #[test]
    fn contact_manquant_bloque() {
        let mut pack = pack();
        pack.contact = None;
        let bundle = bundle_with(Vec::new());
        assert!(validate_export(&bundle, &pack).is_err());
    }

    #[test]
    fn echantillon_insuffisant_bloque_sauf_site_petit() {
        let mut pack = pack();
        pack.pages.truncate(2);
        let bundle = bundle_with(Vec::new());
        assert!(validate_export(&bundle, &pack).is_err());
        pack.site_petit_justification = Some("site vitrine de 2 pages".into());
        assert!(validate_export(&bundle, &pack).is_ok());
    }

    #[test]
    fn preuve_manquante_bloque() {
        let mut bare = proved("https://example.test/contact");
        bare.evidence.clear();
        bare.remediation = None;
        let bundle = bundle_with(vec![bare]);
        let error = validate_export(&bundle, &pack()).unwrap_err();
        assert!(error.to_string().contains("finding-1"));
    }

    #[test]
    fn derogation_incomplete_bloque() {
        let mut pack = pack();
        pack.derogations[0].alternative.clear();
        let bundle = bundle_with(Vec::new());
        assert!(validate_export(&bundle, &pack).is_err());
    }

    #[test]
    fn conservation_sous_cinq_ans_bloque() {
        let mut pack = pack();
        let bundle = bundle_with(Vec::new());
        pack.conservation = Some(Conservation {
            debut: "2026-11-20".into(),
            duree_annees: 4,
        });
        assert!(validate_export(&bundle, &pack).is_err());
        pack.conservation.as_mut().unwrap().duree_annees = 5;
        assert!(validate_export(&bundle, &pack).is_ok());
    }

    #[test]
    fn conservation_date_invalide_bloque() {
        let mut pack = pack();
        let bundle = bundle_with(Vec::new());
        pack.conservation = Some(Conservation {
            debut: "2026-13-45".into(),
            duree_annees: CONSERVATION_MIN_ANS,
        });
        assert!(validate_export(&bundle, &pack).is_err());
    }

    #[test]
    fn presomption_incomplete_bloque() {
        let mut pack = pack();
        let bundle = bundle_with(Vec::new());
        pack.presomption = Some(PresomptionConformite {
            norme: "EN 301 549".into(),
            reference: " ".into(),
        });
        assert!(validate_export(&bundle, &pack).is_err());
        pack.presomption.as_mut().unwrap().reference = "V3.2.1".into();
        assert!(validate_export(&bundle, &pack).is_ok());
    }

    #[test]
    fn schema_derive_noyau_et_extensions() {
        let schema = schema_export_pack();
        let props = &schema["properties"];
        for key in [
            "pages",
            "contact",
            "derogations",
            "non_soumis",
            "extensions",
        ] {
            assert!(
                props.get(key).is_some(),
                "propriété {key} absente du schéma"
            );
        }
    }

    #[test]
    fn serde_rejette_contact_sans_canal() {
        let raw = serde_json::json!({
            "pages": [],
            "contact": { "email": "aide@example.test" },
        });
        assert!(serde_json::from_value::<ExportPack>(raw).is_err());
    }
}
