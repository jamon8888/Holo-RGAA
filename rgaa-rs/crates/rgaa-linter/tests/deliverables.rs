//! NF-7 smoke test for the only review-page artifact currently in the tree.
//!
//! This deliberately names the prototype: there is no product review page yet,
//! so this test must not be read as coverage of V-1's three queues.

use rgaa_linter::{lint_sources, LintConfig, LintOptions, Profile, Source};
use std::path::Path;

#[test]
fn la_maquette_de_revue_passe_le_linter_accessibilite_disponible() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/wayfinder/prototype/page-revue.PROTOTYPE.html");
    let content = std::fs::read_to_string(&path).expect("maquette de revue lisible");
    assert!(content.contains("PROTOTYPE jetable"));
    assert!(content.contains("<title>Page de revue RGAA</title>"));
    assert!(content.contains("<main id=\"view\""));

    let report = lint_sources(
        &[Source {
            path: path.display().to_string(),
            content,
        }],
        &LintOptions {
            profile: Profile::Rgaa41,
            config: LintConfig::default(),
            config_source: "NF-7 test defaults".into(),
        },
    )
    .expect("lint de la maquette");
    assert!(
        report.findings.is_empty(),
        "défauts détectés dans la maquette : {:?}",
        report.findings
    );
}
