//! F-REM-3 : montées de version en PR, sous mandat et après approbation.
//! Dépôt fixture copié dans un dossier temporaire, hôte Git simulé : aucun appel réseau.

use std::{cell::RefCell, fs, path::Path};

use chrono::NaiveDate;
use rgaa_api::{
    compte::{CompteMandate, Mandate},
    montees::{DepotLocal, ErreurMontee, HoteGit, Montee, Montees},
};
use rgaa_collecteur_depot::CollecteurDepot;
use rgaa_remediation::{ApprovalKey, PatchProposal};

#[derive(Default)]
struct HoteSimule {
    ouvertes: RefCell<Vec<String>>,
}

impl HoteGit for HoteSimule {
    fn ouvrir_pr(&self, proposition: &PatchProposal) -> Result<String, String> {
        self.ouvertes
            .borrow_mut()
            .push(proposition.proposal_id.clone());
        Ok("https://git.example.invalid/client/pull/1".into())
    }
}

fn depot_fixture() -> tempfile::TempDir {
    let dossier = tempfile::tempdir().expect("dossier temporaire");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/depot-montee/Cargo.toml"),
        dossier.path().join("Cargo.toml"),
    )
    .expect("copie de la fixture");
    dossier
}

/// Les « tests du dépôt » : verts seulement si la montée vers 0.9 est en place.
fn tests_du_depot() -> Vec<String> {
    ["grep", "-q", "rand = \"0.9\"", "Cargo.toml"]
        .map(String::from)
        .to_vec()
}

fn montee_rand(racine: &Path, vers: &str) -> Montee {
    let inventaire = CollecteurDepot::inventorier(racine).expect("inventaire");
    let rand = inventaire
        .dependances
        .iter()
        .find(|dependance| dependance.nom == "rand")
        .expect("rand inventorié");
    Montee::depuis(rand, vers).expect("dépendance directe avec contrainte")
}

