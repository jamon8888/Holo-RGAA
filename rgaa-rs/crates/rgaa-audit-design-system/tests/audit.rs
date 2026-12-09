use rgaa_analysis::DomSnapshot;
use rgaa_audit_design_system::AuditeurDesignSystem;
use rgaa_core::CriterionStatus;

#[test]
fn fixture_design_releve_les_elements_utilises() {
    let snapshot = DomSnapshot::new(
        r##"{"nodes":[{"tagName":"button","role":"button","color":"#123456","fontFamily":"Inter"}]}"##,
    );
    let inventaire = AuditeurDesignSystem::auditer(&snapshot);
    assert_eq!(inventaire.statut, CriterionStatus::Pass);
    assert_eq!(inventaire.couleurs, ["#123456"]);
    assert_eq!(inventaire.polices, ["Inter"]);
    assert!(inventaire.composants.contains(&"button".into()));
}

#[test]
fn snapshot_absent_est_a_revoir() {
    assert_eq!(
        AuditeurDesignSystem::auditer(&DomSnapshot::default()).statut,
        CriterionStatus::NeedsReview
    );
}

#[test]
fn snapshot_invalide_est_a_revoir() {
    let snapshot = DomSnapshot::new("pas du json");
    assert_eq!(
        AuditeurDesignSystem::auditer(&snapshot).statut,
        CriterionStatus::NeedsReview
    );
}

#[test]
fn le_controle_est_declare_en_donnees() {
    let declaration: toml::Value =
        toml::from_str(include_str!("../controles.toml")).expect("controles.toml");
    let controle = &declaration["controles"][0];
    assert_eq!(controle["id"].as_str(), Some("design-system.inventaire"));
    assert_eq!(controle["automatisation"].as_str(), Some("automatique"));
    assert!(controle["capture"].as_str().is_some_and(|s| !s.is_empty()));
}
