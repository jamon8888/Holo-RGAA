//! `robots.txt` selon la RFC 9309 (<https://www.rfc-editor.org/rfc/rfc9309>) : choix du groupe
//! (§2.2.1), règle la plus longue et `Allow` à égalité (§2.2.2), `*` et `$` (§2.2.3).

use std::fmt::Write;

/// L'issue pour un robot et un chemin, avec ce qui l'a décidée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub autorise: bool,
    /// Groupe appliqué : le jeton du robot, ou `*` ; `None` si aucun groupe ne le vise.
    pub groupe: Option<String>,
    /// Règle retenue, par exemple `Disallow: /prive` ; `None` si aucune ne correspond.
    pub regle: Option<String>,
}

#[derive(Default)]
struct Groupe {
    agents: Vec<String>,
    /// `(allow, motif)`.
    regles: Vec<(bool, String)>,
}

pub struct RobotsTxt {
    groupes: Vec<Groupe>,
}

impl RobotsTxt {
    pub fn lire(texte: &str) -> Self {
        let mut groupes: Vec<Groupe> = Vec::new();
        // Vrai tant que le dernier groupe n'a reçu que des lignes `user-agent`.
        let mut ouvert = false;
        for ligne in texte.trim_start_matches('\u{feff}').split(['\n', '\r']) {
            let ligne = ligne.split('#').next().unwrap_or_default();
            let Some((cle, valeur)) = ligne.split_once(':') else {
                continue;
            };
            let (cle, valeur) = (cle.trim().to_ascii_lowercase(), valeur.trim());
            match cle.as_str() {
                "user-agent" => {
                    if !ouvert {
                        groupes.push(Groupe::default());
                        ouvert = true;
                    }
                    if let Some(groupe) = groupes.last_mut() {
                        groupe.agents.push(jeton(valeur));
                    }
                }
                "allow" | "disallow" => {
                    // Même vide, une règle clôt la liste des `user-agent`.
                    ouvert = false;
                    if let Some(groupe) = groupes.last_mut() {
                        if !valeur.is_empty() {
                            groupe.regles.push((cle == "allow", valeur.to_owned()));
                        }
                    }
                }
                // `Sitemap`, `Crawl-delay`… ne coupent pas un groupe (§2.2.4).
                _ => {}
            }
        }
        Self { groupes }
    }

    /// `robot` est un jeton produit (`GPTBot`) ; `chemin` le chemin et la requête de l'URL.
    pub fn decider(&self, robot: &str, chemin: &str) -> Decision {
        let robot = robot.to_ascii_lowercase();
        // Le groupe qui nomme le robot l'emporte sur `*` ; tous ses groupes sont réunis.
        let groupe = [robot.as_str(), "*"].into_iter().find(|nom| {
            self.groupes
                .iter()
                .any(|g| g.agents.iter().any(|a| a == nom))
        });
        let regle = groupe.filter(|_| chemin != "/robots.txt").and_then(|nom| {
            // Un `*` ou un `$` de l'URL est un caractère, pas un joker.
            let chemin = normaliser(&chemin.replace('*', "%2A").replace('$', "%24"));
            self.groupes
                .iter()
                .filter(|g| g.agents.iter().any(|a| a == nom))
                .flat_map(|g| &g.regles)
                .map(|(allow, brut)| (normaliser(brut), *allow, brut))
                .filter(|(motif, ..)| correspond(motif, &chemin))
                .max_by_key(|(motif, allow, _)| (motif.len(), *allow))
        });
        Decision {
            autorise: !matches!(regle, Some((_, false, _))),
            groupe: groupe.map(str::to_owned),
            regle: regle.map(|(_, allow, brut)| {
                let verbe = if allow { "Allow" } else { "Disallow" };
                format!("{verbe}: {brut}")
            }),
        }
    }
}