fn avec_mandat(scopes: &[String], test: impl FnOnce(&CompteMandate<'_>)) {
    let mandat = Mandate {
        scopes,
        signed_date: NaiveDate::from_ymd_opt(2026, 1, 15),
        signatory: Some("Direction du compte client"),
        document_reference: Some("mandat-2026-001.pdf"),
    };
    test(&CompteMandate {
        statut: "client",
        mandat: Some(&mandat),
    });
}

#[test]
fn pr_ouverte_seulement_apres_approbation_et_tests_verts() {
    let depot = depot_fixture();
    let commande = tests_du_depot();
    let local = DepotLocal {
        racine: depot.path(),
        commande_tests: &commande,
    };
    let avant = fs::read_to_string(depot.path().join("Cargo.toml")).unwrap();
    let cle = ApprovalKey::new(b"cle-relecteur-0123456789abcdef".to_vec());
    let hote = HoteSimule::default();

    avec_mandat(&["open_pull_request".into()], |compte| {
        let mut proposition = Montees::proposer(compte, &local, &montee_rand(depot.path(), "0.9"))
            .expect("tests verts");
        assert!(proposition
            .diff
            .contains("-rand = \"0.8\"\n+rand = \"0.9\""));
        assert_eq!(
            fs::read_to_string(depot.path().join("Cargo.toml")).unwrap(),
            avant,
            "le manifeste local est restauré"
        );

        assert!(matches!(
            Montees::ouvrir_pr(compte, &proposition, &cle, &hote),
            Err(ErreurMontee::NonApprouvee)
        ));
        assert!(hote.ouvertes.borrow().is_empty());

        let jeton = proposition.approval_token(&cle);
        proposition.approve("relecteur", &jeton, &cle).unwrap();
        Montees::ouvrir_pr(compte, &proposition, &cle, &hote).expect("PR ouverte");
        assert_eq!(*hote.ouvertes.borrow(), ["montee-rand-0.9"]);

        // Un diff modifié après approbation n'est plus approuvé.
        proposition.diff.push_str("+rand = \"9.9\"\n");
        assert!(matches!(
            Montees::ouvrir_pr(compte, &proposition, &cle, &hote),
            Err(ErreurMontee::NonApprouvee)
        ));
    });
}

#[test]
fn tests_rouges_aucune_proposition() {
    let depot = depot_fixture();
    let commande = tests_du_depot();
    let local = DepotLocal {
        racine: depot.path(),
        commande_tests: &commande,
    };
    avec_mandat(&["open_pull_request".into()], |compte| {
        assert!(matches!(
            Montees::proposer(compte, &local, &montee_rand(depot.path(), "0.10")),
            Err(ErreurMontee::TestsRouges)
        ));
    });
    assert!(fs::read_to_string(depot.path().join("Cargo.toml"))
        .unwrap()
        .contains("rand = \"0.8\""));
}

#[test]
fn sans_mandat_ni_proposition_ni_pr() {
    let depot = depot_fixture();
    let commande = tests_du_depot();
    let local = DepotLocal {
        racine: depot.path(),
        commande_tests: &commande,
    };
    let montee = montee_rand(depot.path(), "0.9");
    let cle = ApprovalKey::new(b"cle-relecteur-0123456789abcdef".to_vec());
    let hote = HoteSimule::default();

    let mut proposition = None;
    avec_mandat(&["open_pull_request".into()], |compte| {
        let mut approuvee = Montees::proposer(compte, &local, &montee).unwrap();
        let jeton = approuvee.approval_token(&cle);
        approuvee.approve("relecteur", &jeton, &cle).unwrap();
        proposition = Some(approuvee);
    });
    let proposition = proposition.unwrap();

    let prospect = CompteMandate {
        statut: "prospect",
        mandat: None,
    };
    assert!(matches!(
        Montees::proposer(&prospect, &local, &montee),
        Err(ErreurMontee::SansMandat)
    ));
    assert!(matches!(
        Montees::ouvrir_pr(&prospect, &proposition, &cle, &hote),
        Err(ErreurMontee::SansMandat)
    ));
    // Un mandat qui ne couvre que la lecture du dépôt n'ouvre pas de PR.
    avec_mandat(&["read_private_repository".into()], |compte| {
        assert!(matches!(
            Montees::ouvrir_pr(compte, &proposition, &cle, &hote),
            Err(ErreurMontee::SansMandat)
        ));
    });
    assert!(hote.ouvertes.borrow().is_empty());
}

#[test]
fn manifeste_hors_du_depot_refuse() {
    let depot = depot_fixture();
    let commande = tests_du_depot();
    let local = DepotLocal {
        racine: depot.path(),
        commande_tests: &commande,
    };
    let mut montee = montee_rand(depot.path(), "0.9");
    montee.manifeste = "../Cargo.toml".into();
    avec_mandat(&["open_pull_request".into()], |compte| {
        assert!(matches!(
            Montees::proposer(compte, &local, &montee),
            Err(ErreurMontee::Inapplicable(_))
        ));
    });
}

#[test]
fn version_cible_injectee_refusee() {
    let depot = depot_fixture();
    let commande = tests_du_depot();
    let local = DepotLocal {
        racine: depot.path(),
        commande_tests: &commande,
    };
    let avant = fs::read_to_string(depot.path().join("Cargo.toml")).unwrap();
    for vers in ["", "0.9\"\n[patch.crates-io]", "0.9\\", "0.9\r"] {
        avec_mandat(&["open_pull_request".into()], |compte| {
            assert!(matches!(
                Montees::proposer(compte, &local, &montee_rand(depot.path(), vers)),
                Err(ErreurMontee::Inapplicable(_))
            ));
        });
    }
    assert_eq!(
        fs::read_to_string(depot.path().join("Cargo.toml")).unwrap(),
        avant
    );
}
