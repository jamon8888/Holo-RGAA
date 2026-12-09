//! Détection de stack (F-CAR-3) : CMS, bibliothèques et versions exposées, lus dans les
//! en-têtes de la page, son HTML et les URL de la capture réseau (F-MES-1). C'est l'entrée de
//! l'obsolescence (F-AUD-4). Aucun accès réseau, aucun verdict.
//!
//! Une version n'est rapportée que si elle figure telle quelle dans la preuve du composant.
//! Le paramètre `?ver=` n'en est pas une : rien ne dit ce qu'il numérote.
//!
//! L'inventaire est un **minimum** (hc-01) : l'absence d'un composant ne prouve rien.

use std::collections::{BTreeMap, BTreeSet};

use lol_html::{element, rewrite_str, RewriteStrSettings};
use serde::{Deserialize, Serialize};
use url::Url;

/// Où la preuve a été lue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceStack {
    EnTete,
    Html,
    Reseau,
}

/// Un composant reconnu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Composant {
    /// Identifiant en minuscules, celui d'<https://endoflife.date> quand le produit y figure.
    /// Un paquet servi par un CDN et absent de la table des alias garde son nom publié.
    pub nom: String,
    /// Telle qu'écrite dans `preuve` ; peut être partielle (`Drupal 10`).
    pub version: Option<String>,
    pub source: SourceStack,
    /// En-tête (`server: nginx/1.24.0`), marqueur HTML ou URL, copié de l'observation.
    pub preuve: String,
}

/// Ce qui a été observé d'une page.
#[derive(Debug, Clone, Copy)]
pub struct Observation<'a> {
    /// URL finale de la page : elle résout les liens relatifs et borne « le même site ».
    pub url: &'a str,
    /// En-têtes du document, noms en minuscules ([`crate::ReponseHttp::en_tetes`]).
    pub en_tetes: &'a BTreeMap<String, Vec<String>>,
    pub html: &'a str,
    /// URL des requêtes abouties de la capture réseau.
    pub requetes: &'a [String],
}

/// Produits annoncés par `Server` et `X-Powered-By` sous la forme `produit/version`.
/// Sources : <https://nginx.org/en/docs/http/ngx_http_core_module.html#server_tokens>,
/// <https://httpd.apache.org/docs/2.4/mod/core.html#servertokens>,
/// <https://www.php.net/manual/en/ini.core.php#ini.expose-php>,
/// <https://expressjs.com/en/advanced/best-practice-security.html>,
/// <https://nextjs.org/docs/app/api-reference/config/next-config-js/poweredByHeader>.
const PRODUITS_SERVEUR: [(&str, &str); 10] = [
    ("nginx", "nginx"),
    ("openresty", "openresty"),
    ("apache", "apache-http-server"),
    ("microsoft-iis", "iis"),
    ("litespeed", "litespeed"),
    ("cloudflare", "cloudflare"),
    ("php", "php"),
    ("asp.net", "asp.net"),
    ("express", "express"),
    ("next.js", "nextjs"),
];

/// Début du contenu de `<meta name="generator">` (ou de `X-Generator`) ; la version, si elle
/// existe, suit le nom. Source : <https://html.spec.whatwg.org/multipage/semantics.html#meta-generator>.
const GENERATEURS: [(&str, &str); 12] = [
    ("WordPress", "wordpress"),
    ("WooCommerce", "woocommerce"),
    ("Drupal", "drupal"),
    ("Joomla!", "joomla"),
    ("TYPO3", "typo3"),
    ("SPIP", "spip"),
    ("PrestaShop", "prestashop"),
    ("MediaWiki", "mediawiki"),
    ("Ghost", "ghost"),
    ("Hugo", "hugo"),
    ("Gatsby", "gatsby"),
    ("Docusaurus", "docusaurus"),
];

/// Chemins propres à un produit, reconnus sur le seul site audité.
/// Sources : <https://github.com/WordPress/wordpress-develop/blob/trunk/src/wp-includes/default-constants.php>,
/// <https://github.com/drupal/drupal/blob/11.x/sites/default/default.settings.php>,
/// <https://nextjs.org/docs/app/api-reference/config/next-config-js/assetPrefix>,
/// <https://nuxt.com/docs/api/nuxt-config> (`buildAssetsDir`).
const CHEMINS: [(&str, &str); 5] = [
    ("/wp-content/", "wordpress"),
    ("/wp-includes/", "wordpress"),
    ("/sites/default/files/", "drupal"),
    ("/_next/static/", "nextjs"),
    ("/_nuxt/", "nuxt"),
];

