//! TDD for ticket #429 — éléments transverses évalués une fois pour l'échantillon.
//!
//! The expected hashes below were computed independently with a reference
//! FNV-1a 64 implementation in Python, not from the Rust code under test.
//! The status expectations come from Ara's documented rule ("NC if NC on one
//! page, C if C or NA everywhere with at least one C"), not from the code.

use rgaa_core::{AuditType, CriterionStatus};
use rgaa_core::{Classification, CriterionResult, PageResult, Violation, ViolationTarget};
use rgaa_orchestrator::assemble_site_audit;
use rgaa_orchestrator::transverse::{
    apply_transverse_pages, detect_transverse_landmarks, normalized_subtree_hash,
    transverse_page_from, LandmarkNode, LandmarkSubtree, PageLandmarks, TransverseSignature,
    TRANSVERSE_PAGE_URL, TRANSVERSE_THRESHOLD,
};

fn node(tag: &str, role: &str, label: &str, text: &str) -> LandmarkNode {
    LandmarkNode {
        tag: tag.into(),
        role: role.into(),
        label: label.into(),
        text: text.into(),
    }
}

fn banner() -> LandmarkSubtree {
    LandmarkSubtree {
        kind: "banner".into(),
        nodes: vec![
            node("header", "banner", "", ""),
            node("a", "", "", "accueil"),
            node("a", "", "", "contact"),
        ],
    }
}

fn navigation(last: &str) -> LandmarkSubtree {
    LandmarkSubtree {
        kind: "navigation".into(),
        nodes: vec![
            node("nav", "navigation", "menu principal", ""),
            node("ul", "", "", ""),
            node("li", "", "", last),
        ],
    }
}

fn footer() -> LandmarkSubtree {
    LandmarkSubtree {
        kind: "contentinfo".into(),
        nodes: vec![
            node("footer", "contentinfo", "", ""),
            node("p", "", "", "mentions légales"),
        ],
    }
}

fn sample_pages(count: usize, last_nav_items: &[&str]) -> Vec<PageLandmarks> {
    (0..count)
        .map(|index| PageLandmarks {
            url: format!("https://example.test/page-{index}"),
            landmarks: vec![
                banner(),
                navigation(last_nav_items[index % last_nav_items.len()]),
                footer(),
            ],
            target_landmarks: Default::default(),
        })
        .collect()
}

#[test]
fn normalized_hash_matches_an_independent_fnv1a_reference() {
    assert_eq!(
        normalized_subtree_hash(&banner()),
        "fnv1a64:0affa16b380d5a8d"
    );
    assert_eq!(
        normalized_subtree_hash(&navigation("accueil")),
        "fnv1a64:53305c5e9a4f308e"
    );
    assert_eq!(
        normalized_subtree_hash(&footer()),
        "fnv1a64:34d835ee80dcff8c"
    );
    // A different text node must change the hash: the signature is not just a
    // landmark-kind label that would collide on every site.
    assert_ne!(
        normalized_subtree_hash(&navigation("accueil")),
        normalized_subtree_hash(&navigation("contact"))
    );
}

#[test]
fn threshold_is_strictly_greater_than_eighty_percent() {
    assert!((TRANSVERSE_THRESHOLD - 0.8).abs() < f64::EPSILON);
    // 4/5 = exactly 80 % is NOT "more than 80 %": the fifth page has a
    // different header, menu and footer, so no signature is repeated enough.
    let mut pages = sample_pages(5, &["accueil"]);
    pages[4] = PageLandmarks {
        url: "https://example.test/page-4".into(),
        landmarks: vec![
            LandmarkSubtree {
                kind: "banner".into(),
                nodes: vec![node("header", "banner", "", "unique")],
            },
            navigation("unique"),
            footer_with_text("unique"),
        ],
        target_landmarks: Default::default(),
    };
    assert!(detect_transverse_landmarks(&pages).is_empty());
    // 5/6 ≈ 83 % is.
    let found = detect_transverse_landmarks(&sample_pages(6, &["accueil"]));
    assert_eq!(found.len(), 3);
}

#[test]
fn detection_keeps_only_repeated_landmarks_in_first_seen_order() {
    let mut pages = sample_pages(6, &["accueil"]);
    // A footer that changes on each page must not be treated as transverse,
    // while the stable banner and navigation are.
    for (index, page) in pages.iter_mut().enumerate() {
        page.landmarks[2] = footer_with_text(&format!("page {index}"));
    }
    let found = detect_transverse_landmarks(&pages);
    assert_eq!(
        found,
        vec![
            TransverseSignature::new("banner", normalized_subtree_hash(&banner())),
            TransverseSignature::new(
                "navigation",
                normalized_subtree_hash(&navigation("accueil"))
            ),
        ]
    );
}

