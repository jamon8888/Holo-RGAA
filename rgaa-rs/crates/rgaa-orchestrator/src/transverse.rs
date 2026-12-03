//! Détection et évaluation unique des éléments transverses (ticket #429).
//!
//! Ara porte les éléments répétés (en-tête, menu, pied) sur une page virtuelle
//! `transverses`, évaluée une fois pour tout l'échantillon. Le présent module
//! rejoue ce modèle sur les résultats de l'orchestrateur :
//!
//! 1. la sonde DOM d'Obscura décrit les points de repère `banner`,
//!    `navigation` et `contentinfo` par la structure normalisée de leur sous-arbre ;
//! 2. [`detect_transverse_landmarks`] retient les signatures présentes sur
//!    **plus de 80 %** des pages (le seuil est strict, et il faut au moins deux pages) ;
//! 3. une violation n'est déplacée que si chaque nœud possède un sélecteur
//!    unique, résolu dans un seul landmark répété du même échantillon.
//!
//! La normalisation ignore les attributs volatils (`id`, classes générées,
//! états d'interface) : elle ne retient que les balises, rôles, libellés et
//! textes en minuscules et à espaces réduits. Un contenu dynamique change donc
//! la signature et n'est **pas** déclaré transverse — choix conservateur qui
//! évite de masquer un défaut propre à une page.

use indexmap::IndexMap;
use rgaa_core::{AuditType, CriterionResult, CriterionStatus, PageResult, Violation};
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap, HashSet};

pub use rgaa_core::{TRANSVERSE_PAGE_URL, TRANSVERSE_REFERENCE_SOURCE};

/// Seuil de répétition : strictement plus de 80 % des pages de l'échantillon.
pub const TRANSVERSE_THRESHOLD: f64 = 0.8;
/// Équivalent entier exact du seuil, pour éviter les comparaisons flottantes.
const THRESHOLD_NUMERATOR: usize = 4;
const THRESHOLD_DENOMINATOR: usize = 5;

/// Titre lisible de la page virtuelle dans le rapport.
const TRANSVERSE_TITLE: &str = "Éléments transverses";
/// Raison affichée sur la page virtuelle : une seule décision pour l'échantillon.
const TRANSVERSE_DECISION_REASON: &str =
    "Une seule décision vaut pour toutes les pages de l'échantillon";

/// Un nœud du sous-arbre d'un point de repère, tel que la sonde DOM le décrit.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LandmarkNode {
    pub tag: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub text: String,
}

/// Le sous-arbre normalisé d'un point de repère `banner`, `navigation` ou
/// `contentinfo`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LandmarkSubtree {
    pub kind: String,
    #[serde(default)]
    pub nodes: Vec<LandmarkNode>,
}

/// Forme brute du champ `transverse_landmarks` du contexte Obscura.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PageTransverseContext {
    #[serde(default)]
    pub transverse_landmarks: Vec<LandmarkSubtree>,
    #[serde(default)]
    pub transverse_targets: Vec<TargetLandmarkMatch>,
}

/// Repeated landmarks containing one unique axe target on the extracted page.
#[derive(Debug, Clone, Deserialize)]
pub struct TargetLandmarkMatch {
    pub id: String,
    #[serde(default)]
    pub landmarks: Vec<TransverseSignature>,
}

/// Points de repère observés sur une page de l'échantillon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageLandmarks {
    pub url: String,
    pub landmarks: Vec<LandmarkSubtree>,
    pub target_landmarks: HashMap<String, Vec<TransverseSignature>>,
}

/// Identité d'un bloc répété : son genre de point de repère et le hash de son
/// sous-arbre normalisé.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TransverseSignature {
    pub kind: String,
    pub hash: String,
}

/// Key correlating a target's selector with its transverse membership.
///
/// The string encodes `criterion_index:violation_index:node_index` within one page.
pub(crate) fn target_id(
    criterion_index: usize,
    violation_index: usize,
    node_index: usize,
) -> String {
    format!("{criterion_index}:{violation_index}:{node_index}")
}

impl TransverseSignature {
    #[must_use]
    pub fn new(kind: impl Into<String>, hash: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            hash: hash.into(),
        }
    }
}

