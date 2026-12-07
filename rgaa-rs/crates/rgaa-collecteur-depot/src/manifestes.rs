//! Lecture des manifestes et lockfiles Cargo, npm, composer, Maven et pip.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value as Json;
use toml::Value as Toml;

use crate::inventaire::{lacune, Dependance, Ecosysteme, Lacune, Origine, SourceVersion};

type Textes = BTreeMap<String, String>;

pub(crate) fn est_reconnu(nom: &str) -> bool {
    matches!(
        nom,
        "Cargo.toml"
            | "Cargo.lock"
            | "package.json"
            | "package-lock.json"
            | "npm-shrinkwrap.json"
            | "composer.json"
            | "composer.lock"
            | "pom.xml"
            | "pyproject.toml"
    ) || est_requirements(nom)
}

fn est_requirements(nom: &str) -> bool {
    nom.starts_with("requirements") && nom.ends_with(".txt")
}

/// `("a/b/", "Cargo.toml")` pour `a/b/Cargo.toml`.
fn decouper(chemin: &str) -> (&str, &str) {
    chemin.split_at(chemin.rfind('/').map_or(0, |i| i + 1))
}

/// Le dossier puis ses ancêtres, jusqu'à la racine (`""`).
fn ancetres(dossier: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(dossier), |d| {
        (!d.is_empty()).then(|| decouper(&d[..d.len() - 1]).0)
    })
}

/// Retire identifiants et paramètres d'une URL : aucun jeton dans l'inventaire (F-CPT-6).
fn sans_secret(valeur: &str) -> String {
    let Some((schema, reste)) = valeur.split_once("://") else {
        return valeur.to_string();
    };
    let reste = reste.split(['?', ' ']).next().unwrap_or_default();
    let fin_hote = reste.find(['/', '#']).unwrap_or(reste.len());
    let debut = reste[..fin_hote].rfind('@').map_or(0, |i| i + 1);
    format!("{schema}://{}", &reste[debut..])
}

fn directe(
    ecosysteme: Ecosysteme,
    nom: &str,
    contrainte: Option<&str>,
    portee: &str,
    manifeste: &str,
) -> Dependance {
    Dependance {
        ecosysteme,
        nom: sans_secret(nom),
        version: None,
        manifeste: manifeste.to_string(),
        portee: portee.to_string(),
        directe: true,
        contrainte: contrainte.map(sans_secret),
        source_version: None,
        origine: Origine::Registre,
    }
}

fn verrouillee(
    ecosysteme: Ecosysteme,
    nom: &str,
    version: &str,
    verrou: &str,
    origine: Origine,
) -> Dependance {
    Dependance {
        ecosysteme,
        nom: nom.to_string(),
        version: Some(sans_secret(version)),
        manifeste: verrou.to_string(),
        portee: String::new(),
        directe: false,
        contrainte: None,
        source_version: Some(SourceVersion::Verrou),
        origine,
    }
}

fn resoudre(dependance: &mut Dependance, version: &str, origine: Origine) {
    dependance.version = Some(sans_secret(version));
    dependance.source_version = Some(SourceVersion::Verrou);
    dependance.origine = origine;
}

fn epingler(dependance: &mut Dependance, version: Option<&str>) {
    if let Some(version) = version {
        dependance.version = Some(version.to_string());
        dependance.source_version = Some(SourceVersion::Epinglage);
    }
}

/// Un lockfile liste aussi les dépendances directes : on ne les répète pas comme transitives.
fn ajouter_transitives(directes: &mut Vec<Dependance>, verrouillees: Vec<Dependance>) {
    let vues: BTreeSet<_> = directes
        .iter()
        .filter(|d| d.source_version == Some(SourceVersion::Verrou))
        .map(|d| (d.ecosysteme, d.nom.clone(), d.version.clone(), d.origine))
        .collect();
    directes.extend(
        verrouillees.into_iter().filter(|d| {
            !vues.contains(&(d.ecosysteme, d.nom.clone(), d.version.clone(), d.origine))
        }),
    );
}