/// Bibliothèques reconnues au nom de leur fichier : `nom.js` ou `nom-X.Y.Z.js`.
/// Source du nommage : <https://releases.jquery.com/>, <https://releases.jquery.com/ui/>.
const FICHIERS: [(&str, &str); 10] = [
    ("jquery", "jquery"),
    ("jquery-ui", "jquery-ui"),
    ("jquery-migrate", "jquery-migrate"),
    ("bootstrap", "bootstrap"),
    ("angular", "angularjs"),
    ("vue", "vue"),
    ("react", "react"),
    ("react-dom", "react-dom"),
    ("lodash", "lodash"),
    ("moment", "moment"),
];

/// Noms propres aux CDN. Source : `https://api.cdnjs.com/libraries/<nom>` et
/// <https://developers.google.com/speed/libraries>.
const ALIAS_CDN: [(&str, &str); 6] = [
    ("twitter-bootstrap", "bootstrap"),
    ("angular.js", "angularjs"),
    ("angular", "angularjs"),
    ("jqueryui", "jquery-ui"),
    ("moment.js", "moment"),
    ("lodash.js", "lodash"),
];

pub struct DetecteurStack;

impl DetecteurStack {
    /// Composants reconnus, triés par nom puis version. Une preuve versionnée écarte les
    /// preuves sans version du même composant ; deux versions différentes sont gardées.
    #[must_use]
    pub fn detecter(observation: Observation<'_>) -> Vec<Composant> {
        let mut trouves = Vec::new();
        let page = Url::parse(observation.url).ok();
        lire_en_tetes(observation.en_tetes, &mut trouves);
        lire_html(observation.html, page.as_ref(), &mut trouves);
        for requete in observation.requetes {
            lire_url(requete, page.as_ref(), SourceStack::Reseau, &mut trouves);
        }

        let mut retenus = BTreeMap::new();
        for composant in trouves {
            retenus
                .entry((composant.nom.clone(), composant.version.clone()))
                .or_insert(composant);
        }
        let versionnes: BTreeSet<String> = retenus
            .values()
            .filter(|c: &&Composant| c.version.is_some())
            .map(|c| c.nom.clone())
            .collect();
        retenus
            .into_values()
            .filter(|c| c.version.is_some() || !versionnes.contains(&c.nom))
            .collect()
    }
}

fn noter(
    trouves: &mut Vec<Composant>,
    nom: &str,
    version: Option<&str>,
    source: SourceStack,
    preuve: &str,
) {
    trouves.push(Composant {
        nom: nom.to_owned(),
        version: version.map(str::to_owned),
        source,
        preuve: preuve.to_owned(),
    });
}

/// La version écrite en tête de `texte`, sans la transformer.
fn version_lue(texte: &str) -> Option<&str> {
    let texte = texte.trim_start();
    let texte = texte.strip_prefix('v').unwrap_or(texte);
    let fin = texte
        .find(|c: char| !(c.is_ascii_alphanumeric() || ".-_+~".contains(c)))
        .unwrap_or(texte.len());
    let version = texte[..fin].trim_end_matches(['.', '-', '_']);
    version
        .starts_with(|c: char| c.is_ascii_digit())
        .then_some(version)
}

/// Dans une URL, seule une version `X.Y.Z` est exacte : `@5` ou `/3/` désignent une plage.
fn version_exacte(texte: &str) -> Option<&str> {
    let mut parties = texte.split('.');
    let numero = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    let (majeur, mineur, reste) = (parties.next()?, parties.next()?, parties.next()?);
    (numero(majeur) && numero(mineur) && reste.starts_with(|c: char| c.is_ascii_digit()))
        .then_some(texte)
}

