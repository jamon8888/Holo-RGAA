use std::collections::HashSet;

use chrono::NaiveDate;
use rgaa_catalogue::Catalogue;
use rgaa_leviers::Registre;
use rgaa_plan_compte::{
    Blocage, Compte, Constat, Controleur, Domaine, ErreurPlan, InventaireDepot, Mention, Plan,
    PlanCompte, Regle,
};
use serde::Deserialize;

const EDITEUR: &str = include_str!("fixtures/editeur.toml");
const INTEGRATEUR: &str = include_str!("fixtures/integrateur.toml");
const INCOMPLET: &str = include_str!("fixtures/incomplet.toml");

#[derive(Deserialize)]
struct Socle {
    registre: Registre,
    catalogue: Catalogue,
    regles: Vec<Regle>,
}

#[derive(Deserialize)]
struct Dossier {
    preuves: HashSet<String>,
    compte: Compte,
    inventaire: Option<InventaireDepot>,
    constats: Vec<Constat>,
}

fn socle() -> Socle {
    toml::from_str(include_str!("fixtures/socle.toml")).unwrap()
}

fn dossier(source: &str) -> Dossier {
    toml::from_str(source).unwrap()
}

fn assembler(dossier: &Dossier, socle: &Socle) -> Result<Plan, ErreurPlan> {
    PlanCompte::assembler(
        &dossier.compte,
        &dossier.constats,
        dossier.inventaire.as_ref(),
        &socle.regles,
        &socle.registre,
        &socle.catalogue,
        NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(),
    )
}

fn controles(plan: &Plan, domaine: Domaine) -> Vec<&str> {
    section(plan, domaine)
        .lignes
        .iter()
        .map(|l| l.controle.as_str())
        .collect()
}

fn section(plan: &Plan, domaine: Domaine) -> &rgaa_plan_compte::SectionDomaine {
    plan.domaines.iter().find(|d| d.domaine == domaine).unwrap()
}

#[test]
fn trois_comptes_passent_le_controleur() {
    let socle = socle();
    for source in [EDITEUR, INTEGRATEUR, INCOMPLET] {
        let dossier = dossier(source);
        let plan = assembler(&dossier, &socle).unwrap();
        assert_eq!(plan, assembler(&dossier, &socle).unwrap());
        assert_eq!(plan.domaines.len(), 5);
        let controle =
            Controleur::controler(plan, &dossier.preuves, &socle.registre, &socle.catalogue)
                .unwrap();
        let rendu = controle.to_markdown();
        assert!(rendu.contains(&dossier.compte.nom), "{rendu}");
        assert!(!rendu.contains("conforme."), "{rendu}");
    }
}

#[test]
fn editeur_a_une_ligne_cra_et_un_prix_catalogue() {
    let (socle, dossier) = (socle(), dossier(EDITEUR));
    let plan = assembler(&dossier, &socle).unwrap();
    assert_eq!(controles(&plan, Domaine::Cra), ["depot.vulnerabilites"]);
    assert_eq!(controles(&plan, Domaine::Eaa), ["rgaa:1.1"]);
    assert_eq!(
        section(&plan, Domaine::SecuritePassive).mentions,
        [Mention::AucunEcart(vec!["sha256:secu".into()])]
    );
    let rendu = Controleur::controler(plan, &dossier.preuves, &socle.registre, &socle.catalogue)
        .unwrap()
        .to_markdown();
    assert!(rendu.contains("prix catalogue : 123–456 EUR-fixture"));
    assert!(rendu.contains("source : https://example.invalid/cra"));
}

#[test]
fn sans_fabricant_pas_de_ligne_cra_mais_une_mention() {
    let (socle, dossier) = (socle(), dossier(INTEGRATEUR));
    let plan = assembler(&dossier, &socle).unwrap();
    assert!(section(&plan, Domaine::Cra).lignes.is_empty());
    assert_eq!(
        section(&plan, Domaine::Cra).mentions,
        [Mention::CraNonApplicable]
    );
    assert_eq!(controles(&plan, Domaine::SecuritePassive), ["secu.fixture"]);
    assert!(controles(&plan, Domaine::Eaa).is_empty());
}

#[test]
fn dossier_incomplet_reste_a_revoir() {
    let (socle, dossier) = (socle(), dossier(INCOMPLET));
    let plan = assembler(&dossier, &socle).unwrap();
    assert!(plan.domaines.iter().all(|d| d.lignes.is_empty()));
    assert_eq!(
        section(&plan, Domaine::Obsolescence).mentions,
        [
            Mention::InventaireIncomplet(2),
            Mention::ARevoir(vec!["depot.fin_de_vie".into()])
        ]
    );
    assert_eq!(
        section(&plan, Domaine::SecuritePassive).mentions,
        [Mention::SansPreuve(vec!["secu.fixture".into()])]
    );
    assert_eq!(
        section(&plan, Domaine::AiAct).mentions,
        [
            Mention::LevierNonRevu("levier-fixture-ai-act".into()),
            Mention::SansLevier(vec![("ia.mention".into(), vec!["sha256:ia".into()])])
        ]
    );
}