pub(crate) fn analyser(textes: &Textes, lacunes: &mut Vec<Lacune>) -> Vec<Dependance> {
    let mut tomls = BTreeMap::new();
    let mut jsons = BTreeMap::new();
    let mut dependances = Vec::new();
    // Un index privé déclaré dans un fichier vaut pour tout le dépôt : les inclusions et les
    // fichiers voisins ne le répètent pas.
    let index_prive = textes
        .iter()
        .filter(|(c, _)| est_requirements(decouper(c).1))
        .any(|(_, t)| declare_index(t));

    for (chemin, texte) in textes {
        let (_, nom) = decouper(chemin);
        let erreur = if nom.ends_with(".json") || nom == "composer.lock" {
            serde_json::from_str::<Json>(texte)
                .map(|v| drop(jsons.insert(chemin.as_str(), v)))
                .err()
                .map(|e| e.to_string())
        } else if nom.ends_with(".toml") || nom == "Cargo.lock" {
            toml::from_str::<Toml>(texte)
                .map(|v| drop(tomls.insert(chemin.as_str(), v)))
                .err()
                .map(|e| e.message().to_string())
        } else if nom == "pom.xml" {
            None
        } else {
            requirements(
                chemin,
                texte,
                &mut dependances,
                lacunes,
                index_prive,
                textes,
            );
            None
        };
        if let Some(erreur) = erreur {
            lacunes.push(lacune(chemin, format!("illisible: {erreur}")));
        }
    }

    cargo(&tomls, &mut dependances);
    npm(&jsons, &mut dependances);
    composer(&jsons, &mut dependances);
    maven(textes, &mut dependances, lacunes);
    for (chemin, valeur) in &tomls {
        if decouper(chemin).1 == "pyproject.toml" {
            pyproject(chemin, valeur, &mut dependances);
        }
    }
    dependances
}

// --- Cargo ---

const SECTIONS_CARGO: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

fn paquets_cargo(verrou: &Toml) -> &[Toml] {
    verrou
        .get("package")
        .and_then(Toml::as_array)
        .map_or(&[], Vec::as_slice)
}

fn texte<'a>(valeur: &'a Toml, cle: &str) -> Option<&'a str> {
    valeur.get(cle).and_then(Toml::as_str)
}

fn origine_cargo(paquet: &Toml) -> Origine {
    match texte(paquet, "source") {
        Some(s)
            if s == "registry+https://github.com/rust-lang/crates.io-index"
                || s == "sparse+https://index.crates.io/" =>
        {
            Origine::Registre
        }
        _ => Origine::Autre,
    }
}

fn cargo(tomls: &BTreeMap<&str, Toml>, dependances: &mut Vec<Dependance>) {
    let mut membres = BTreeSet::new();
    for (chemin, manifeste) in tomls {
        let (dossier, nom) = decouper(chemin);
        if nom != "Cargo.toml" {
            continue;
        }
        let paquet = manifeste.get("package").and_then(|p| texte(p, "name"));
        membres.extend(paquet);

        // Le lockfile le plus proche qui connaît ce paquet (cas d'un workspace).
        let verrou = ancetres(dossier).find_map(|d| {
            let verrou = tomls.get(format!("{d}Cargo.lock").as_str())?;
            let connu = d == dossier
                || paquets_cargo(verrou)
                    .iter()
                    .any(|p| p.get("source").is_none() && texte(p, "name") == paquet);
            connu.then_some(verrou)
        });
        let partagees = ancetres(dossier).find_map(|d| {
            tomls
                .get(format!("{d}Cargo.toml").as_str())?
                .get("workspace")
        });

        let cibles = manifeste
            .get("target")
            .and_then(Toml::as_table)
            .into_iter()
            .flat_map(|t| t.values());
        for table in std::iter::once(manifeste).chain(cibles) {
            for section in SECTIONS_CARGO {
                let Some(entrees) = table.get(section).and_then(Toml::as_table) else {
                    continue;
                };
                for (cle, valeur) in entrees {
                    let valeur = if valeur.get("workspace").is_some() {
                        partagees
                            .and_then(|w| w.get("dependencies")?.get(cle))
                            .unwrap_or(valeur)
                    } else {
                        valeur
                    };
                    let reel = texte(valeur, "package").unwrap_or(cle);
                    let contrainte = valeur.as_str().or_else(|| texte(valeur, "version"));
                    let mut dependance =
                        directe(Ecosysteme::Cargo, reel, contrainte, section, chemin);
                    if ["path", "git", "registry"]
                        .iter()
                        .any(|c| valeur.get(c).is_some())
                    {
                        dependance.origine = Origine::Autre;
                    }
                    if let Some(trouve) = verrou.and_then(|v| paquet_resolu(v, paquet, reel)) {
                        if let Some(version) = texte(trouve, "version") {
                            resoudre(&mut dependance, version, origine_cargo(trouve));
                        }
                    }
                    dependances.push(dependance);
                }
            }
        }
    }

    for (chemin, verrou) in tomls {
        if decouper(chemin).1 != "Cargo.lock" {
            continue;
        }
        let verrouillees = paquets_cargo(verrou)
            .iter()
            .filter_map(|p| {
                let (nom, version) = (texte(p, "name")?, texte(p, "version")?);
                let membre = p.get("source").is_none() && membres.contains(nom);
                (!membre)
                    .then(|| verrouillee(Ecosysteme::Cargo, nom, version, chemin, origine_cargo(p)))
            })
            .collect();
        ajouter_transitives(dependances, verrouillees);
    }
}

