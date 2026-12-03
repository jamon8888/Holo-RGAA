use indexmap::IndexMap;
use rgaa_core::catalog::AxeCoverage;
use rgaa_core::registry::Outcome;
use rgaa_core::{
    Classification, CriterionResult, CriterionStatus, MechanismKind, MechanismRegistry,
    RgaaCatalog, RgaaError, Violation,
};
use std::sync::OnceLock;

pub struct AxeMapper;

const CAPPED_REVIEW_JUSTIFICATION: &str =
    "axe-core violation sur une entrée plafonnée à review : l'indice est réel mais le verdict est plafonné à needs_review";

impl AxeMapper {
    /// Map axe-core output to RGAA criterion results.
    ///
    /// Two input shapes are accepted, on purpose :
    ///   * un **tableau** de violations — la forme historique, encore émise par les
    ///     fixtures, les instantanés et le chemin natif ;
    ///   * l'**objet** résolu par `axe.run()`, dont on lit `violations` et `incomplete`.
    ///
    /// `incomplete` porte les cas qu'axe n'a pas pu trancher. Les jeter transformait un
    /// « je ne sais pas » en `Pass` pour tout critère à couverture complète : le défaut de
    /// #199 sous une autre forme, et le prérequis bloquant n° 1 de l'addendum
    /// `human-criteria-automation.md`.
    ///
    /// Output: HashMap of criterion_id → CriterionResult
    #[must_use = "le résultat du mapping doit être utilisé"]
    pub fn map(axe_json: &str) -> Result<IndexMap<String, CriterionResult>, RgaaError> {
        let mapping = Self::rgaa_to_axe_map();
        let parsed: serde_json::Value = serde_json::from_str(axe_json)
            .map_err(|e| RgaaError::AxeCore(format!("Failed to parse axe violations JSON: {e}")))?;
        let (violations, incomplete) = Self::split_run(parsed)?;

        let mut results: IndexMap<String, CriterionResult> = IndexMap::new();

        // Only a criterion whose mapped rules decide every one of its tests may be
        // asserted Pass: for those, axe finding nothing really is evidence. A criterion
        // with AxeCoverage::Partial gets no entry here — its rules can raise a Fail
        // below, but their silence proves nothing, so it is left to the pipeline's
        // fallback instead of being initialised to a Pass no rule could contradict
        // (#199, #201).
        for rgaa_id in mapping
            .iter()
            .filter(|(_, m)| m.coverage == AxeCoverage::Complete)
            .map(|(id, _)| id)
        {
            results.insert(
                rgaa_id.clone(),
                CriterionResult {
                    criterion_id: rgaa_id.clone(),
                    title: String::new(),
                    classification: Classification::Deterministe,
                    status: CriterionStatus::Pass,
                    violations: vec![],
                    confidence: None,
                    raw_confidence: None,
                    justification: None,
                    source: "axe-core".to_string(),
                    citations: vec![],
                    considered_sources: vec![],
                    tests: vec![],
                    automated_verdict: None,
                    verdict_basis: Vec::new(),
                    evidence: Vec::new(),
                    confidence_calibration_version: None,
                    review_required: false,
                    review_reason: None,
                    verified_status: None,
                    review_events: Vec::new(),
                },
            );
        }

        // Map violations to criteria. A partial-coverage criterion enters the results
        // here and only here, which is why a violation may have to create its entry.
        //
        // A mechanism capped at `review` (outcome_cap) turns a violation into
        // `NeedsReview` instead of `Fail`: the evidence is real, but the verdict
        // ceiling forbids a hard failure.
        for violation in &violations {
            for (rgaa_id, mechanism) in mapping {
                if !mechanism.rules.iter().any(|rule| rule == &violation.id) {
                    continue;
                }
                let capped = mechanism.review_only;
                let result = results
                    .entry(rgaa_id.clone())
                    .or_insert_with(|| CriterionResult {
                        criterion_id: rgaa_id.clone(),
                        title: String::new(),
                        classification: Classification::Deterministe,
                        status: if capped {
                            CriterionStatus::NeedsReview
                        } else {
                            CriterionStatus::Fail
                        },
                        violations: vec![],
                        confidence: None,
                        raw_confidence: None,
                        justification: Some(if capped {
                            CAPPED_REVIEW_JUSTIFICATION.to_string()
                        } else {
                            "Partial axe coverage: a violation was found, but axe does not \
                                 decide every test of this criterion"
                                .to_string()
                        }),
                        source: "axe-core".to_string(),
                        citations: vec![],
                        considered_sources: vec![],
                        tests: vec![],
                        automated_verdict: None,
                        verdict_basis: Vec::new(),
                        evidence: Vec::new(),
                        confidence_calibration_version: None,
                        review_required: false,
                        review_reason: None,
                        verified_status: None,
                        review_events: Vec::new(),
                    });
                if mechanism.review_only {
                    result.status = CriterionStatus::NeedsReview;
                    result.review_required = true;
                    if !result
                        .violations
                        .iter()
                        .any(|existing| existing.rule_id == violation.id)
                    {
                        let reason = format!(
                            "{} : indice suspect, non concluant à lui seul (plafond review)",
                            violation.id
                        );
                        result.review_reason = Some(match result.review_reason.take() {
                            Some(previous) => format!("{previous} ; {reason}"),
                            None => reason,
                        });
                    }
                } else {
                    result.status = CriterionStatus::Fail;
                }
                result.violations.push(Violation {
                    rule_id: violation.id.clone(),
                    impact: violation.impact.clone(),
                    description: violation.description.clone(),
                    nodes_affected: violation.nodes.len(),
                    // A capped finding is sent to human review, so it must keep the
                    // affected nodes as evidence. Uncapped findings keep their
                    // historical payload unchanged (#279).
                    nodes: if mechanism.review_only {
                        violation.nodes.clone()
                    } else {
                        Vec::new()
                    },
                    targets: violation
                        .nodes
                        .iter()
                        .map(|node| {
                            let target = node.get("target")?.as_array()?;
                            if target.len() != 1 {
                                return None;
                            }
                            let selector = target[0].as_str()?.trim();
                            (!selector.is_empty()).then(|| rgaa_core::ViolationTarget {
                                // page_url is set when this target is routed transversely.
                                page_url: None,
                                selector: selector.to_owned(),
                            })
                        })
                        .collect(),
                });
            }
        }

        Self::apply_incomplete(&mut results, mapping, &incomplete);

        Ok(results)
    }

