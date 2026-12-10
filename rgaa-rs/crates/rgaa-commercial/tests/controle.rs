//! F-CTL-1 (étendu) : un seul contrôleur déterministe pour toute sortie destinée
//! au compte client : brief, proposition, devis, e-mail. Une affirmation sans
//! preuve, un prix hors catalogue ou un levier non revu bloque la sortie (R11).

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use rgaa_catalogue::{Catalogue, FourchettePrix, Offre, Validation};
use rgaa_commercial::controle::{Affirmation, Blocage, ControleurSortie, Sortie};
use rgaa_leviers::{Levier, Registre};

fn date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 9).expect("date fixture")
}

fn validation() -> Validation {
    Validation {
        relecteur: "relectrice-fixture".into(),
        date: DateTime::<Utc>::from_timestamp(0, 0).expect("date fixture"),
    }
}

fn catalogue(validation_offre: bool, validation_prix: bool) -> Catalogue {
    Catalogue {
        offres: vec![Offre {
            id: "offre-fixture".into(),
            intitule: "Offre fixture".into(),
            description: "Offre de test".into(),
            unite: "forfait".into(),
            validation: validation_offre.then(validation),
            prix: Some(FourchettePrix {
                minimum: 100,
                maximum: 200,
                devise: "EUR-fixture".into(),
                validation: validation_prix.then(validation),
            }),
        }],
    }
}

fn levier(id: &str, revu: bool) -> Levier {
    Levier {
        id: id.into(),
        texte: "Levier fixture".into(),
        etat: "en vigueur".into(),
        date: "2026-01-01".into(),
        source: "https://example.invalid/levier".into(),
        date_revue_humaine: revu.then(|| "2026-01-02".to_owned()),
    }
}

fn registre(leviers: Vec<Levier>) -> Registre {
    Registre {
        schema_version: 1,
        leviers,
    }
}

fn sortie() -> Sortie {
    Sortie {
        id: "brief-fixture".into(),
        date: date(),
        affirmations: vec![Affirmation {
            controle: "deliv.spf".into(),
            texte: "Rédaction du modèle, sans chiffre.".into(),
            preuves: vec!["sha256:preuve".into()],
            levier_id: Some("levier-fixture".into()),
            offre: Some(rgaa_commercial::controle::OffreCitee {
                id: "offre-fixture".into(),
                prix: Some(FourchettePrix {
                    minimum: 100,
                    maximum: 200,
                    devise: "EUR-fixture".into(),
                    validation: Some(validation()),
                }),
            }),
        }],
    }
}

fn preuves() -> HashSet<String> {
    HashSet::from(["sha256:preuve".to_owned()])
}

#[test]
fn la_sortie_conforme_passe_le_controleur_et_se_rend() {
    let controlee = ControleurSortie::controler(
        sortie(),
        &preuves(),
        &registre(vec![levier("levier-fixture", true)]),
        &catalogue(true, true),
    )
    .expect("sortie conforme");
    let rendu = controlee.to_markdown();
    assert!(rendu.contains("sha256:preuve"), "{rendu}");
    assert!(rendu.contains("100–200 EUR-fixture"), "{rendu}");
    assert!(rendu.contains("brief-fixture"), "{rendu}");
    assert_eq!(
        controlee.sortie(),
        &sortie(),
        "le contrôleur ne modifie pas la sortie"
    );
}

