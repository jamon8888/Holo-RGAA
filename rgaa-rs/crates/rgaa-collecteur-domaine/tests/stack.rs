//! F-CAR-3 : ≥ 90 % des stacks des comptes dorés reconnues, 0 version inventée.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rgaa_collecteur_domaine::{Composant, DetecteurStack, Observation};
use serde::Deserialize;

#[derive(Deserialize)]
struct StackDoree {
    account_id: String,
    url: String,
    en_tetes: BTreeMap<String, Vec<String>>,
    html: String,
    requetes: Vec<String>,
    attendu: Vec<Attendu>,
}

#[derive(Deserialize)]
struct Attendu {
    nom: String,
    version: Option<String>,
}

fn detecter(compte: &StackDoree) -> Vec<Composant> {
    DetecteurStack::detecter(Observation {
        url: &compte.url,
        en_tetes: &compte.en_tetes,
        html: &compte.html,
        requetes: &compte.requetes,
    })
}

/// La preuve est copiée de l'observation et contient la version annoncée.
fn assert_prouve(compte: &StackDoree, composant: &Composant) {
    let preuve = &composant.preuve;
    let observee = compte.html.contains(preuve.as_str())
        || compte.requetes.contains(preuve)
        || compte
            .en_tetes
            .iter()
            .any(|(nom, valeurs)| valeurs.iter().any(|v| *preuve == format!("{nom}: {v}")))
        // Les marqueurs HTML sont reconstruits autour de la valeur lue.
        || preuve
            .strip_prefix("meta generator: ")
            .is_some_and(|contenu| compte.html.contains(contenu));
    assert!(
        observee,
        "{} : preuve non observée {preuve}",
        compte.account_id
    );
    if let Some(version) = &composant.version {
        assert!(preuve.contains(version), "{version} absente de {preuve}");
    }
}

#[test]
fn les_stacks_dorees_sont_reconnues_sans_version_inventee() {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rgaa-test-corpus");
    let stems = |dossier: &str| -> BTreeSet<String> {
        std::fs::read_dir(corpus.join(dossier))
            .unwrap()
            .filter_map(|e| {
                let nom = e.unwrap().file_name().into_string().unwrap();
                nom.strip_suffix(".json")
                    .filter(|n| !n.ends_with(".cassette"))
                    .map(str::to_owned)
            })
            .collect()
    };
    let comptes = stems("golden-stacks");
    // `catalogue` n'est pas un compte ; seuls les comptes d'origine ont une stack observée.
    let mut dores = stems("golden-accounts");
    dores.remove("catalogue");
    assert!(
        comptes.is_subset(&dores),
        "stack sans compte doré : {:?}",
        comptes.difference(&dores).collect::<Vec<_>>()
    );

    let (mut attendus, mut manques) = (0, Vec::new());
    for id in comptes {
        let chemin = corpus.join("golden-stacks").join(format!("{id}.json"));
        let compte: StackDoree =
            serde_json::from_str(&std::fs::read_to_string(chemin).unwrap()).unwrap();
        let trouves = detecter(&compte);
        for composant in &trouves {
            assert_prouve(&compte, composant);
            // Rien de plus que la stack réelle, et la version exacte ou son absence attendue.
            assert!(
                compte
                    .attendu
                    .iter()
                    .any(|a| a.nom == composant.nom && a.version == composant.version),
                "{id} : composant inattendu {composant:?}"
            );
        }
        attendus += compte.attendu.len();
        manques.extend(
            compte
                .attendu
                .iter()
                .filter(|a| {
                    !trouves
                        .iter()
                        .any(|c| c.nom == a.nom && c.version == a.version)
                })
                .map(|a| format!("{id} : {}", a.nom)),
        );
    }
    assert!(
        manques.len() * 10 <= attendus,
        "{} manqués sur {attendus} : {manques:?}",
        manques.len()
    );
    // React empaqueté n'est exposé nulle part : seul manque admis, sur 23 composants.
    assert_eq!(
        (attendus, manques),
        (23, vec!["media-sans-video : react".to_owned()])
    );
}

fn depuis_url(url: &str) -> Vec<(String, Option<String>)> {
    DetecteurStack::detecter(Observation {
        url: "https://www.exemple.fr/",
        en_tetes: &BTreeMap::new(),
        html: "",
        requetes: &[url.to_owned()],
    })
    .into_iter()
    .map(|c| (c.nom, c.version))
    .collect()
}

#[test]
fn une_url_ambigue_ne_donne_pas_de_version() {
    let jquery = vec![("jquery".to_owned(), None)];
    for url in [
        "https://www.exemple.fr/js/jquery.js?ver=3.7.1",
        "https://ajax.googleapis.com/ajax/libs/jquery/3/jquery.min.js",
        "https://cdn.jsdelivr.net/npm/jquery@3.7/dist/jquery.min.js",
        "https://unpkg.com/jquery@latest",
    ] {
        assert_eq!(depuis_url(url), jquery, "{url}");
    }
    // Fichiers voisins et empreintes de build : pas un composant reconnu.
    for url in [
        "https://www.exemple.fr/js/jquery.cookie.js",
        "https://www.exemple.fr/js/vue-3a9f1c.js",
        "https://autre.test/wp-content/x.png",
        "data:text/javascript,jquery.js",
        "https://unpkg.com/@popperjs",
    ] {
        assert_eq!(depuis_url(url), Vec::new(), "{url}");
    }
}

#[test]
fn un_sous_domaine_est_le_meme_site_et_deux_versions_sont_gardees() {
    assert_eq!(
        depuis_url("https://static.exemple.fr/wp-content/a.png"),
        vec![("wordpress".to_owned(), None)]
    );
    let trouves = DetecteurStack::detecter(Observation {
        url: "https://www.exemple.fr/",
        en_tetes: &BTreeMap::new(),
        html: "<script src=\"/jquery-1.12.4.js\"></script><script src=\"/jquery.js\"></script>",
        requetes: &["https://code.jquery.com/jquery-3.7.1.min.js".to_owned()],
    });
    let versions: Vec<_> = trouves.iter().map(|c| c.version.as_deref()).collect();
    assert_eq!(versions, [Some("1.12.4"), Some("3.7.1")]);
}