#[test]
fn detection_requires_at_least_two_pages_and_known_landmarks() {
    assert!(detect_transverse_landmarks(&sample_pages(1, &["accueil"])).is_empty());
    let pages = vec![PageLandmarks {
        url: "https://example.test/a".into(),
        landmarks: vec![LandmarkSubtree {
            kind: "complementary".into(),
            nodes: vec![node("aside", "complementary", "", "")],
        }],
        target_landmarks: Default::default(),
    }];
    assert!(detect_transverse_landmarks(&pages).is_empty());
}

fn footer_with_text(text: &str) -> LandmarkSubtree {
    LandmarkSubtree {
        kind: "contentinfo".into(),
        nodes: vec![
            node("footer", "contentinfo", "", ""),
            node("p", "", "", text),
        ],
    }
}

fn page_with_fail(url: &str, rule: &str) -> PageResult {
    PageResult {
        url: url.into(),
        title: Some("Page".into()),
        criteria: vec![CriterionResult {
            criterion_id: "1.1".into(),
            title: "Images".into(),
            classification: Classification::Deterministe,
            status: CriterionStatus::Fail,
            violations: vec![Violation {
                rule_id: rule.into(),
                impact: "critical".into(),
                description: "Missing alt".into(),
                nodes_affected: 1,
                nodes: Vec::new(),
                targets: Vec::new(),
            }],
            confidence: None,
            raw_confidence: None,
            justification: Some("axe".into()),
            source: "axe-core".into(),
            citations: vec![],
            considered_sources: vec![],
            tests: vec![],
            automated_verdict: Some(rgaa_core::AutomatedVerdict::Fail),
            verdict_basis: vec![rgaa_core::VerdictBasis::Axe],
            evidence: vec![],
            confidence_calibration_version: None,
            review_required: false,
            review_reason: None,
            verified_status: None,
            review_events: vec![],
        }],
        compliance_rate: 0.0,
        crawl_depth: 0,
    }
}

#[test]
fn repeated_header_finding_is_moved_once_and_pages_become_review_references() {
    let mut pages = vec![
        page_with_fail("https://example.test/a", "image-alt"),
        page_with_fail("https://example.test/b", "image-alt"),
        page_with_fail("https://example.test/c", "image-alt"),
    ];
    let mut landmarks = sample_pages(3, &["accueil"]);
    let header = TransverseSignature::new("banner", normalized_subtree_hash(&banner()));
    for (page, observed) in pages.iter_mut().zip(&mut landmarks) {
        observed.url = page.url.clone();
        let page_suffix = page.url.rsplit('/').next().unwrap();
        page.criteria[0].violations[0].targets = vec![Some(ViolationTarget {
            page_url: None,
            selector: format!("header img.{page_suffix}"),
        })];
        observed
            .target_landmarks
            .insert("0:0:0".into(), vec![header.clone()]);
    }
    let signatures = detect_transverse_landmarks(&landmarks);
    assert_eq!(signatures.len(), 3);

    apply_transverse_pages(&mut pages, &signatures, &landmarks, AuditType::Complet);
    apply_transverse_pages(&mut pages, &signatures, &landmarks, AuditType::Complet);

    assert_eq!(pages.len(), 4);
    let transverse = pages
        .iter()
        .find(|page| page.url == TRANSVERSE_PAGE_URL)
        .unwrap();
    assert_eq!(transverse.criteria.len(), 1);
    assert!(transverse.criteria[0].review_required);
    assert_eq!(transverse.criteria[0].violations.len(), 1);
    assert_eq!(transverse.criteria[0].violations[0].nodes_affected, 3);
    assert_eq!(transverse.criteria[0].violations[0].targets.len(), 3);
    assert!(pages
        .iter()
        .filter(|page| page.url != TRANSVERSE_PAGE_URL)
        .all(|page| {
            page.criteria[0].violations.is_empty()
                && page.criteria[0].source == rgaa_core::TRANSVERSE_REFERENCE_SOURCE
                && !page.criteria[0].review_required
        }));
    let transverse = pages
        .iter_mut()
        .find(|page| page.url == TRANSVERSE_PAGE_URL)
        .unwrap();
    transverse.criteria[0].review_required = false;
    transverse.criteria[0].verified_status = Some(CriterionStatus::Fail);
    let (_, _, site_status) = rgaa_orchestrator::aggregate_site_compliance(&pages);
    assert_eq!(site_status, "non conforme");
}