#[test]
fn levier_inconnu_refuse() {
    let (mut socle, dossier) = (socle(), dossier(EDITEUR));
    socle.regles[0].levier_id = "levier-invente".into();
    assert_eq!(
        assembler(&dossier, &socle),
        Err(ErreurPlan::LevierInconnu("levier-invente".into()))
    );
}

#[test]
fn offre_non_validee_refusee() {
    let (mut socle, dossier) = (socle(), dossier(EDITEUR));
    // L'offre existe au catalogue mais n'est pas validée : elle n'est pas citable (R9).
    socle.catalogue.offres[0].validation = None;
    assert_eq!(
        assembler(&dossier, &socle),
        Err(ErreurPlan::OffreNonCitable("offre-fixture".into()))
    );
}

#[test]
fn controleur_bloque_chaque_cas() {
    type Alteration = fn(&mut Plan);
    let (socle, dossier) = (socle(), dossier(EDITEUR));
    // La première ligne de l'éditeur est celle d'obsolescence, avec offre et prix.
    let cas: [(&str, Alteration, Blocage); 6] = [
        (
            "sans preuve",
            |p| p.domaines[0].lignes[0].preuves.clear(),
            Blocage::SansPreuve("depot.fin_de_vie".into()),
        ),
        (
            "empreinte mal formée",
            |p| p.domaines[0].lignes[0].preuves = vec!["not-a-hash".into()],
            Blocage::EmpreinteInvalide {
                controle: "depot.fin_de_vie".into(),
                empreinte: "not-a-hash".into(),
            },
        ),
        (
            "preuve inexistante",
            |p| p.domaines[0].lignes[0].preuves = vec!["sha256:inventee".into()],
            Blocage::PreuveInconnue {
                controle: "depot.fin_de_vie".into(),
                empreinte: "sha256:inventee".into(),
            },
        ),
        (
            "levier hors registre",
            |p| p.domaines[0].lignes[0].levier_id = "levier-invente".into(),
            Blocage::LevierHorsRegistre("levier-invente".into()),
        ),
        (
            "offre hors catalogue",
            |p| p.domaines[0].lignes[0].offre.as_mut().unwrap().id = "offre-inventee".into(),
            Blocage::OffreNonCitable("offre-inventee".into()),
        ),
        (
            "prix modifié",
            |p| {
                let offre = p.domaines[0].lignes[0].offre.as_mut().unwrap();
                offre.prix.as_mut().unwrap().minimum = 1;
            },
            Blocage::PrixHorsCatalogue("offre-fixture".into()),
        ),
    ];
    for (nom, alterer, attendu) in cas {
        let mut plan = assembler(&dossier, &socle).unwrap();
        alterer(&mut plan);
        let blocages =
            Controleur::controler(plan, &dossier.preuves, &socle.registre, &socle.catalogue)
                .unwrap_err();
        assert_eq!(blocages, [attendu], "{nom}");
    }
}

#[test]
fn conclusion_sans_preuve_bloquee_ou_a_revoir() {
    let socle = socle();
    let mut editeur = dossier(EDITEUR);
    // Preuve d'un constat conforme absente du bundle, puis écart sans levier sans preuve connue.
    editeur.preuves.remove("sha256:secu");
    let plan = assembler(&editeur, &socle).unwrap();
    let blocages = Controleur::controler(plan, &editeur.preuves, &socle.registre, &socle.catalogue)
        .unwrap_err();
    assert_eq!(
        blocages,
        [Blocage::PreuveInconnue {
            controle: "Sécurité passive".into(),
            empreinte: "sha256:secu".into(),
        }]
    );
    let incomplet = dossier(INCOMPLET);
    let plan = assembler(&incomplet, &socle).unwrap();
    let mut preuves = incomplet.preuves.clone();
    preuves.remove("sha256:ia");
    assert!(Controleur::controler(plan, &preuves, &socle.registre, &socle.catalogue).is_err());

    // Un constat conforme sans empreinte ne permet pas de conclure « aucun écart ».
    for constat in &mut editeur.constats {
        constat.empreinte.clear();
    }
    let plan = assembler(&editeur, &socle).unwrap();
    assert_eq!(
        section(&plan, Domaine::SecuritePassive).mentions,
        [Mention::SansPreuve(vec!["secu.fixture".into()])]
    );
}

#[test]
fn rendu_cite_l_offre_validee_meme_avec_un_identifiant_en_double() {
    let (mut socle, dossier) = (socle(), dossier(EDITEUR));
    let mut brouillon = socle.catalogue.offres[0].clone();
    brouillon.intitule = "Brouillon non validé".into();
    brouillon.validation = None;
    socle.catalogue.offres.insert(0, brouillon);
    let plan = assembler(&dossier, &socle).unwrap();
    let rendu = Controleur::controler(plan, &dossier.preuves, &socle.registre, &socle.catalogue)
        .unwrap()
        .to_markdown();
    assert!(rendu.contains("Offre : Offre fictive"), "{rendu}");
    assert!(rendu.contains("Brouillon rédigé avec un modèle"), "{rendu}");
}