/// FNV-1a 64 bits, déterministe et sans dépendance : le hash sert à comparer
/// des sous-arbres entre pages, pas à authentifier du contenu.
fn fnv1a64(input: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Hash d'un sous-arbre normalisé. La forme canonique est
/// `balise\trole\tlibellé\ttexte` par nœud, les nœuds étant joints par `\n`.
#[must_use]
pub fn normalized_subtree_hash(subtree: &LandmarkSubtree) -> String {
    // La sonde fournit déjà des minuscules et des espaces réduits ; la
    // normalisation est répétée ici pour que la signature soit stable même si
    // une sonde plus ancienne renvoie la casse d'origine du DOM.
    let normalize = |value: &str| {
        value
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let canonical = subtree
        .nodes
        .iter()
        .map(|node| {
            format!(
                "{}\t{}\t{}\t{}",
                normalize(&node.tag),
                normalize(&node.role),
                normalize(&node.label),
                normalize(&node.text)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!("fnv1a64:{:016x}", fnv1a64(&canonical))
}

fn is_transverse_kind(kind: &str) -> bool {
    matches!(kind, "banner" | "navigation" | "contentinfo")
}

fn above_threshold(count: usize, total: usize) -> bool {
    count * THRESHOLD_DENOMINATOR > total * THRESHOLD_NUMERATOR
}

/// Signatures présentes sur plus de 80 % des pages, dans l'ordre où elles ont
/// été vues pour la première fois (ordre déterministe, indépendant de HashMap).
#[must_use]
pub fn detect_transverse_landmarks(pages: &[PageLandmarks]) -> Vec<TransverseSignature> {
    if pages.len() < 2 {
        return Vec::new();
    }

    // Un même bloc présent deux fois sur une page ne compte qu'une fois pour
    // cette page : c'est la couverture de l'échantillon qui est mesurée.
    let mut counts: IndexMap<TransverseSignature, usize> = IndexMap::new();
    for page in pages {
        let on_this_page: BTreeSet<TransverseSignature> = page
            .landmarks
            .iter()
            .filter(|landmark| is_transverse_kind(&landmark.kind))
            .map(|landmark| {
                TransverseSignature::new(landmark.kind.as_str(), normalized_subtree_hash(landmark))
            })
            .collect();
        for signature in on_this_page {
            *counts.entry(signature).or_insert(0) += 1;
        }
    }

    counts
        .into_iter()
        .filter(|(_, count)| above_threshold(*count, pages.len()))
        .map(|(signature, _)| signature)
        .collect()
}

/// Page virtuelle portant, pour un critère donné, l'unique finding transverse.
///
/// Ne modifie pas l'échantillon : l'appelant décide ensuite quand l'ajouter.
#[must_use]
pub fn transverse_page_from(pages: &[PageResult], criterion_id: &str) -> Option<PageResult> {
    let mut source = pages
        .iter()
        .flat_map(|page| page.criteria.iter())
        .find(|criterion| {
            criterion.criterion_id == criterion_id && !criterion.violations.is_empty()
        })?
        .clone();
    source.violations.truncate(1);
    source.review_required = true;
    source.review_reason = Some(TRANSVERSE_DECISION_REASON.to_string());
    source.verified_status = None;
    source.review_events.clear();

    Some(PageResult {
        url: TRANSVERSE_PAGE_URL.to_string(),
        title: Some(TRANSVERSE_TITLE.to_string()),
        compliance_rate: rgaa_report::compliance_rate(std::slice::from_ref(&source)),
        criteria: vec![source],
        crawl_depth: 0,
    })
}

/// Déplace uniquement les violations dont tous les nœuds pointent vers un unique
/// landmark répété, et conserve les preuves originales avec leur URL source.
pub fn apply_transverse_pages(
    pages: &mut Vec<PageResult>,
    signatures: &[TransverseSignature],
    page_landmarks: &[PageLandmarks],
    audit_type: AuditType,
) {
    let repeated: HashSet<_> = signatures.iter().cloned().collect();
    if repeated.is_empty() {
        return;
    }
    let observations: HashMap<_, _> = page_landmarks
        .iter()
        .map(|page| (page.url.as_str(), &page.target_landmarks))
        .collect();
    let mut transverse_criteria: IndexMap<String, CriterionResult> = IndexMap::new();

    for page in pages
        .iter_mut()
        .filter(|page| page.url != TRANSVERSE_PAGE_URL)
    {
        let page_url = page.url.clone();
        let Some(targets) = observations.get(page_url.as_str()).copied() else {
            continue;
        };
        for (criterion_index, criterion) in page.criteria.iter_mut().enumerate() {
            if !audit_type.contains(&criterion.criterion_id) {
                continue;
            }
            let mut moved_any = false;
            let original = std::mem::take(&mut criterion.violations);
            for (violation_index, violation) in original.into_iter().enumerate() {
                let (moved, local) = split_transverse_violation(
                    &violation,
                    criterion_index,
                    violation_index,
                    targets,
                    &repeated,
                    &page_url,
                );
                if let Some(local) = local {
                    criterion.violations.push(local);
                }
                let Some(moved) = moved else { continue };
                moved_any = true;
                let transverse = transverse_criteria
                    .entry(criterion.criterion_id.clone())
                    .or_insert_with(|| {
                        let mut result = criterion.clone();
                        result.violations.clear();
                        result.review_required = true;
                        result.review_reason = Some(TRANSVERSE_DECISION_REASON.to_string());
                        result.verified_status = None;
                        result.review_events.clear();
                        result
                    });
                // One transverse finding keeps every page's selectors and evidence.
                merge_violation(&mut transverse.violations, moved);
            }
            if criterion.violations.is_empty() && moved_any {
                criterion.status = CriterionStatus::NeedsReview;
                criterion.automated_verdict = None;
                criterion.verdict_basis.clear();
                criterion.source = TRANSVERSE_REFERENCE_SOURCE.to_string();
                criterion.justification = Some(TRANSVERSE_DECISION_REASON.to_string());
                criterion.review_required = false;
                criterion.review_reason = None;
                criterion.verified_status = None;
                criterion.review_events.clear();
            }
        }
        page.compliance_rate = rgaa_report::compliance_rate(&page.criteria);
    }

    if transverse_criteria.is_empty() {
        return;
    }
    let mut transverse_page = PageResult {
        url: TRANSVERSE_PAGE_URL.to_string(),
        title: Some(TRANSVERSE_TITLE.to_string()),
        compliance_rate: 0.0,
        criteria: transverse_criteria.into_values().collect(),
        crawl_depth: 0,
    };
    transverse_page.compliance_rate = rgaa_report::compliance_rate(&transverse_page.criteria);
    if let Some(existing) = pages
        .iter_mut()
        .find(|page| page.url == TRANSVERSE_PAGE_URL)
    {
        for criterion in transverse_page.criteria {
            if let Some(previous) = existing
                .criteria
                .iter_mut()
                .find(|candidate| candidate.criterion_id == criterion.criterion_id)
            {
                for violation in criterion.violations {
                    merge_violation(&mut previous.violations, violation);
                }
            } else {
                existing.criteria.push(criterion);
            }
        }
        existing.compliance_rate = rgaa_report::compliance_rate(&existing.criteria);
    } else {
        pages.push(transverse_page);
    }
}

fn split_transverse_violation(
    violation: &Violation,
    criterion_index: usize,
    violation_index: usize,
    observed: &HashMap<String, Vec<TransverseSignature>>,
    repeated: &HashSet<TransverseSignature>,
    page_url: &str,
) -> (Option<Violation>, Option<Violation>) {
    if violation.targets.len() != violation.nodes_affected
        || violation.targets.is_empty()
        || (!violation.nodes.is_empty() && violation.nodes.len() != violation.targets.len())
    {
        return (None, Some(violation.clone()));
    }

    let mut moved = violation.clone();
    moved.nodes_affected = 0;
    moved.nodes.clear();
    moved.targets.clear();
    let mut local = violation.clone();
    local.nodes_affected = 0;
    local.nodes.clear();
    local.targets.clear();
    for (node_index, target) in violation.targets.iter().enumerate() {
        let is_transverse = target.as_ref().is_some_and(|target| {
            target.page_url.is_none()
                && observed
                    .get(&target_id(criterion_index, violation_index, node_index))
                    .is_some_and(|memberships| {
                        memberships
                            .iter()
                            .filter(|signature| repeated.contains(*signature))
                            .count()
                            == 1
                    })
        });
        if is_transverse {
            let mut target = target.clone().expect("checked above");
            target.page_url = Some(page_url.to_owned());
            moved.targets.push(Some(target));
            if !violation.nodes.is_empty() {
                moved.nodes.push(violation.nodes[node_index].clone());
            }
            moved.nodes_affected += 1;
        } else {
            local.targets.push(target.clone());
            if !violation.nodes.is_empty() {
                local.nodes.push(violation.nodes[node_index].clone());
            }
            local.nodes_affected += 1;
        }
    }
    (
        (moved.nodes_affected > 0).then_some(moved),
        (local.nodes_affected > 0).then_some(local),
    )
}

fn merge_violation(violations: &mut Vec<Violation>, mut incoming: Violation) {
    if let Some(existing) = violations.iter_mut().find(|candidate| {
        candidate.rule_id == incoming.rule_id
            && candidate.impact == incoming.impact
            && candidate.description == incoming.description
    }) {
        existing.nodes_affected += incoming.nodes_affected;
        existing.nodes.append(&mut incoming.nodes);
        existing.targets.append(&mut incoming.targets);
    } else {
        violations.push(incoming);
    }
}
