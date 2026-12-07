//! F-VEI-3: the agency identity reaches the deliverable, and F-CTL-3 binds the
//! approval to the branded bytes.

use rgaa_cli::commands::report::{run, ReportArgs};
use rgaa_cli::commands::CommonArgs;
use rgaa_core::{AuditBundle, AuditConfig};
use rgaa_remediation::{deliverable_hash, ApprovalKey, DeliverableApproval, DeliverableDecision};

#[test]
fn le_rapport_marque_est_le_livrable_approuve() {
    let dir = tempfile::tempdir().expect("dossier");
    let input = dir.path().join("bundle.json");
    let bundle = AuditBundle::new("audit-1", "https://example.test", AuditConfig::default());
    std::fs::write(&input, serde_json::to_vec(&bundle).expect("bundle")).expect("écriture");
    let render = |nom: &str, couleur: &str, format: &str| {
        let marque = dir.path().join("marque.toml");
        std::fs::write(
            &marque,
            format!(
                "nom = \"{nom}\"\ncouleur_principale = \"{couleur}\"\n\
                 couleur_secondaire = \"#234567\"\n"
            ),
        )
        .expect("marque.toml");
        let output = dir.path().join("rapport.html");
        run(ReportArgs {
            common: CommonArgs {
                config: None,
                output: Some(output.clone()),
                format: Some(format.into()),
                log_file: None,
            },
            input: input.clone(),
            marque: Some(marque),
            pdf: None,
        })
        .map(|_| std::fs::read(output).expect("rapport"))
    };

    let livrable = render("Agence A", "#123456", "html").expect("rapport marqué");
    assert!(String::from_utf8_lossy(&livrable).contains("<p>Agence A</p>"));

    let key = ApprovalKey::new(vec![7; 32]);
    let approval = DeliverableApproval::sign(
        "rapport-1",
        &deliverable_hash(&livrable),
        "relecteur",
        DeliverableDecision::Approved,
        &key,
    )
    .expect("approbation");
    assert!(approval
        .ensure_sendable("rapport-1", &livrable, &key)
        .is_ok());
    let autre = render("Agence B", "#123456", "html").expect("autre marque");
    assert!(approval.ensure_sendable("rapport-1", &autre, &key).is_err());

    let refus = render("Agence A", "#FFCC00", "html").expect_err("palette refusée");
    assert!(refus.to_string().contains("contraste"), "{refus}");
    assert!(render("Agence A", "#123456", "json").is_err());
}