/// La liste `dependencies` du membre départage deux versions d'une même crate.
fn paquet_resolu<'a>(verrou: &'a Toml, membre: Option<&str>, nom: &str) -> Option<&'a Toml> {
    let paquets = paquets_cargo(verrou);
    let versions: Vec<&str> = paquets
        .iter()
        .filter(|p| p.get("source").is_none() && texte(p, "name") == membre)
        .filter_map(|p| p.get("dependencies").and_then(Toml::as_array))
        .flatten()
        .filter_map(Toml::as_str)
        .filter_map(|d| {
            let mut mots = d.split(' ');
            (mots.next() == Some(nom)).then(|| mots.next())?
        })
        .collect();
    let mut candidats = paquets.iter().filter(|p| {
        texte(p, "name") == Some(nom)
            && match versions.as_slice() {
                [seule] => texte(p, "version") == Some(seule),
                _ => true,
            }
    });
    let premier = candidats.next()?;
    candidats.next().is_none().then_some(premier)
}

// --- npm ---

const SECTIONS_NPM: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "optionalDependencies",
    "peerDependencies",
];

fn origine_npm(entree: &Json) -> Origine {
    match entree.get("resolved").and_then(Json::as_str) {
        Some(url) if url.starts_with("https://registry.npmjs.org/") => Origine::Registre,
        _ => Origine::Autre,
    }
}

fn verrou_npm<'a>(jsons: &'a BTreeMap<&str, Json>, dossier: &str) -> Option<&'a Json> {
    ["npm-shrinkwrap.json", "package-lock.json"]
        .iter()
        .find_map(|n| jsons.get(format!("{dossier}{n}").as_str()))
}

fn npm(jsons: &BTreeMap<&str, Json>, dependances: &mut Vec<Dependance>) {
    for (chemin, manifeste) in jsons {
        let (dossier, nom) = decouper(chemin);
        if nom != "package.json" {
            continue;
        }
        // Verrou du dossier, ou verrou racine qui déclare ce paquet comme espace de travail.
        let verrou = ancetres(dossier).find_map(|d| {
            let verrou = verrou_npm(jsons, d)?;
            let interne = dossier[d.len()..].trim_end_matches('/');
            let connu = interne.is_empty() || verrou.get("packages")?.get(interne).is_some();
            connu.then_some((verrou, interne))
        });
        for section in SECTIONS_NPM {
            let Some(entrees) = manifeste.get(section).and_then(Json::as_object) else {
                continue;
            };
            for (alias, contrainte) in entrees {
                let contrainte = contrainte.as_str().unwrap_or_default();
                let reel = contrainte
                    .strip_prefix("npm:")
                    .map(|c| c.rsplit_once('@').map_or(c, |(n, _)| n))
                    .filter(|n| !n.is_empty())
                    .unwrap_or(alias);
                let mut dependance =
                    directe(Ecosysteme::Npm, reel, Some(contrainte), section, chemin);
                if contrainte.contains(['/', ':']) && !contrainte.starts_with("npm:") {
                    dependance.origine = Origine::Autre;
                } else {
                    epingler(&mut dependance, Some(contrainte).filter(|c| est_exacte(c)));
                }
                if let Some(entree) = verrou.and_then(|(v, interne)| entree_npm(v, interne, alias))
                {
                    if entree.get("link").is_some() {
                        dependance.origine = Origine::Autre;
                    } else if let Some(version) = entree.get("version").and_then(Json::as_str) {
                        resoudre(&mut dependance, version, origine_npm(entree));
                    }
                }
                dependances.push(dependance);
            }
        }
    }

    for (chemin, verrou) in jsons {
        let (dossier, nom) = decouper(chemin);
        let masque = nom == "package-lock.json"
            && jsons.contains_key(format!("{dossier}npm-shrinkwrap.json").as_str());
        if !matches!(nom, "package-lock.json" | "npm-shrinkwrap.json") || masque {
            continue;
        }
        let mut verrouillees = Vec::new();
        if let Some(paquets) = verrou.get("packages").and_then(Json::as_object) {
            for (cle, entree) in paquets {
                let Some((_, installe)) = cle.rsplit_once("node_modules/") else {
                    continue;
                };
                let nom = entree
                    .get("name")
                    .and_then(Json::as_str)
                    .unwrap_or(installe);
                if let Some(version) = entree.get("version").and_then(Json::as_str) {
                    let origine = origine_npm(entree);
                    verrouillees.push(verrouillee(Ecosysteme::Npm, nom, version, chemin, origine));
                }
            }
        } else {
            arbre_v1(verrou, chemin, &mut verrouillees);
        }
        ajouter_transitives(dependances, verrouillees);
    }
}