fn generateur(contenu: &str) -> Option<(&'static str, Option<&str>)> {
    GENERATEURS.iter().find_map(|(prefixe, nom)| {
        let tete = contenu.get(..prefixe.len())?;
        let reste = &contenu[prefixe.len()..];
        (tete.eq_ignore_ascii_case(prefixe) && (reste.is_empty() || reste.starts_with([' ', ';'])))
            .then(|| (*nom, version_lue(reste)))
    })
}

fn lire_en_tetes(en_tetes: &BTreeMap<String, Vec<String>>, trouves: &mut Vec<Composant>) {
    for (en_tete, valeurs) in en_tetes {
        for valeur in valeurs {
            let preuve = format!("{en_tete}: {valeur}");
            let mut noter = |nom, version| {
                noter(trouves, nom, version, SourceStack::EnTete, &preuve);
            };
            match en_tete.as_str() {
                "server" | "x-powered-by" => {
                    for jeton in valeur.split([' ', ',']) {
                        let (produit, version) = match jeton.split_once('/') {
                            Some((produit, version)) => (produit, version_lue(version)),
                            None => (jeton, None),
                        };
                        if let Some((_, nom)) = PRODUITS_SERVEUR
                            .iter()
                            .find(|(p, _)| p.eq_ignore_ascii_case(produit))
                        {
                            noter(nom, version);
                        }
                    }
                }
                // https://github.com/drupal/drupal/blob/11.x/core/lib/Drupal/Core/EventSubscriber/ResponseGeneratorSubscriber.php
                "x-generator" => {
                    if let Some((nom, version)) = generateur(valeur) {
                        noter(nom, version);
                    }
                }
                // https://learn.microsoft.com/en-us/dotnet/api/system.web.configuration.httpruntimesection.enableversionheader
                "x-aspnet-version" => noter("asp.net", version_lue(valeur)),
                // https://github.com/urbanadventurer/WhatWeb/blob/d279d93042d034f3fd29d5a893d44ccc0595d3f8/plugins/spip.rb
                "composed-by" => {
                    if let Some(reste) = valeur.strip_prefix("SPIP ") {
                        noter("spip", version_lue(reste));
                    }
                }
                // https://github.com/WordPress/wordpress-develop/blob/trunk/src/wp-includes/rest-api.php
                "link" if valeur.contains("https://api.w.org/") => noter("wordpress", None),
                _ => {}
            }
        }
    }
}

fn lire_html(html: &str, page: Option<&Url>, trouves: &mut Vec<Composant>) {
    let handler = element!("*", |el| {
        let balise = el.tag_name();
        let attribut = |nom: &str| el.get_attribute(nom);
        if balise == "meta" && attribut("name").is_some_and(|n| n.eq_ignore_ascii_case("generator"))
        {
            if let Some(contenu) = attribut("content") {
                if let Some((nom, version)) = generateur(&contenu) {
                    let preuve = format!("meta generator: {contenu}");
                    noter(trouves, nom, version, SourceStack::Html, &preuve);
                }
            }
        }
        // https://github.com/angular/angular/blob/main/packages/core/src/render3/component_ref.ts
        if let Some(version) = attribut("ng-version") {
            let preuve = format!("ng-version=\"{version}\"");
            noter(
                trouves,
                "angular",
                version_lue(&version),
                SourceStack::Html,
                &preuve,
            );
        }
        // https://github.com/drupal/drupal/blob/11.x/core/lib/Drupal/Core/Form/FormBuilder.php
        if el.has_attribute("data-drupal-selector") {
            noter(
                trouves,
                "drupal",
                None,
                SourceStack::Html,
                "data-drupal-selector",
            );
        }
        // https://github.com/vercel/next.js/blob/canary/packages/next/src/pages/_document.tsx
        if balise == "script" && attribut("id").as_deref() == Some("__NEXT_DATA__") {
            noter(
                trouves,
                "nextjs",
                None,
                SourceStack::Html,
                "script id=\"__NEXT_DATA__\"",
            );
        }
        let rel = attribut("rel").unwrap_or_default().to_ascii_lowercase();
        let ressource = match balise.as_str() {
            "script" | "img" => attribut("src"),
            // Les autres `link` (canonical, alternate) désignent des pages, pas des ressources.
            "link" if rel.contains("stylesheet") || rel.contains("preload") => attribut("href"),
            "link" if rel == "https://api.w.org/" => {
                noter(
                    trouves,
                    "wordpress",
                    None,
                    SourceStack::Html,
                    "link rel=\"https://api.w.org/\"",
                );
                None
            }
            _ => None,
        };
        if let Some(ressource) = ressource {
            lire_url(&ressource, page, SourceStack::Html, trouves);
        }
        Ok(())
    });
    // Une page illisible en cours de route garde ce qui a été lu : l'inventaire est un minimum.
    let _ = rewrite_str(
        html,
        RewriteStrSettings {
            element_content_handlers: vec![handler],
            strict: false,
            ..RewriteStrSettings::new()
        },
    );
}