/// `GPTBot/1.4` et `gptbot*` désignent `gptbot`, comme le fait Google
/// (<https://developers.google.com/crawling/docs/robots-txt/robots-txt-spec>). La comparaison
/// porte ensuite sur le jeton entier : un groupe `Applebot` ne vise pas `Applebot-Extended`.
fn jeton(valeur: &str) -> String {
    let premier = valeur
        .split(|c: char| c == '/' || c.is_whitespace())
        .next()
        .unwrap_or_default();
    if premier == "*" {
        return premier.to_owned();
    }
    premier.trim_end_matches('*').to_ascii_lowercase()
}

/// Forme de comparaison (§2.2.2) : octets hors ASCII encodés, `%XX` d'un caractère non
/// réservé décodé.
fn normaliser(texte: &str) -> String {
    let octets = texte.as_bytes();
    let mut sortie = String::with_capacity(octets.len());
    let mut i = 0;
    while i < octets.len() {
        let encode = (octets[i] == b'%')
            .then(|| octets.get(i + 1..i + 3))
            .flatten()
            .filter(|hexa| hexa.iter().all(u8::is_ascii_hexdigit))
            .and_then(|hexa| std::str::from_utf8(hexa).ok())
            .and_then(|hexa| u8::from_str_radix(hexa, 16).ok());
        let (octet, pas) = encode.map_or((octets[i], 1), |octet| (octet, 3));
        let en_clair = if pas == 1 {
            octet.is_ascii()
        } else {
            octet.is_ascii_alphanumeric() || b"-._~".contains(&octet)
        };
        if en_clair {
            sortie.push(char::from(octet));
        } else {
            // Écrire dans une `String` ne peut pas échouer.
            let _ = write!(sortie, "%{octet:02X}");
        }
        i += pas;
    }
    sortie
}