fn entree_npm<'a>(verrou: &'a Json, interne: &str, alias: &str) -> Option<&'a Json> {
    match verrou.get("packages") {
        Some(paquets) => paquets
            .get(format!("{interne}/node_modules/{alias}").trim_start_matches('/'))
            .or_else(|| paquets.get(format!("node_modules/{alias}"))),
        None => verrou.get("dependencies")?.get(alias),
    }
}

/// `lockfileVersion` 1 : arbre `dependencies` imbriqué.
fn arbre_v1(noeud: &Json, chemin: &str, sortie: &mut Vec<Dependance>) {
    let Some(entrees) = noeud.get("dependencies").and_then(Json::as_object) else {
        return;
    };
    for (nom, entree) in entrees {
        if let Some(version) = entree.get("version").and_then(Json::as_str) {
            let origine = origine_npm(entree);
            sortie.push(verrouillee(Ecosysteme::Npm, nom, version, chemin, origine));
        }
        arbre_v1(entree, chemin, sortie);
    }
}

// --- composer ---

fn composer(jsons: &BTreeMap<&str, Json>, dependances: &mut Vec<Dependance>) {
    let paquets = |verrou: &'_ Json| -> Vec<(String, String, Origine)> {
        ["packages", "packages-dev"]
            .iter()
            .filter_map(|s| verrou.get(s).and_then(Json::as_array))
            .flatten()
            .filter_map(|p| {
                let nom = p.get("name")?.as_str()?.to_lowercase();
                let version = p.get("version")?.as_str()?;
                let version = version.strip_prefix('v').unwrap_or(version);
                let packagist = p
                    .get("notification-url")
                    .and_then(Json::as_str)
                    .is_some_and(|u| u.starts_with("https://packagist.org/"));
                let origine = if packagist {
                    Origine::Registre
                } else {
                    Origine::Autre
                };
                Some((nom, version.to_string(), origine))
            })
            .collect()
    };
    for (chemin, manifeste) in jsons {
        let (dossier, nom) = decouper(chemin);
        if nom != "composer.json" {
            continue;
        }
        let verrouilles = jsons
            .get(format!("{dossier}composer.lock").as_str())
            .map(paquets)
            .unwrap_or_default();
        for section in ["require", "require-dev"] {
            let Some(entrees) = manifeste.get(section).and_then(Json::as_object) else {
                continue;
            };
            for (nom, contrainte) in entrees {
                let nom = nom.to_lowercase();
                let contrainte = contrainte.as_str();
                let mut dependance =
                    directe(Ecosysteme::Composer, &nom, contrainte, section, chemin);
                // `php`, `ext-*` : exigences de plateforme, pas des paquets Packagist.
                if !nom.contains('/') {
                    dependance.origine = Origine::Autre;
                    epingler(&mut dependance, contrainte.filter(|c| est_exacte(c)));
                }
                if let Some((_, version, origine)) = verrouilles.iter().find(|p| p.0 == nom) {
                    resoudre(&mut dependance, version, *origine);
                }
                dependances.push(dependance);
            }
        }
    }
    for (chemin, verrou) in jsons {
        if decouper(chemin).1 == "composer.lock" {
            let verrouillees = paquets(verrou)
                .iter()
                .map(|(n, v, o)| verrouillee(Ecosysteme::Composer, n, v, chemin, *o))
                .collect();
            ajouter_transitives(dependances, verrouillees);
        }
    }
}