#[test]
fn same_rule_in_page_content_stays_local_while_header_findings_move() {
    let mut pages = vec![
        page_with_fail("https://example.test/b", "image-alt"),
        page_with_fail("https://example.test/c", "image-alt"),
        page_with_fail("https://example.test/a", "image-alt"),
    ];
    let mut landmarks = sample_pages(3, &["accueil"]);
    let header = TransverseSignature::new("banner", normalized_subtree_hash(&banner()));
    for (page, observed) in pages.iter_mut().zip(&mut landmarks) {
        observed.url = page.url.clone();
        let page_suffix = page.url.rsplit('/').next().unwrap();
        page.criteria[0].violations[0].targets = vec![Some(ViolationTarget {
            page_url: None,
            selector: format!("header img.{page_suffix}"),
        })];
        if page.url.ends_with("/a") {
            page.criteria[0].violations[0].nodes_affected = 2;
            page.criteria[0].violations[0]
                .targets
                .push(Some(ViolationTarget {
                    page_url: None,
                    selector: "main img".into(),
                }));
        }
        observed
            .target_landmarks
            .insert("0:0:0".into(), vec![header.clone()]);
    }
    let signatures = detect_transverse_landmarks(&landmarks);
    apply_transverse_pages(&mut pages, &signatures, &landmarks, AuditType::Complet);

    let local = &pages[2].criteria[0].violations;
    assert_eq!(local.len(), 1);
    assert_eq!(local[0].targets[0].as_ref().unwrap().selector, "main img");
    let transverse = pages
        .iter()
        .find(|page| page.url == TRANSVERSE_PAGE_URL)
        .unwrap();
    assert_eq!(transverse.criteria[0].violations.len(), 1);
    assert_eq!(transverse.criteria[0].violations[0].nodes_affected, 3);
    let selectors: Vec<_> = transverse.criteria[0].violations[0]
        .targets
        .iter()
        .map(|target| target.as_ref().unwrap().selector.as_str())
        .collect();
    assert!(selectors.contains(&"header img.a"));
    assert!(selectors.contains(&"header img.b"));
    assert!(selectors.contains(&"header img.c"));
    let source_urls: Vec<_> = transverse.criteria[0].violations[0]
        .targets
        .iter()
        .map(|target| target.as_ref().unwrap().page_url.as_deref().unwrap())
        .collect();
    assert!(source_urls.contains(&"https://example.test/a"));
    assert!(source_urls.contains(&"https://example.test/b"));
    assert!(source_urls.contains(&"https://example.test/c"));
}

#[test]
fn target_in_two_repeated_landmarks_is_ambiguous_and_stays_local() {
    let mut pages = vec![
        page_with_fail("https://example.test/a", "image-alt"),
        page_with_fail("https://example.test/b", "image-alt"),
    ];
    let mut landmarks = sample_pages(2, &["accueil"]);
    let memberships = vec![
        TransverseSignature::new("banner", normalized_subtree_hash(&banner())),
        TransverseSignature::new(
            "navigation",
            normalized_subtree_hash(&navigation("accueil")),
        ),
    ];
    for (page, observed) in pages.iter_mut().zip(&mut landmarks) {
        observed.url = page.url.clone();
        page.criteria[0].violations[0].targets = vec![Some(ViolationTarget {
            page_url: None,
            selector: "header nav img".into(),
        })];
        observed
            .target_landmarks
            .insert("0:0:0".into(), memberships.clone());
    }
    let signatures = detect_transverse_landmarks(&landmarks);
    apply_transverse_pages(&mut pages, &signatures, &landmarks, AuditType::Complet);

    assert!(pages.iter().all(|page| page.url != TRANSVERSE_PAGE_URL));
    assert!(pages
        .iter()
        .all(|page| page.criteria[0].violations.len() == 1));
}

#[test]
fn missing_page_contexts_count_toward_the_transverse_threshold() {
    let mut results = (0..5)
        .map(|index| page_with_fail(&format!("https://example.test/{index}"), "image-alt"))
        .collect::<Vec<_>>();
    let mut landmarks = sample_pages(3, &["accueil"]);
    let header = TransverseSignature::new("banner", normalized_subtree_hash(&banner()));
    for (page, observed) in results.iter_mut().take(3).zip(&mut landmarks) {
        observed.url = page.url.clone();
        page.criteria[0].violations[0].targets = vec![Some(ViolationTarget {
            page_url: None,
            selector: "header img".into(),
        })];
        observed
            .target_landmarks
            .insert("0:0:0".into(), vec![header.clone()]);
    }
    // Obscura omitted two contexts; those crawled pages still count in the sample.
    landmarks.extend(results.iter().skip(3).map(|page| PageLandmarks {
        url: page.url.clone(),
        landmarks: Vec::new(),
        target_landmarks: Default::default(),
    }));

    let signatures = detect_transverse_landmarks(&landmarks);
    assert!(signatures.is_empty());
    apply_transverse_pages(&mut results, &signatures, &landmarks, AuditType::Complet);
    assert_eq!(results.len(), 5);
    assert!(results
        .iter()
        .all(|page| page.criteria[0].violations.len() == 1));
}