#[test]
fn chaque_cas_de_blocage_interdit_la_sortie() {
    type Alteration = fn(&mut Sortie, &mut Registre, &mut Catalogue, &mut HashSet<String>);
    let cas: [(&str, Alteration, Blocage); 8] = [
        (
            "registre invalide",
            |_, r, _, _| r.leviers.push(levier("levier-fixture", true)),
            Blocage::RegistreInvalide,
        ),
        (
            "affirmation sans preuve",
            |s, _, _, _| s.affirmations[0].preuves.clear(),
            Blocage::SansPreuve("deliv.spf".into()),
        ),
        (
            "empreinte mal formée",
            |s, _, _, _| s.affirmations[0].preuves = vec!["pas-un-hash".into()],
            Blocage::EmpreinteInvalide {
                controle: "deliv.spf".into(),
                empreinte: "pas-un-hash".into(),
            },
        ),
        (
            "preuve inexistante",
            |s, _, _, p| {
                s.affirmations[0].preuves = vec!["sha256:inventee".into()];
                p.insert("sha256:preuve".into());
            },
            Blocage::PreuveInconnue {
                controle: "deliv.spf".into(),
                empreinte: "sha256:inventee".into(),
            },
        ),
        (
            "levier non revu ou absent de F-LEV-1",
            |s, _, _, _| s.affirmations[0].levier_id = Some("levier-invente".into()),
            Blocage::LevierHorsRegistre("levier-invente".into()),
        ),
        (
            "offre non citable",
            |s, _, c, _| {
                s.affirmations[0].offre.as_mut().unwrap().id = "offre-inventee".into();
                c.offres[0].validation = None;
            },
            Blocage::OffreNonCitable("offre-inventee".into()),
        ),
        (
            "prix absent du catalogue",
            |s, _, _, _| {
                s.affirmations[0]
                    .offre
                    .as_mut()
                    .unwrap()
                    .prix
                    .as_mut()
                    .unwrap()
                    .minimum = 1
            },
            Blocage::PrixHorsCatalogue("offre-fixture".into()),
        ),
        (
            "prix écrit par le modèle dans la rédaction",
            |s, _, _, _| s.affirmations[0].texte = "À partir de 999 EUR".into(),
            Blocage::PrixHorsCatalogue("deliv.spf".into()),
        ),
    ];
    for (nom, alterer, attendu) in cas {
        let (mut sortie, mut leviers, mut catalogue, mut preuves) = (
            sortie(),
            registre(vec![levier("levier-fixture", true)]),
            catalogue(true, true),
            preuves(),
        );
        alterer(&mut sortie, &mut leviers, &mut catalogue, &mut preuves);
        let blocages = ControleurSortie::controler(sortie, &preuves, &leviers, &catalogue)
            .expect_err("sortie bloquée");
        assert_eq!(blocages, [attendu], "{nom}");
    }
}

#[test]
fn les_quatre_destinations_utilisent_le_meme_controleur() {
    for destination in ["brief", "proposition", "devis", "email"] {
        let mut sortie = sortie();
        sortie.id = destination.into();
        assert!(
            ControleurSortie::controler(
                sortie,
                &preuves(),
                &registre(vec![levier("levier-fixture", true)]),
                &catalogue(true, true)
            )
            .is_ok(),
            "{destination}"
        );
    }
}

#[test]
fn le_prix_en_toutes_lettres_ou_autre_devise_est_bloque_mais_pas_europe() {
    for texte in [
        "Comptez 999 euros",
        "à partir de 300 Euro",
        "$500",
        "120 usd",
    ] {
        let mut sortie = sortie();
        sortie.affirmations[0].texte = texte.into();
        let blocages = ControleurSortie::controler(
            sortie,
            &preuves(),
            &registre(vec![levier("levier-fixture", true)]),
            &catalogue(true, true),
        )
        .expect_err(texte);
        assert_eq!(blocages, [Blocage::PrixHorsCatalogue("deliv.spf".into())]);
    }
    let mut sortie = sortie();
    sortie.affirmations[0].texte = "Règlement européen, marché de l'Europe.".into();
    assert!(ControleurSortie::controler(
        sortie,
        &preuves(),
        &registre(vec![levier("levier-fixture", true)]),
        &catalogue(true, true),
    )
    .is_ok());
}

#[test]
fn l_identifiant_de_sortie_est_echappe_dans_le_rendu() {
    let mut sortie = sortie();
    sortie.id = "compte\n# Faux titre".into();
    let rendu = ControleurSortie::controler(
        sortie,
        &preuves(),
        &registre(vec![levier("levier-fixture", true)]),
        &catalogue(true, true),
    )
    .expect("sortie conforme")
    .to_markdown();
    assert!(!rendu.contains("\n# Faux titre"), "{rendu}");
}