    /// Applique le plafond `review` à un résultat, qu'il vienne d'être créé pour une
    /// couverture partielle ou qu'il ait déjà été initialisé à `Pass` pour une
    /// couverture complète. Un `Fail` prouvé ne se dégrade jamais.
    #[cfg(test)]
    fn apply_capped_review(result: &mut CriterionResult, violation_id: &str) {
        if result.status == CriterionStatus::Fail {
            return;
        }
        result.status = CriterionStatus::NeedsReview;
        result.review_required = true;
        if result.review_reason.is_none() {
            result.review_reason = Some(format!(
                "verdict plafonné à review par une entrée axe — violation {violation_id} n'est pas un Fail ferme"
            ));
        }
        if result.justification.is_none() {
            result.justification = Some(CAPPED_REVIEW_JUSTIFICATION.to_string());
        }
    }

    /// Accepte le tableau de violations nu comme l'objet complet d'`axe.run()`.
    fn split_run(
        parsed: serde_json::Value,
    ) -> Result<(Vec<AxeViolation>, Vec<AxeIncomplete>), RgaaError> {
        fn field<T: serde::de::DeserializeOwned>(
            value: Option<serde_json::Value>,
            name: &str,
        ) -> Result<Vec<T>, RgaaError> {
            match value {
                None | Some(serde_json::Value::Null) => Ok(Vec::new()),
                Some(value) => serde_json::from_value(value).map_err(|e| {
                    RgaaError::AxeCore(format!("Failed to parse axe '{name}' JSON: {e}"))
                }),
            }
        }
        match parsed {
            serde_json::Value::Array(_) => Ok((field(Some(parsed), "violations")?, Vec::new())),
            serde_json::Value::Object(mut run) => Ok((
                field(run.remove("violations"), "violations")?,
                field(run.remove("incomplete"), "incomplete")?,
            )),
            other => Err(RgaaError::AxeCore(format!(
                "axe output must be a violations array or an axe.run() object, got {other}"
            ))),
        }
    }

    /// Un cas qu'axe n'a pas tranché n'est pas une conformité : le critère passe en
    /// `NeedsReview` et porte la raison. Une violation prouvée l'emporte — on ne dégrade
    /// jamais un `Fail` en revue. Un critère à couverture partielle, absent des résultats
    /// tant qu'aucune règle n'a tiré, est créé ici : l'indécision d'axe est elle aussi une
    /// preuve à montrer à l'auditeur.
    fn apply_incomplete(
        results: &mut IndexMap<String, CriterionResult>,
        mapping: &IndexMap<String, CriterionMechanism>,
        incomplete: &[AxeIncomplete],
    ) {
        for item in incomplete {
            for (rgaa_id, mechanism) in mapping {
                if !mechanism.rules.iter().any(|rule| rule == &item.id) {
                    continue;
                }
                let result = results
                    .entry(rgaa_id.clone())
                    .or_insert_with(|| CriterionResult {
                        criterion_id: rgaa_id.clone(),
                        title: String::new(),
                        classification: Classification::Deterministe,
                        status: CriterionStatus::NeedsReview,
                        violations: vec![],
                        confidence: None,
                        raw_confidence: None,
                        justification: None,
                        source: "axe-core".to_string(),
                        citations: vec![],
                        considered_sources: vec![],
                        tests: vec![],
                        automated_verdict: None,
                        verdict_basis: Vec::new(),
                        evidence: Vec::new(),
                        confidence_calibration_version: None,
                        review_required: false,
                        review_reason: None,
                        verified_status: None,
                        review_events: Vec::new(),
                    });
                if result.status == CriterionStatus::Fail {
                    continue;
                }
                result.status = CriterionStatus::NeedsReview;
                result.review_required = true;
                let reason = format!("{} ({})", item.id, item.description);
                result.review_reason = Some(match result.review_reason.take() {
                    Some(previous) if previous.contains(&item.id) => previous,
                    Some(previous) => format!("{previous} ; {reason}"),
                    None => format!("axe n'a pas pu trancher : {reason}"),
                });
            }
        }
    }