/// Version complète sans opérateur : `8.2.1`, mais ni `^8.2`, ni `8.2`, ni `8.2.*`.
fn est_exacte(contrainte: &str) -> bool {
    let segments: Vec<&str> = contrainte.split('.').collect();
    segments.len() >= 3
        && segments
            .iter()
            .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

// --- Maven ---

fn enfant<'a, 'i>(noeud: roxmltree::Node<'a, 'i>, nom: &str) -> Option<roxmltree::Node<'a, 'i>> {
    noeud.children().find(|n| n.tag_name().name() == nom)
}

fn valeur<'a>(noeud: roxmltree::Node<'a, '_>, nom: &str) -> Option<&'a str> {
    enfant(noeud, nom)?.text().map(str::trim)
}

fn liste<'a, 'i>(
    noeud: roxmltree::Node<'a, 'i>,
    nom: &'static str,
) -> impl Iterator<Item = roxmltree::Node<'a, 'i>> {
    enfant(noeud, nom)
        .into_iter()
        .flat_map(|n| n.children().filter(|c| c.is_element()))
}

// shortcut: les propriétés héritées d'un POM parent ne sont pas résolues (version `None`,
// donc « à revoir ») ; résoudre la chaîne des parents le jour où un dépôt réel le demande.
fn maven(textes: &Textes, dependances: &mut Vec<Dependance>, lacunes: &mut Vec<Lacune>) {
    let mut documents = Vec::new();
    for (chemin, texte) in textes {
        if decouper(chemin).1 != "pom.xml" {
            continue;
        }
        match roxmltree::Document::parse(texte) {
            Ok(document) => documents.push((chemin, document)),
            Err(e) => lacunes.push(lacune(chemin, format!("illisible: {e}"))),
        }
    }
    // Les modules du dépôt ne sont pas des artefacts publics.
    let internes: BTreeSet<String> = documents
        .iter()
        .filter_map(|(_, d)| {
            let projet = d.root_element();
            let groupe = valeur(projet, "groupId")
                .or_else(|| valeur(enfant(projet, "parent")?, "groupId"))?;
            Some(format!("{groupe}:{}", valeur(projet, "artifactId")?))
        })
        .collect();

    for (chemin, document) in &documents {
        let projet = document.root_element();
        let parent = enfant(projet, "parent");
        let mut proprietes: HashMap<String, &str> = liste(projet, "properties")
            .filter_map(|p| Some((p.tag_name().name().to_string(), p.text()?.trim())))
            .collect();
        for cle in ["groupId", "version"] {
            if let Some(v) = valeur(projet, cle).or_else(|| valeur(parent?, cle)) {
                proprietes.insert(format!("project.{cle}"), v);
            }
        }
        // Un dépôt déclaré dans le POM peut servir des artefacts privés.
        let depots_declares = enfant(projet, "repositories").is_some();
        let interpoler = |brut: &str| -> String {
            brut.strip_prefix("${")
                .and_then(|c| c.strip_suffix('}'))
                .and_then(|c| proprietes.get(c))
                .map_or_else(|| brut.to_string(), |v| (*v).to_string())
        };
        let nom = |d: roxmltree::Node| {
            Some(format!(
                "{}:{}",
                interpoler(valeur(d, "groupId")?),
                interpoler(valeur(d, "artifactId")?)
            ))
        };
        let geres: Vec<_> = enfant(projet, "dependencyManagement")
            .into_iter()
            .flat_map(|g| liste(g, "dependencies"))
            .collect();
        let profils = liste(projet, "profiles").flat_map(|p| liste(p, "dependencies"));
        let declarees = liste(projet, "dependencies")
            .map(|d| (d, valeur(d, "scope").unwrap_or("compile")))
            .chain(profils.map(|d| (d, "profile")))
            .chain(
                geres
                    .iter()
                    .filter(|d| valeur(**d, "scope") == Some("import"))
                    .map(|d| (*d, "import")),
            )
            .chain(parent.map(|p| (p, "parent")));

        for (noeud, portee) in declarees {
            let Some(coordonnees) = nom(noeud) else {
                lacunes.push(lacune(chemin, "dépendance sans groupId ou artifactId"));
                continue;
            };
            let brute = valeur(noeud, "version").or_else(|| {
                geres
                    .iter()
                    .find(|g| nom(**g).as_ref() == Some(&coordonnees))
                    .and_then(|g| valeur(*g, "version"))
            });
            let mut dependance = directe(Ecosysteme::Maven, &coordonnees, brute, portee, chemin);
            if internes.contains(&coordonnees) || portee == "system" || depots_declares {
                dependance.origine = Origine::Autre;
            }
            let version = brute.map(interpoler).filter(|v| {
                !v.is_empty()
                    && !v.contains(['$', '[', '(', ','])
                    && !matches!(v.as_str(), "LATEST" | "RELEASE")
            });
            epingler(&mut dependance, version.as_deref());
            dependances.push(dependance);
        }
    }
}

// --- pip ---

/// Nom normalisé (PEP 503).
fn nom_pypi(nom: &str) -> String {
    nom.split(['-', '_', '.'])
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase()
}

/// Exigence PEP 508 : `nom[extras] spécificateur ; marqueur` ou `nom @ url`.
fn exigence(ligne: &str, portee: &str, manifeste: &str) -> Option<Dependance> {
    let fin = ligne
        .find(|c: char| !(c.is_ascii_alphanumeric() || "-_.".contains(c)))
        .unwrap_or(ligne.len());
    let (nom, reste) = ligne.split_at(fin);
    let reste = reste.trim_start();
    let reste = match reste.strip_prefix('[') {
        Some(extras) => extras.split_once(']')?.1.trim_start(),
        None => reste,
    };
    if nom.is_empty()
        || !(reste.is_empty() || reste.starts_with(['=', '<', '>', '~', '!', ';', '@', '(']))
    {
        return None;
    }
    if let Some(url) = reste.strip_prefix('@') {
        let mut dependance = directe(Ecosysteme::Pip, &nom_pypi(nom), None, portee, manifeste);
        dependance.contrainte = Some(sans_secret(url.trim()));
        dependance.origine = Origine::Autre;
        return Some(dependance);
    }
    let specification = reste
        .split(';')
        .next()
        .unwrap_or_default()
        .trim_matches(['(', ')', ' ']);
    let contrainte = (!specification.is_empty()).then_some(specification);
    let mut dependance = directe(
        Ecosysteme::Pip,
        &nom_pypi(nom),
        contrainte,
        portee,
        manifeste,
    );
    let exacte = specification
        .strip_prefix("==")
        .map(|v| v.trim_start_matches('=').trim())
        .filter(|v| !v.is_empty() && !v.contains([',', '*']));
    epingler(&mut dependance, exacte);
    Some(dependance)
}

/// `-i URL`, `-iURL`, `--index-url`, `--extra-index-url` : avec un index privé, on ne sait plus
/// ce qui vient de PyPI.
fn declare_index(texte: &str) -> bool {
    texte.lines().any(|l| {
        let l = l.trim_start();
        l.starts_with("-i") || l.starts_with("--index-url") || l.starts_with("--extra-index-url")
    })
}

fn requirements(
    chemin: &str,
    texte: &str,
    dependances: &mut Vec<Dependance>,
    lacunes: &mut Vec<Lacune>,
    index_prive: bool,
    textes: &Textes,
) {
    let (dossier, portee) = decouper(chemin);
    let texte = texte.replace("\\\r\n", " ").replace("\\\n", " ");
    for ligne in texte.lines() {
        let ligne = ligne.split(" #").next().unwrap_or_default();
        let ligne = ligne.split(" --").next().unwrap_or_default().trim();
        if ligne.is_empty() || ligne.starts_with('#') {
            continue;
        }
        let inclusion = ["-r", "--requirement", "-c", "--constraint"]
            .iter()
            .find_map(|o| ligne.strip_prefix(o));
        if let Some(cible) = inclusion {
            let cible = cible.trim_start_matches('=').trim();
            // Une cible `requirements*.txt` déjà collectée est lue par le parcours du dépôt.
            let lue = textes.contains_key(&format!("{dossier}{}", cible.trim_start_matches("./")));
            if !est_requirements(decouper(cible).1) || cible.contains("..") || !lue {
                lacunes.push(lacune(
                    chemin,
                    format!("inclusion non suivie: {}", sans_secret(cible)),
                ));
            }
            continue;
        }
        let editable = ["-e", "--editable"]
            .iter()
            .find_map(|o| ligne.strip_prefix(o))
            .map(str::trim);
        if ligne.starts_with('-') && editable.is_none() {
            continue;
        }
        let ligne = editable.unwrap_or(ligne);
        let mut dependance = match exigence(ligne, portee, chemin) {
            Some(d) if editable.is_none() => d,
            // URL ou chemin local : listé tel quel, jamais envoyé à une base tierce.
            _ => {
                let mut d = directe(Ecosysteme::Pip, ligne, None, portee, chemin);
                d.origine = Origine::Autre;
                d
            }
        };
        if index_prive {
            dependance.origine = Origine::Autre;
        }
        dependances.push(dependance);
    }
}

fn pyproject(chemin: &str, manifeste: &Toml, dependances: &mut Vec<Dependance>) {
    let mut groupes: Vec<(String, &Toml)> = Vec::new();
    let projet = manifeste.get("project");
    if let Some(liste) = projet.and_then(|p| p.get("dependencies")) {
        groupes.push(("dependencies".into(), liste));
    }
    for (prefixe, table) in [
        (
            "optional",
            projet.and_then(|p| p.get("optional-dependencies")),
        ),
        ("group", manifeste.get("dependency-groups")),
    ] {
        for (groupe, liste) in table.and_then(Toml::as_table).into_iter().flatten() {
            groupes.push((format!("{prefixe}:{groupe}"), liste));
        }
    }
    for (portee, liste) in groupes {
        let lignes = liste
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Toml::as_str);
        dependances.extend(lignes.filter_map(|l| exigence(l.trim(), &portee, chemin)));
    }

    let Some(poetry) = manifeste.get("tool").and_then(|t| t.get("poetry")) else {
        return;
    };
    let mut tables: Vec<(String, &Toml)> = ["dependencies", "dev-dependencies"]
        .iter()
        .filter_map(|s| Some((format!("poetry:{s}"), poetry.get(s)?)))
        .collect();
    for (groupe, table) in poetry
        .get("group")
        .and_then(Toml::as_table)
        .into_iter()
        .flatten()
    {
        if let Some(table) = table.get("dependencies") {
            tables.push((format!("poetry:{groupe}"), table));
        }
    }
    for (portee, table) in tables {
        for (nom, valeur) in table.as_table().into_iter().flatten() {
            let contrainte = valeur.as_str().or_else(|| texte(valeur, "version"));
            let mut dependance =
                directe(Ecosysteme::Pip, &nom_pypi(nom), contrainte, &portee, chemin);
            let locale = ["path", "git", "url", "source"]
                .iter()
                .any(|c| valeur.get(c).is_some());
            if locale || nom == "python" {
                dependance.origine = Origine::Autre;
            }
            let exacte = contrainte
                .map(|c| c.trim_start_matches("==").trim())
                .filter(|c| est_exacte(c));
            epingler(&mut dependance, exacte);
            dependances.push(dependance);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aucun_secret_d_url_dans_l_inventaire() {
        for (entree, attendu) in [
            ("^1.2", "^1.2"),
            (
                "git+https://jeton@github.com/a/b.git#v1",
                "git+https://github.com/a/b.git#v1",
            ),
            ("https://u:p@w@hote/x.tgz?token=s", "https://hote/x.tgz"),
            ("git+ssh://git@hote/a.git@v2", "git+ssh://hote/a.git@v2"),
        ] {
            assert_eq!(sans_secret(entree), attendu);
        }
    }

    #[test]
    fn ancetres_remontent_jusqu_a_la_racine() {
        assert_eq!(ancetres("a/b/").collect::<Vec<_>>(), ["a/b/", "a/", ""]);
    }
}