#[test]
fn incomplete_target_provenance_keeps_the_entire_finding_local() {
    let mut pages = vec![
        page_with_fail("https://example.test/a", "image-alt"),
        page_with_fail("https://example.test/b", "image-alt"),
    ];
    let mut landmarks = sample_pages(2, &["accueil"]);
    let header = TransverseSignature::new("banner", normalized_subtree_hash(&banner()));
    for (page, observed) in pages.iter_mut().zip(&mut landmarks) {
        observed.url = page.url.clone();
        let violation = &mut page.criteria[0].violations[0];
        violation.nodes_affected = 2;
        violation.targets = vec![Some(ViolationTarget {
            page_url: None,
            selector: "header img".into(),
        })];
        observed
            .target_landmarks
            .insert("0:0:0".into(), vec![header.clone()]);
    }

    let signatures = detect_transverse_landmarks(&landmarks);
    apply_transverse_pages(&mut pages, &signatures, &landmarks, AuditType::Complet);
    assert!(pages.iter().all(|page| page.url != TRANSVERSE_PAGE_URL));
    assert!(pages.iter().all(|page| {
        let violation = &page.criteria[0].violations[0];
        violation.nodes_affected == 2 && violation.targets.len() == 1
    }));
}

#[test]
fn unresolved_node_target_stays_local_when_sibling_moves() {
    let mut pages = vec![
        page_with_fail("https://example.test/a", "image-alt"),
        page_with_fail("https://example.test/b", "image-alt"),
    ];
    let mut landmarks = sample_pages(2, &["accueil"]);
    let header = TransverseSignature::new("banner", normalized_subtree_hash(&banner()));
    for (page, observed) in pages.iter_mut().zip(&mut landmarks) {
        observed.url = page.url.clone();
        let violation = &mut page.criteria[0].violations[0];
        violation.nodes_affected = 2;
        violation.targets = vec![
            Some(ViolationTarget {
                page_url: None,
                selector: "header img".into(),
            }),
            None,
        ];
        observed
            .target_landmarks
            .insert("0:0:0".into(), vec![header.clone()]);
    }

    let signatures = detect_transverse_landmarks(&landmarks);
    apply_transverse_pages(&mut pages, &signatures, &landmarks, AuditType::Complet);
    let local_total: usize = pages
        .iter()
        .filter(|page| page.url != TRANSVERSE_PAGE_URL)
        .map(|page| page.criteria[0].violations[0].nodes_affected)
        .sum();
    let transverse = pages
        .iter()
        .find(|page| page.url == TRANSVERSE_PAGE_URL)
        .unwrap();
    let moved_total = transverse.criteria[0].violations[0].nodes_affected;
    assert_eq!(local_total + moved_total, 4);
    assert!(pages
        .iter()
        .filter(|page| page.url != TRANSVERSE_PAGE_URL)
        .all(|page| page.criteria[0].violations[0].targets == vec![None]));
}

#[test]
fn findings_without_target_provenance_stay_local_even_with_repeated_landmarks() {
    let mut pages = vec![
        page_with_fail("https://example.test/a", "image-alt"),
        page_with_fail("https://example.test/b", "image-alt"),
        page_with_fail("https://example.test/c", "local-only"),
    ];
    let landmarks = sample_pages(3, &["accueil"]);
    let signatures = detect_transverse_landmarks(&landmarks);
    apply_transverse_pages(&mut pages, &signatures, &landmarks, AuditType::Complet);

    assert!(pages.iter().all(|page| page.url != TRANSVERSE_PAGE_URL));
    assert!(pages
        .iter()
        .all(|page| page.criteria[0].violations.len() == 1));
    assert!(pages
        .iter()
        .all(|page| page.criteria[0].source == "axe-core"));
}