fn lire_url(brut: &str, page: Option<&Url>, source: SourceStack, trouves: &mut Vec<Composant>) {
    let Ok(url) = Url::options().base_url(page).parse(brut) else {
        return;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return;
    }
    let segments: Vec<&str> = url
        .path_segments()
        .map(Iterator::collect)
        .unwrap_or_default();
    let mut noter = |nom: &str, version: Option<&str>| {
        noter(trouves, nom, version, source, brut);
    };
    // Formes des CDN : https://www.jsdelivr.com/documentation, https://unpkg.com/,
    // https://developers.google.com/speed/libraries, https://api.cdnjs.com/libraries/jquery,
    // https://releases.jquery.com/ui/
    match (url.host_str().unwrap_or_default(), segments.as_slice()) {
        ("cdnjs.cloudflare.com" | "ajax.googleapis.com", ["ajax", "libs", nom, version, ..]) => {
            noter(alias(nom), version_exacte(version));
        }
        ("cdn.jsdelivr.net", ["npm", paquet @ ..]) | ("unpkg.com", paquet) => {
            let (portee, paquet) = match paquet {
                [portee, paquet, ..] if portee.starts_with('@') => (Some(portee), paquet),
                [paquet, ..] if !paquet.is_empty() && !paquet.starts_with('@') => (None, paquet),
                _ => return,
            };
            let (nom, version) = match paquet.split_once('@') {
                Some((nom, version)) => (nom, version_exacte(version)),
                None => (*paquet, None),
            };
            match portee {
                Some(portee) => noter(&format!("{portee}/{nom}"), version),
                None => noter(alias(nom), version),
            }
        }
        ("code.jquery.com", ["ui", version, ..]) => noter("jquery-ui", version_exacte(version)),
        (_, segments) => {
            if let Some((nom, version)) = segments.last().and_then(|f| fichier(f)) {
                noter(nom, version);
            }
            if page.is_some_and(|page| meme_site(&url, page)) {
                for (chemin, nom) in CHEMINS {
                    if url.path().contains(chemin) {
                        noter(nom, None);
                    }
                }
            }
        }
    }
}

fn alias(nom: &str) -> &str {
    ALIAS_CDN
        .iter()
        .find(|(publie, _)| *publie == nom)
        .map_or(nom, |(_, canonique)| canonique)
}

fn fichier(nom_fichier: &str) -> Option<(&'static str, Option<&str>)> {
    let mut base = nom_fichier
        .strip_suffix(".js")
        .or_else(|| nom_fichier.strip_suffix(".css"))?;
    while let Some(court) = [".min", ".slim", ".bundle", ".production", ".development"]
        .iter()
        .find_map(|suffixe| base.strip_suffix(suffixe))
    {
        base = court;
    }
    // `jquery-ui-1.13.2` : la version commence au premier tiret suivi d'un chiffre.
    let coupe = base
        .match_indices('-')
        .find(|(i, _)| base[i + 1..].starts_with(|c: char| c.is_ascii_digit()));
    let (racine, version) = match coupe {
        Some((i, _)) => (&base[..i], Some(version_exacte(&base[i + 1..])?)),
        None => (base, None),
    };
    FICHIERS
        .iter()
        .find(|(fichier, _)| *fichier == racine)
        .map(|(_, nom)| (*nom, version))
}

fn meme_site(ressource: &Url, page: &Url) -> bool {
    ressource.host_str() == page.host_str()
        || crate::domaine_enregistrable(ressource)
            .is_some_and(|domaine| Some(domaine) == crate::domaine_enregistrable(page))
}