    /// Built once per process and shared read-only — this table (with its several
    /// hundred string allocations) no longer gets rebuilt on every `map()` call.
    fn rgaa_to_axe_map() -> &'static IndexMap<String, CriterionMechanism> {
        static MAPPING: OnceLock<IndexMap<String, CriterionMechanism>> = OnceLock::new();
        MAPPING.get_or_init(Self::build_rgaa_to_axe_map)
    }

    /// Derived from the single mechanism registry (`mechanisms.toml`), which is the
    /// source of truth for RGAA → axe-core rule assignments.
    ///
    /// Criteria with no axe-native mechanism are simply absent from the registry: they
    /// are never initialised to `Pass`, which no axe rule could ever contradict, and
    /// are left to the pipeline's declared fallback instead (#199, #261).
    fn build_rgaa_to_axe_map() -> IndexMap<String, CriterionMechanism> {
        let registry = MechanismRegistry::builtin();
        let mut m: IndexMap<String, CriterionMechanism> = IndexMap::new();
        // Catalog order (theme, then criterion), not file order, so that the order of
        // results and violations stays what it was before the registry existed.
        for theme in RgaaCatalog::all() {
            for wrapper in &theme.criteria {
                let id = wrapper.criterium.id_for_theme(theme.number);
                let Some(mechanism) = registry.axe_for(&id) else {
                    continue;
                };
                if mechanism.kind != MechanismKind::AxeNative || mechanism.axe_rules.is_empty() {
                    continue;
                }
                m.insert(
                    id,
                    CriterionMechanism {
                        rules: mechanism.axe_rules.clone(),
                        coverage: mechanism.coverage,
                        review_only: mechanism.outcome_cap == Some(Outcome::Review),
                    },
                );
            }
        }
        m
    }
}

/// What axe-core can say about one criterion: the rules mapped to it, whether
/// they decide it completely enough for silence to count as a `Pass`, and the
/// verdict ceiling (`outcome_cap`) that caps how severe a violation may be.
struct CriterionMechanism {
    rules: Vec<String>,
    coverage: AxeCoverage,
    /// Plafond `review` (#279) : une violation produit `NeedsReview`, jamais `Fail`.
    review_only: bool,
}

#[derive(serde::Deserialize)]
struct AxeViolation {
    id: String,
    impact: String,
    description: String,
    nodes: Vec<serde_json::Value>,
}

/// Une entrée `incomplete` d'axe — « je n'ai pas pu trancher ».
///
/// Distincte d'[`AxeViolation`] à dessein. Une violation est un manquement prouvé : elle
/// porte un `impact` et les nœuds sur lesquels elle l'est. Une entrée `incomplete` n'en
/// porte pas forcément : axe-core y range aussi une règle qui a LEVÉ une exception, avec
/// `impact: null` et `nodes: []`. Lui imposer la forme d'une violation faisait échouer
/// toute la page sur cette seule règle, alors que ce que le mapper en tire — l'identifiant
/// et la description, pour nommer la règle dans la raison de revue — est toujours présent.
/// Les champs qu'on ne lit pas (`impact`, `nodes`) sont ignorés, pas exigés.
#[derive(serde::Deserialize)]
struct AxeIncomplete {
    id: String,
    description: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The axe-core rule catalogue (tags included), as regenerated by `rgaa-data` from
    /// axe-core's documentation — newer than the injected build.
    const AXE_RULES_JSON: &str = include_str!("../../rgaa-core/data/rgaa-4.1.2/axe_rules.json");

    /// Rule ids of the axe-core build the audit injects (4.9.1). A rule outside this
    /// list never fires, whatever `axe_rules.json` says (#261).
    const AXE_RULES_INJECTED_JSON: &str =
        include_str!("../../rgaa-core/data/rgaa-4.1.2/axe_rules_injected.json");

    fn real_axe_rule_ids() -> std::collections::HashSet<String> {
        #[derive(serde::Deserialize)]
        struct Injected {
            rules: Vec<String>,
        }
        let injected: Injected = serde_json::from_str(AXE_RULES_INJECTED_JSON)
            .expect("axe_rules_injected.json must parse");
        injected.rules.into_iter().collect()
    }

    /// A rule name axe-core never emits can never turn a criterion into a Fail, so a
    /// criterion mapped only to such names is initialized Pass and stays Pass whatever
    /// the page contains. See #199.
    #[test]
    fn every_mapped_rule_name_is_a_real_axe_rule_id() {
        let real = real_axe_rule_ids();
        let mut fictional: Vec<(&str, &str)> = Vec::new();
        for (criterion_id, mechanism) in AxeMapper::rgaa_to_axe_map() {
            for rule in &mechanism.rules {
                if !real.contains(rule) {
                    fictional.push((criterion_id.as_str(), rule.as_str()));
                }
            }
        }
        assert!(
            fictional.is_empty(),
            "{} mapped rule names are not axe-core rule ids: {:?}",
            fictional.len(),
            fictional
        );
    }

    /// 12.9 (keyboard trap) has no axe-core rule at all. 10.4, 13.8, 13.1, 7.1 and
    /// 11.13 gained real rules in #201 but only partial coverage — `meta-refresh`
    /// finding nothing says nothing about the other fourteen tests of 13.1. Neither
    /// kind may be reported as a deterministic Pass on axe's silence.
    #[test]
    fn criterion_without_a_real_axe_rule_is_absent_from_the_results() {
        let results = AxeMapper::map("[]").unwrap();
        for criterion_id in ["12.9", "10.4", "13.8", "13.1", "7.1", "11.13"] {
            assert!(
                !results.contains_key(criterion_id),
                "criterion {criterion_id} cannot be passed by axe, yet the mapper emitted {:?}",
                results.get(criterion_id).map(|r| &r.status)
            );
        }
    }