#[test]
fn no_transverse_landmark_means_no_transverse_page() {
    let mut pages = vec![
        page_with_fail("https://example.test/a", "image-alt"),
        page_with_fail("https://example.test/b", "image-alt"),
    ];
    apply_transverse_pages(&mut pages, &[], &[], AuditType::Complet);
    assert_eq!(pages.len(), 2);
}

#[test]
fn a_transverse_page_can_be_built_without_mutating_the_sample() {
    let pages = vec![
        page_with_fail("https://example.test/a", "image-alt"),
        page_with_fail("https://example.test/b", "image-alt"),
    ];
    let transverse = transverse_page_from(&pages, "1.1").expect("a transverse page is built");
    assert_eq!(transverse.url, TRANSVERSE_PAGE_URL);
    assert_eq!(transverse.criteria.len(), 1);
    assert_eq!(pages.len(), 2, "the caller's sample is untouched");
}

/// Ara's rule, via the site aggregation that consumes the transverse page.
/// Expected values come from Ara's DOCUMENTATION.md, not from the code.
#[test]
fn site_rate_includes_the_transverse_page_and_accepts_pass_plus_na() {
    fn criterion(id: &str, status: CriterionStatus, source: &str) -> CriterionResult {
        CriterionResult {
            criterion_id: id.into(),
            title: "t".into(),
            classification: Classification::Deterministe,
            status: status.clone(),
            violations: vec![],
            confidence: None,
            raw_confidence: None,
            justification: None,
            source: source.into(),
            citations: vec![],
            considered_sources: vec![],
            tests: vec![],
            automated_verdict: None,
            verdict_basis: vec![],
            evidence: vec![rgaa_core::EvidenceRef::new("test", "sha256:fixture")],
            confidence_calibration_version: None,
            review_required: false,
            review_reason: None,
            verified_status: None,
            review_events: vec![],
        }
    }

    // The real pages refer to a single failing transverse decision; reference
    // placeholders must not leave the whole site unresolved.
    let pages = vec![
        PageResult {
            url: "a".into(),
            title: None,
            criteria: vec![criterion(
                "1.1",
                CriterionStatus::NeedsReview,
                rgaa_core::TRANSVERSE_REFERENCE_SOURCE,
            )],
            compliance_rate: 0.0,
            crawl_depth: 0,
        },
        PageResult {
            url: "b".into(),
            title: None,
            criteria: vec![criterion(
                "1.1",
                CriterionStatus::NeedsReview,
                rgaa_core::TRANSVERSE_REFERENCE_SOURCE,
            )],
            compliance_rate: 0.0,
            crawl_depth: 0,
        },
        PageResult {
            url: TRANSVERSE_PAGE_URL.into(),
            title: None,
            criteria: vec![criterion("1.1", CriterionStatus::Fail, "axe-core")],
            compliance_rate: 0.0,
            crawl_depth: 0,
        },
    ];
    let (taux, _, status) = rgaa_orchestrator::aggregate_site_compliance(&pages);
    assert_eq!(
        taux, 0.0,
        "one NC on the transverses makes the criterion NC"
    );
    assert_eq!(status, "non conforme");

    // C or NA everywhere with at least one C is C (Ara rule).
    let pages = vec![
        PageResult {
            url: "a".into(),
            title: None,
            criteria: vec![criterion("1.1", CriterionStatus::Pass, "axe-core")],
            compliance_rate: 100.0,
            crawl_depth: 0,
        },
        PageResult {
            url: "b".into(),
            title: None,
            criteria: vec![criterion("1.1", CriterionStatus::NotApplicable, "axe-core")],
            compliance_rate: 0.0,
            crawl_depth: 0,
        },
    ];
    let (taux, _, _) = rgaa_orchestrator::aggregate_site_compliance(&pages);
    assert_eq!(taux, 100.0, "C on one page and NA on another is C");

    // All NA is excluded from the rate.
    let pages = vec![PageResult {
        url: "a".into(),
        title: None,
        criteria: vec![criterion("1.1", CriterionStatus::NotApplicable, "axe-core")],
        compliance_rate: 0.0,
        crawl_depth: 0,
    }];
    let (taux, _, _) = rgaa_orchestrator::aggregate_site_compliance(&pages);
    assert_eq!(taux, 0.0);
}

#[test]
fn the_transverse_page_is_a_regular_page_in_the_audit_result() {
    let pages = vec![
        page_with_fail("a", "image-alt"),
        page_with_fail("b", "image-alt"),
    ];
    let audit = assemble_site_audit("https://example.test".into(), pages, 0, AuditType::Complet);
    assert_eq!(
        audit.pages.len(),
        2,
        "assembly alone does not invent a page"
    );
}