fn correspond(motif: &str, chemin: &str) -> bool {
    let (motif, ancre) = motif
        .strip_suffix('$')
        .map_or((motif, false), |m| (m, true));
    let mut parties = motif.split('*');
    // Le texte avant le premier `*` est un préfixe du chemin, jamais une sous-chaîne.
    let Some(mut reste) = chemin.strip_prefix(parties.next().unwrap_or_default()) else {
        return false;
    };
    let parties: Vec<&str> = parties.collect();
    let Some((derniere, milieu)) = parties.split_last() else {
        return !ancre || reste.is_empty();
    };
    for partie in milieu {
        let Some(position) = reste.find(partie) else {
            return false;
        };
        reste = &reste[position + partie.len()..];
    }
    // `$` ancre la dernière partie : la chercher en suffixe, pas à sa première occurrence.
    if ancre {
        reste.ends_with(derniere)
    } else {
        reste.contains(derniere)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn autorise(robots: &str, robot: &str, chemin: &str) -> bool {
        RobotsTxt::lire(robots).decider(robot, chemin).autorise
    }

    /// RFC 9309 §5.1.
    #[test]
    fn exemple_simple_de_la_rfc() {
        let robots = "User-Agent: *\nDisallow: *.gif$\nDisallow: /example/\nAllow: /publications/\n\n\
            User-Agent: foobot\nDisallow:/\nAllow:/example/page.html\nAllow:/example/allowed.gif\n\n\
            User-Agent: barbot\nUser-Agent: bazbot\nDisallow: /example/page.html\n\n\
            User-Agent: quxbot\n\nEOF\n";
        assert!(!autorise(robots, "autrebot", "/a.gif"));
        assert!(!autorise(robots, "autrebot", "/example/x"));
        assert!(autorise(robots, "autrebot", "/publications/x"));
        assert!(!autorise(robots, "FooBot", "/publications/x"));
        assert!(autorise(robots, "foobot", "/example/page.html"));
        assert!(autorise(robots, "foobot", "/example/allowed.gif"));
        for robot in ["barbot", "bazbot"] {
            assert!(!autorise(robots, robot, "/example/page.html"));
            assert!(autorise(robots, robot, "/example/x.gif"));
        }
        assert!(autorise(robots, "quxbot", "/example/x.gif"));
    }

    /// RFC 9309 §5.2 et §2.2.2 : le plus long gagne, `Allow` à égalité.
    #[test]
    fn regle_la_plus_longue() {
        let robots =
            "User-agent: a\nAllow: /example/page/\nDisallow: /example/page/disallowed.gif\n";
        assert!(!autorise(robots, "a", "/example/page/disallowed.gif"));
        assert!(autorise(robots, "a", "/example/page/autre.gif"));
        assert!(autorise(
            "User-agent: a\nDisallow: /p\nAllow: /p",
            "a",
            "/p"
        ));
        assert!(autorise(
            "User-agent: a\nAllow: /p\nDisallow: /p",
            "a",
            "/p"
        ));
    }

    #[test]
    fn decoupage_des_groupes() {
        // Une règle vide clôt le groupe : GPTBot ne rejoint pas le `*` qui suit.
        let robots = "User-agent: GPTBot\nDisallow:\n\nUser-agent: *\nDisallow: /\n";
        assert!(autorise(robots, "GPTBot", "/x"));
        assert!(!autorise(robots, "ClaudeBot", "/x"));
        // Lignes vides et `Sitemap` ne séparent pas deux `user-agent`.
        let robots = "User-agent: GPTBot\n\nSitemap: https://a.test/s.xml\r\nUser-agent: CCBot\rDisallow: /\n";
        assert!(!autorise(robots, "GPTBot", "/x"));
        assert!(!autorise(robots, "CCBot", "/x"));
        // Deux groupes du même robot sont réunis ; une règle hors groupe est ignorée.
        let robots =
            "Disallow: /\nUser-agent: a\nDisallow: /un\nUser-agent: b\nDisallow: /\nUser-agent: A\nDisallow: /deux\n";
        assert!(!autorise(robots, "a", "/un"));
        assert!(!autorise(robots, "a", "/deux"));
        assert!(autorise(robots, "a", "/trois"));
        assert!(autorise(robots, "c", "/un"));
        assert!(!autorise(
            "\u{feff}User-agent: *\nDisallow: / # tout",
            "a",
            "/"
        ));
        assert!(autorise("User-agent: *\nDisallow: /", "a", "/robots.txt"));
    }

    #[test]
    fn jeton_entier_sans_version() {
        let robots = "User-agent: Applebot\nDisallow: /\n";
        assert!(autorise(robots, "Applebot-Extended", "/x"));
        let robots = "User-agent: Claude\nDisallow: /\n";
        assert!(autorise(robots, "Claude-SearchBot", "/x"));
        assert!(!autorise(
            "User-agent: gptbot/1.4\nDisallow: /",
            "GPTBot",
            "/x"
        ));
        assert!(!autorise(
            "User-agent: GPTBot*\nDisallow: /",
            "GPTBot",
            "/x"
        ));
    }

    /// RFC 9309 §2.2.2 (figure 4) et §2.2.3 (figure 6).
    #[test]
    fn encodage_pour_cent() {
        let interdit = |motif: &str, chemin: &str| {
            !autorise(&format!("User-agent: *\nDisallow: {motif}"), "a", chemin)
        };
        assert!(interdit("/foo/bar/ツ", "/foo/bar/%E3%83%84"));
        assert!(interdit("/foo/bar/%e3%83%84", "/foo/bar/%E3%83%84"));
        assert!(interdit("/foo/bar/%62%61%7A", "/foo/bar/baz"));
        assert!(interdit("/foo/bar/baz", "/foo/bar/%62%61%7A"));
        assert!(interdit("/file-with-a-%2A.html", "/file-with-a-*.html"));
        assert!(interdit("/foo-%24", "/foo-$"));
        assert!(!interdit("/a%2Fb", "/a/b"));
        assert!(interdit("/100%é", "/100%%C3%A9"));
    }

    #[test]
    fn la_decision_cite_le_groupe_et_la_regle() {
        let robots = RobotsTxt::lire("User-agent: *\nDisallow: /prive\n");
        assert_eq!(
            robots.decider("GPTBot", "/prive/x"),
            Decision {
                autorise: false,
                groupe: Some("*".into()),
                regle: Some("Disallow: /prive".into()),
            }
        );
        assert_eq!(
            RobotsTxt::lire("").decider("GPTBot", "/"),
            Decision {
                autorise: true,
                groupe: None,
                regle: None,
            }
        );
    }
}