    #[test]
    fn empty_json_initializes_all_mapped_criteria_as_pass() {
        let result = AxeMapper::map("[]").unwrap();
        // 6 of the 43 criteria carrying axe rules: only those whose rules decide every
        // test of the criterion may be asserted Pass by axe's silence (#199, #201).
        assert_eq!(result.len(), COMPLETE_COVERAGE_CRITERIA.len());
        for (id, r) in &result {
            assert_eq!(
                r.status,
                CriterionStatus::Pass,
                "criterion {id} should be Pass"
            );
        }
    }

    #[test]
    fn invalid_json_returns_error() {
        let err = AxeMapper::map("not json").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("Failed to parse axe violations JSON"));
    }

    #[test]
    fn mapped_violation_sets_status_to_fail() {
        let axe_json = r#"[
            {
                "id": "color-contrast",
                "impact": "serious",
                "description": "Elements must have sufficient color contrast",
                "nodes": [{"html": "<p>Low contrast</p>"}]
            }
        ]"#;
        let results = AxeMapper::map(axe_json).unwrap();
        // color-contrast maps to 3.3
        let r = results.get("3.3").expect("3.3 should be present");
        assert_eq!(r.status, CriterionStatus::Fail);
        assert!(!r.violations.is_empty());
    }

    #[test]
    fn axe_targets_preserve_nodes_and_skip_ambiguous_selectors() {
        let results = AxeMapper::map(
            r#"[{"id":"image-alt","impact":"critical","description":"Missing alt","nodes":[
                {"html":"<img>","target":["header img:nth-child(1)"]},
                {"html":"<img>","target":["img:nth-child(2)","img:nth-child(3)"]}
            ]}]"#,
        )
        .unwrap();
        let targets = &results.get("1.1").unwrap().violations[0].targets;
        assert_eq!(targets.len(), 2);
        assert_eq!(
            targets[0].as_ref().map(|target| target.selector.as_str()),
            Some("header img:nth-child(1)")
        );
        assert!(targets[1].is_none());
    }

    #[test]
    fn unmapped_axe_rule_does_not_corrupt_results() {
        let axe_json = r#"[
            {
                "id": "unknown-rule-xyz",
                "impact": "minor",
                "description": "Unknown rule",
                "nodes": []
            }
        ]"#;
        let results = AxeMapper::map(axe_json).unwrap();
        // Should not create any entries for unmapped rules
        assert!(results.is_empty() || results.values().all(|r| r.status == CriterionStatus::Pass));
    }

    #[test]
    fn multiple_violations_same_criterion_merge() {
        let axe_json = r#"[
            {
                "id": "color-contrast",
                "impact": "serious",
                "description": "First",
                "nodes": [{"html": "<p>A</p>"}]
            },
            {
                "id": "color-contrast",
                "impact": "critical",
                "description": "Second",
                "nodes": [{"html": "<p>B</p>"}]
            }
        ]"#;
        let results = AxeMapper::map(axe_json).unwrap();
        let r = results.get("3.3").expect("3.3 should be present");
        assert_eq!(r.status, CriterionStatus::Fail);
        // Both violations should be present
        assert_eq!(r.violations.len(), 2);
    }

    #[test]
    fn all_mapped_criteria_initialized_as_pass() {
        let axe_json = "[]";
        let results = AxeMapper::map(axe_json).unwrap();
        // Only complete-coverage criteria (#199, #201).
        assert_eq!(results.len(), COMPLETE_COVERAGE_CRITERIA.len());
        for (id, r) in &results {
            assert_eq!(
                r.status,
                CriterionStatus::Pass,
                "criterion {id} should be Pass"
            );
        }
    }

    #[test]
    fn output_is_indexmap_insertion_ordered() {
        let axe_json = r#"[
            {
                "id": "color-contrast",
                "impact": "serious",
                "description": "test",
                "nodes": []
            }
        ]"#;
        let results = AxeMapper::map(axe_json).unwrap();
        let keys: Vec<_> = results.keys().cloned().collect();
        // First key is the first criterion initialised to Pass, in catalog order — 2.1 now
        // that 1.1 is partial (#366) and appears only once a rule has fired — not random.
        assert_eq!(keys[0], "2.1");
    }

    // ---------------------------------------------------------------- #201

    /// Criteria whose mapped axe rules decide every one of their tests, so axe's
    /// silence is evidence and a criterion-level `Pass` is justified. Listed rather
    /// than derived so that moving a criterion between the two regimes is a visible,
    /// reviewed change and not a side effect of editing `mechanisms.toml`.
    const COMPLETE_COVERAGE_CRITERIA: &[&str] = &["2.1", "4.3", "6.2", "8.3", "8.5", "11.1"];

    /// Criteria whose mapped rules catch real violations but cannot establish
    /// conformance: axe may fail them, never pass them.
    ///
    /// 1.1 y est depuis #366 : huit tests, dont 1.1.4, 1.1.7 (`<embed>`) et 1.1.8
    /// (`<canvas>`) qu'aucune règle axe ne décide. Un `Pass` sur le silence d'axe y était
    /// fabriqué (`criterion_1_1_coverage`).
    ///
    /// 9.3 (`list`/`listitem`/`definition-list`/`dlitem`) valide la structure d'une liste
    /// déjà balisée, jamais une information regroupée visuellement sans balise de liste —
    /// exactement ce que 9.3.1/9.3.2/9.3.3 demandent. Un `Pass` sur le silence d'axe y
    /// était fabriqué (`criterion_9_3_coverage`).
    ///
    /// 12.7 (`bypass`/`skip-link`) n'examine jamais qu'une seule page, et 12.7.2 porte sur
    /// la cohérence du lien d'évitement à travers tout un ensemble de pages. Un `Pass` sur
    /// le silence (ou même la réussite) d'une seule page y était fabriqué
    /// (`criterion_12_7_coverage`).
    ///
    /// 3.2 (`color-contrast`) pour deux raisons : 3.2.5 porte sur un mécanisme d'affichage
    /// de contraste qu'axe n'active jamais, et `color-contrast` ne se déclenche carrément
    /// jamais via ce pipeline (#371, défaut d'infrastructure du navigateur). Un `Pass`
    /// était fabriqué dans les deux cas (`criterion_3_2_coverage`).
    ///
    /// 10.6 (`link-in-text-block`) souffre du même défaut (#371), sous une forme plus
    /// trompeuse : au lieu de se classer `inapplicable`, elle rend un faux `passes` sur une
    /// violation flagrante — confirmé contre un vrai Chrome sur la même page
    /// (`criterion_10_6_coverage`).
    ///
    /// 10.8 (`aria-hidden-focus`, `hidden-content`) ne décide qu'une contradiction
    /// structurelle précise ; `hidden-content` elle-même est taguée `experimental` et
    /// `review-item` côté axe, sans aucun tag RGAAv4 — elle ne tranche jamais une
    /// conformité. 10.8.1 pose un jugement d'intention qu'aucune des deux ne lit dans le
    /// DOM statique (`criterion_10_8_coverage`).
    ///
    /// 5.7 (`td-headers-attr`, `th-has-data-cells`, `td-has-header`) ne vérifie jamais la
    /// cohérence entre la valeur de `scope` (ou le rôle rowheader/columnheader) et
    /// l'orientation réelle du `<th>` — une limite réelle d'axe-core, confirmée contre un
    /// vrai Chrome, pas seulement contre ce pipeline. Seul 5.7.4 a un appui partiel
    /// (`criterion_5_7_coverage`).
    const PARTIAL_COVERAGE_CRITERIA: &[&str] = &[
        "1.1", "1.2", "3.2", "3.3", "4.10", "5.4", "5.6", "5.7", "6.1", "7.1", "7.3", "8.2", "8.4",
        "8.8", "9.1", "9.3", "10.4", "10.6", "10.8", "10.11", "10.12", "11.2", "11.9", "11.13",
        "12.1", "12.4", "12.6", "12.7", "12.8", "13.1", "13.8", "13.9",
    ];

    /// RGAAv4-tagged axe rules deliberately left unmapped, each with the reason.
    /// #201 assigned all 67. The list exists so that an axe-core upgrade introducing a
    /// new RGAAv4 rule forces an explicit decision instead of silently discarding it.
    const DELIBERATELY_UNMAPPED: &[(&str, &str)] = &[(
        "aria-tab-name",
        "absente d'axe-core 4.9.1, la version injectée : elle ne tire jamais. Retirée de \
         7.1 par #261 ; à remettre avec la montée de version d'axe.",
    )];

    /// `axe.run()` is called with no `runOnly` filter, so every RGAAv4-tagged rule is
    /// already computed on every page. A rule that is neither mapped nor explicitly
    /// excluded is coverage being computed and thrown away (#201 AC1).
    #[test]
    fn every_rgaav4_tagged_axe_rule_is_mapped_or_explicitly_excluded() {
        #[derive(serde::Deserialize)]
        struct Rule {
            id: String,
            #[serde(default)]
            tags: Vec<String>,
        }
        let rules: Vec<Rule> =
            serde_json::from_str(AXE_RULES_JSON).expect("axe_rules.json must parse");

        let mapped: std::collections::HashSet<&str> = AxeMapper::rgaa_to_axe_map()
            .values()
            .flat_map(|m| m.rules.iter().map(String::as_str))
            .collect();
        let excluded: std::collections::HashSet<&str> =
            DELIBERATELY_UNMAPPED.iter().map(|(id, _)| *id).collect();

        let discarded: Vec<&str> = rules
            .iter()
            .filter(|r| r.tags.iter().any(|t| t == "RGAAv4"))
            .map(|r| r.id.as_str())
            .filter(|id| !mapped.contains(id) && !excluded.contains(id))
            .collect();

        assert!(
            discarded.is_empty(),
            "{} RGAAv4-tagged axe rules are computed on every page and discarded: {:?}. \
             Map them to a criterion, or add them to DELIBERATELY_UNMAPPED with a reason.",
            discarded.len(),
            discarded
        );
    }

    /// Every rule #201 mapped, against the criterion it was mapped to. A synthetic
    /// violation carrying the rule id must fail that criterion (#201 AC2) — this is
    /// what proves the rule is wired, not merely written down in the data file.
    const NEWLY_MAPPED: &[(&str, &str)] = &[
        ("aria-roles", "7.1"),
        ("aria-valid-attr", "7.1"),
        ("aria-valid-attr-value", "7.1"),
        ("aria-allowed-attr", "7.1"),
        ("aria-required-attr", "7.1"),
        ("aria-required-children", "7.1"),
        ("aria-required-parent", "7.1"),
        ("aria-prohibited-attr", "7.1"),
        ("aria-conditional-attr", "7.1"),
        ("aria-deprecated-role", "7.1"),
        ("aria-hidden-body", "7.1"),
        ("nested-interactive", "7.1"),
        ("aria-command-name", "7.1"),
        ("aria-meter-name", "7.1"),
        ("aria-progressbar-name", "7.1"),
        ("frame-title", "2.1"),
        ("frame-title-unique", "2.1"),
        ("frame-focusable-content", "2.1"),
        ("autocomplete-valid", "11.13"),
        ("button-name", "11.9"),
        ("input-button-name", "11.9"),
        ("select-name", "11.1"),
        ("aria-input-field-name", "11.1"),
        ("aria-toggle-field-name", "11.1"),
        ("form-field-multiple-labels", "11.1"),
        ("label-content-name-mismatch", "11.2"),
        ("scrollable-region-focusable", "7.3"),
        ("server-side-image-map", "7.3"),
        ("blink", "13.8"),
        ("marquee", "13.8"),
        ("meta-refresh", "13.1"),
        ("css-orientation-lock", "13.9"),
        ("meta-viewport", "10.4"),
        ("meta-viewport", "10.11"),
        ("no-autoplay-audio", "4.10"),
        ("valid-lang", "8.8"),
        ("html-xml-lang-mismatch", "8.4"),
        ("duplicate-id-aria", "8.2"),
        ("p-as-heading", "9.1"),
        ("definition-list", "9.3"),
        ("dlitem", "9.3"),
        ("table-fake-caption", "5.4"),
        ("table-duplicate-name", "5.4"),
        ("td-has-header", "5.7"),
        ("area-alt", "1.1"),
        ("object-alt", "1.1"),
        ("role-img-alt", "1.1"),
        ("svg-img-alt", "1.1"),
    ];

    /// Prérequis bloquant 1 de `human-criteria-automation.md` : `axe.run()` résout un
    /// objet qui porte aussi `incomplete` — les cas qu'axe n'a pas pu trancher. Jusqu'ici
    /// seul `violations` était transmis, donc un critère à couverture complète ressortait
    /// `Pass` alors qu'axe disait « je ne sais pas ». C'est un `Pass` fabriqué, le défaut
    /// de #199 sous une autre forme.
    #[test]
    fn an_incomplete_rule_turns_a_complete_coverage_pass_into_needs_review() {
        let axe_json = r#"{"violations":[],"incomplete":[{"id":"area-alt","impact":"serious",
            "description":"synthetic incomplete","nodes":[{"html":"<area/>"}]}]}"#;
        let results = AxeMapper::map(axe_json).expect("l'objet complet d'axe doit être accepté");
        let result = results
            .get("1.1")
            .expect("area-alt doit produire un résultat pour 1.1");
        assert_eq!(
            result.status,
            CriterionStatus::NeedsReview,
            "un cas qu'axe n'a pas tranché ne peut pas rester un Pass"
        );
        assert!(
            result.review_required,
            "le critère doit être marqué comme exigeant une revue"
        );
        assert!(
            result
                .review_reason
                .as_deref()
                .is_some_and(|reason| reason.contains("area-alt")),
            "la raison de revue doit nommer la règle, obtenu {:?}",
            result.review_reason
        );
    }

    /// axe-core range dans `incomplete` une règle qui a LEVÉ une exception, avec `nodes: []`.
    /// Le mapper n'a besoin que de l'identifiant et de la description : une telle règle doit
    /// donc passer le critère en revue en la nommant, comme n'importe quel cas indécis —
    /// la jeter laisserait le critère à `Pass` sur le silence d'une règle qui n'a jamais tourné.
    #[test]
    fn an_incomplete_rule_that_could_not_run_still_needs_review() {
        let axe_json = r#"{"violations":[],"incomplete":[{"id":"area-alt","impact":null,
            "description":"An error occured while running this rule","nodes":[]}]}"#;
        let results = AxeMapper::map(axe_json).expect("une règle sans nœud doit être acceptée");
        let result = results
            .get("1.1")
            .expect("area-alt doit produire un résultat pour 1.1");
        assert_eq!(
            result.status,
            CriterionStatus::NeedsReview,
            "une règle qui n'a pas pu tourner ne peut pas laisser le critère à Pass"
        );
        assert!(
            result
                .review_reason
                .as_deref()
                .is_some_and(|reason| reason.contains("area-alt")
                    && reason.contains("An error occured while running this rule")),
            "la raison doit nommer la règle et dire ce qui s'est passé, obtenu {:?}",
            result.review_reason
        );
    }

    /// Une violation l'emporte sur un cas non tranché : un `Fail` prouvé ne se dégrade pas
    /// en revue parce qu'une autre règle du même critère est restée indécise.
    #[test]
    fn an_incomplete_rule_does_not_downgrade_a_proven_fail() {
        let axe_json = r#"{"violations":[{"id":"image-alt","impact":"critical",
            "description":"synthetic violation","nodes":[{"html":"<img/>"}]}],
            "incomplete":[{"id":"area-alt","impact":"serious",
            "description":"synthetic incomplete","nodes":[{"html":"<area/>"}]}]}"#;
        let results = AxeMapper::map(axe_json).expect("l'objet complet d'axe doit être accepté");
        assert_eq!(
            results.get("1.1").expect("1.1 doit être présent").status,
            CriterionStatus::Fail,
            "un Fail prouvé reste un Fail"
        );
    }

    /// L'ancien format — un tableau de violations nu — reste accepté : fixtures,
    /// instantanés et chemin natif l'émettent encore.
    #[test]
    fn a_bare_violations_array_is_still_accepted() {
        let axe_json = r#"[{"id":"image-alt","impact":"critical","description":"x",
            "nodes":[{"html":"<img/>"}]}]"#;
        let results = AxeMapper::map(axe_json).expect("le tableau nu doit rester accepté");
        assert_eq!(
            results.get("1.1").expect("1.1 doit être présent").status,
            CriterionStatus::Fail
        );
    }

    #[test]
    fn each_newly_mapped_rule_fails_its_intended_criterion() {
        for (rule_id, criterion_id) in NEWLY_MAPPED {
            let axe_json = format!(
                r#"[{{"id":"{rule_id}","impact":"serious","description":"synthetic {rule_id}","nodes":[{{"html":"<x/>"}}]}}]"#
            );
            let results = AxeMapper::map(&axe_json)
                .unwrap_or_else(|e| panic!("mapping {rule_id} must not error: {e}"));
            let result = results.get(*criterion_id).unwrap_or_else(|| {
                panic!("{rule_id} must produce a result for criterion {criterion_id}")
            });
            assert_eq!(
                result.status,
                CriterionStatus::Fail,
                "{rule_id} must fail criterion {criterion_id}"
            );
            assert!(
                result.violations.iter().any(|v| v.rule_id == *rule_id),
                "{criterion_id} must carry {rule_id} as evidence, got {:?}",
                result.violations
            );
        }
    }

    /// Issue #279 : une violation d'une règle d'une entrée plafonnée à `review`
    /// produit `NeedsReview`, jamais `Fail`. Le critère 12.8 est plafonné : `tabindex`
    /// positif est un indice « suspect », pas un échec ferme.
    #[test]
    fn a_violation_on_a_review_capped_mechanism_yields_needs_review_not_fail() {
        // tabindex > 0 sur 12.8 : le critère sort needs_review, pas Fail
        let axe_json = r#"[
            {"id":"tabindex","impact":"serious",
             "description":"Ensure tabindex attribute values are not greater than 0",
             "nodes":[{"html":"<button tabindex='3'>"}]}
        ]"#;
        let results = AxeMapper::map(axe_json).unwrap();
        let r = results
            .get("12.8")
            .expect("12.8 doit être présent avec axe-12-8");
        assert_eq!(
            r.status,
            CriterionStatus::NeedsReview,
            "une violation sur une entrée plafonnée à review donne needs_review, pas Fail"
        );
        assert!(r.review_required, "le critère doit exiger une revue");
        assert!(
            r.review_reason
                .as_deref()
                .is_some_and(|reason| reason.contains("plafond")),
            "la raison de revue doit mentionner le plafond, obtenu {:?}",
            r.review_reason
        );
        let violation = r
            .violations
            .iter()
            .find(|violation| violation.rule_id == "tabindex")
            .expect("12.8 doit porter la violation tabindex comme preuve");
        assert_eq!(violation.impact, "serious");
        assert!(violation.description.contains("tabindex"));
        assert_eq!(violation.nodes_affected, 1);
        assert_eq!(violation.nodes.len(), 1);
        assert_eq!(violation.nodes[0]["html"], "<button tabindex='3'>");
    }

    /// Un mécanisme complet plafonné à `review` existe déjà dans les résultats sous la
    /// forme d'un `Pass` initialisé. Une violation doit y ajouter la justification et la
    /// raison de revue qui manquent au chemin de création d'un mécanisme partiel.
    #[test]
    fn a_complete_result_updated_by_a_capped_violation_gets_review_context() {
        let mut result = AxeMapper::map("[]")
            .expect("axe sans violation doit être accepté")
            .shift_remove("2.1")
            .expect("2.1 doit avoir une couverture axe complète");
        assert_eq!(result.status, CriterionStatus::Pass);
        assert!(result.justification.is_none());

        AxeMapper::apply_capped_review(&mut result, "tabindex");

        assert_eq!(result.status, CriterionStatus::NeedsReview);
        assert!(result.review_required);
        assert!(result
            .justification
            .as_deref()
            .is_some_and(|reason| reason.contains("plafonnée")));
        assert!(result
            .review_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("tabindex")));
    }

    /// Issue #279 : les entrées sans plafond gardent leur comportement exact — une
    /// violation produit toujours `Fail`.
    #[test]
    fn an_uncapped_mechanism_still_fails_on_violation() {
        let axe_json = r#"[
            {"id":"color-contrast","impact":"serious",
             "description":"Elements must have sufficient color contrast",
             "nodes":[{"html":"<p>Low contrast</p>"}]}
        ]"#;
        let results = AxeMapper::map(axe_json).unwrap();
        // 3.2 et 3.3 partagent color-contrast, aucun n'est plafonné
        for criterion_id in ["3.2", "3.3"] {
            let r = results
                .get(criterion_id)
                .unwrap_or_else(|| panic!("{criterion_id} doit être présent"));
            assert_eq!(
                r.status,
                CriterionStatus::Fail,
                "{criterion_id} sans plafond doit Fail sur une violation prouvée"
            );
            assert!(
                !r.violations.is_empty(),
                "{criterion_id} doit porter la violation"
            );
        }
    }

    /// The #201 guard: adding rules to a criterion must not create a criterion-level
    /// `Pass` the rules cannot justify. A partial-coverage criterion appears in the
    /// results only when one of its rules actually fired (#201 AC3).
    #[test]
    fn partial_coverage_criterion_is_never_passed_by_axe_silence() {
        let results = AxeMapper::map("[]").unwrap();
        for criterion_id in PARTIAL_COVERAGE_CRITERIA {
            assert!(
                !results.contains_key(*criterion_id),
                "{criterion_id} has partial axe coverage, yet axe's silence produced {:?}",
                results.get(*criterion_id).map(|r| &r.status)
            );
        }
        for criterion_id in COMPLETE_COVERAGE_CRITERIA {
            let result = results.get(*criterion_id).unwrap_or_else(|| {
                panic!("{criterion_id} has complete axe coverage and must be present")
            });
            assert_eq!(
                result.status,
                CriterionStatus::Pass,
                "{criterion_id} has complete coverage and no violation, so it must Pass"
            );
        }
    }

    /// The two regimes must partition the criteria that carry rules — a criterion in
    /// neither list would mean `mechanisms.toml` gained an entry without anyone
    /// deciding whether axe may pass it.
    #[test]
    fn coverage_lists_account_for_every_criterion_carrying_axe_rules() {
        let mapped: Vec<&str> = AxeMapper::rgaa_to_axe_map()
            .keys()
            .map(String::as_str)
            .collect();
        let declared: std::collections::HashSet<&str> = COMPLETE_COVERAGE_CRITERIA
            .iter()
            .chain(PARTIAL_COVERAGE_CRITERIA.iter())
            .copied()
            .collect();

        let undeclared: Vec<&&str> = mapped
            .iter()
            .filter(|id| !declared.contains(**id))
            .collect();
        assert!(
            undeclared.is_empty(),
            "criteria carry axe rules but declare no coverage regime: {undeclared:?}"
        );
        assert_eq!(
            mapped.len(),
            COMPLETE_COVERAGE_CRITERIA.len() + PARTIAL_COVERAGE_CRITERIA.len(),
            "coverage lists and the mapping disagree on how many criteria carry rules"
        );
    }

    /// 21 criteria gain deterministic evidence in #201, 14 of them from zero.
    #[test]
    fn the_harvest_widened_deterministic_coverage() {
        let mapping = AxeMapper::rgaa_to_axe_map();
        assert_eq!(
            mapping.len(),
            38,
            "43 criteria carried axe rules after #201; the engine plan (#280) removed nine that could not \
             decide their criterion (1.5, 1.6, 10.2, 10.5, 10.9, 11.4, 13.3-13.5) and added document-title \
             to 8.5 and button-name to 11.9, then #263 added 12.8 (tabindex, focus-order-semantics) and avoid-inline-spacing added 10.12 (#252)"
        );
        let rule_refs: usize = mapping.values().map(|m| m.rules.len()).sum();
        assert_eq!(
            rule_refs, 87,
            "expected 87 criterion/rule pairs (button-name and input-button-name now live only \
             under 11.9, no longer also under 11.1; aria-tab-name left 7.1 in #261: absent from \
             the injected axe-core 4.9.1; #263 added tabindex and focus-order-semantics to 12.8, \
             while focus-order-semantics was removed from its former 7.3 attribution)"
        );
    }

    /// #279 : 12.8 est plafonné à `review` — un `tabindex` positif est un indice, pas un échec.
    #[test]
    fn a_review_capped_mechanism_never_fails() {
        let json = r#"[{"id":"tabindex","impact":"serious","description":"d","nodes":[{},{}]}]"#;
        let r = &AxeMapper::map(json).unwrap()["12.8"];
        assert_eq!(r.status, CriterionStatus::NeedsReview);
        assert!(r.review_required);
        assert_eq!(r.violations.len(), 1);
        assert_eq!(r.violations[0].nodes_affected, 2);
        assert!(r.review_reason.as_deref().unwrap().contains("tabindex"));
    }

    #[test]
    fn a_review_capped_mechanism_keeps_every_violation_and_its_nodes() {
        let json = r#"[
            {"id":"tabindex","impact":"serious","description":"positive tabindex",
             "nodes":[{"html":"<button tabindex='3'>"}]},
            {"id":"focus-order-semantics","impact":"minor","description":"focus semantics",
             "nodes":[{"html":"<div role='button'>"}]}
        ]"#;
        let results = AxeMapper::map(json).unwrap();
        let r = &results["12.8"];

        assert_eq!(r.status, CriterionStatus::NeedsReview);
        assert!(r.review_required);
        assert_eq!(r.violations.len(), 2);
        assert!(!results.contains_key("7.3"));

        for (rule_id, html) in [
            ("tabindex", "<button tabindex='3'>"),
            ("focus-order-semantics", "<div role='button'>"),
        ] {
            let violation = r
                .violations
                .iter()
                .find(|violation| violation.rule_id == rule_id)
                .unwrap_or_else(|| panic!("12.8 must retain {rule_id}"));
            assert_eq!(violation.nodes.len(), 1);
            assert_eq!(violation.nodes[0]["html"], html);
        }

        let reason = r.review_reason.as_deref().unwrap();
        assert!(reason.contains("tabindex"));
        assert!(reason.contains("focus-order-semantics"));
    }

    #[test]
    fn a_review_capped_mechanism_is_silent_without_violation() {
        assert!(!AxeMapper::map("[]").unwrap().contains_key("12.8"));
    }
}
