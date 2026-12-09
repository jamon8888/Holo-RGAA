//! Lecture d'un enregistrement SPF selon la grammaire de la RFC 7208 §12.

use std::net::{Ipv4Addr, Ipv6Addr};

const LETTRES: &str = "slodiphcrtv";

/// Ce qu'un enregistrement syntaxiquement valide dit au contrôleur.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Spf {
    /// Qualificatif du premier `all` ; les termes suivants sont ignorés (§5.1).
    pub final_all: Option<char>,
    /// Un `redirect` sera évalué (il est ignoré dès qu'un `all` existe, §6.1).
    pub redirect: bool,
    /// Termes évalués qui provoquent une recherche DNS (§4.6.4), dans cet enregistrement seul.
    pub recherches: u32,
    /// `include` ou `redirect` évalué : d'autres recherches existent hors de la collecte.
    pub imbrique: bool,
}

pub(crate) fn analyser(enregistrement: &str) -> Result<Spf, String> {
    let mut termes = enregistrement.split(' ').filter(|t| !t.is_empty());
    if !termes
        .next()
        .is_some_and(|v| v.eq_ignore_ascii_case("v=spf1"))
    {
        return Err("version `v=spf1` absente".into());
    }
    let mut spf = Spf {
        final_all: None,
        redirect: false,
        recherches: 0,
        imbrique: false,
    };
    let (mut redirects, mut exps) = (0, 0);
    for terme in termes {
        // Un modificateur est `nom=valeur` ; un nom ne contient ni `:` ni `/` ni `%`.
        if let Some((nom, valeur)) = terme.split_once('=').filter(|(nom, _)| est_nom(nom)) {
            let valide = match nom.to_ascii_lowercase().as_str() {
                "redirect" => {
                    redirects += 1;
                    domain_spec(valeur)
                }
                "exp" => {
                    exps += 1;
                    domain_spec(valeur)
                }
                _ => macro_string(valeur, LETTRES).is_some(),
            };
            if !valide {
                return Err(format!("modificateur invalide : `{terme}`"));
            }
            continue;
        }
        let (qualificatif, mecanisme) = match terme.chars().next() {
            Some(q @ ('+' | '-' | '?' | '~')) => (q, &terme[1..]),
            _ => ('+', terme),
        };
        let nom = mecanisme.split([':', '/']).next().unwrap_or_default();
        let argument = &mecanisme[nom.len()..];
        let nom = nom.to_ascii_lowercase();
        if !mecanisme_valide(&nom, argument) {
            return Err(format!("mécanisme invalide : `{terme}`"));
        }
        if spf.final_all.is_some() {
            continue;
        }
        match nom.as_str() {
            "all" => spf.final_all = Some(qualificatif),
            "include" => {
                spf.recherches += 1;
                spf.imbrique = true;
            }
            "a" | "mx" | "ptr" | "exists" => spf.recherches += 1,
            _ => {}
        }
    }
    if redirects > 1 || exps > 1 {
        return Err("`redirect` et `exp` ne peuvent apparaître qu'une fois (§6)".into());
    }
    if redirects == 1 && spf.final_all.is_none() {
        spf.redirect = true;
        spf.imbrique = true;
        spf.recherches += 1;
    }
    Ok(spf)
}

fn mecanisme_valide(nom: &str, argument: &str) -> bool {
    let domaine = |a: &str| a.strip_prefix(':').is_some_and(domain_spec);
    match nom {
        "all" => argument.is_empty(),
        "include" | "exists" => domaine(argument),
        "ptr" => argument.is_empty() || domaine(argument),
        "a" | "mx" => {
            // Le CIDR suit le dernier `}` : un `/` dans une macro est un délimiteur.
            let debut = argument.rfind('}').map_or(0, |i| i + 1);
            let (domaine_arg, cidr) = match argument[debut..].find('/') {
                Some(i) => argument.split_at(debut + i),
                None => (argument, ""),
            };
            (domaine_arg.is_empty() || domaine(domaine_arg)) && double_cidr(cidr)
        }
        "ip4" => reseau(argument, 32, |a| a.parse::<Ipv4Addr>().is_ok()),
        "ip6" => reseau(argument, 128, |a| a.parse::<Ipv6Addr>().is_ok()),
        _ => false,
    }
}

fn reseau(argument: &str, max: u8, adresse: impl Fn(&str) -> bool) -> bool {
    let Some(valeur) = argument.strip_prefix(':') else {
        return false;
    };
    match valeur.split_once('/') {
        Some((a, longueur)) => adresse(a) && cidr(longueur, max),
        None => adresse(valeur),
    }
}

fn cidr(longueur: &str, max: u8) -> bool {
    !longueur.is_empty()
        && longueur.bytes().all(|b| b.is_ascii_digit())
        && (longueur == "0" || !longueur.starts_with('0'))
        && longueur.parse::<u8>().is_ok_and(|n| n <= max)
}

/// `[ "/" 0-32 ] [ "//" 0-128 ]` (§12 `dual-cidr-length`).
fn double_cidr(valeur: &str) -> bool {
    let (v4, v6) = match valeur.split_once("//") {
        Some((v4, v6)) => (v4, Some(v6)),
        None => (valeur, None),
    };
    (v4.is_empty() || v4.strip_prefix('/').is_some_and(|n| cidr(n, 32)))
        && v6.map_or(true, |n| cidr(n, 128))
}

fn est_nom(nom: &str) -> bool {
    nom.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && nom
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// `domain-spec = macro-string domain-end`, `domain-end = "." toplabel ["."] / macro-expand`.
fn domain_spec(valeur: &str) -> bool {
    // `c`, `r` et `t` sont réservées au texte `exp` (§7.2).
    let Some(finit_par_macro) = macro_string(valeur, "slodiphv") else {
        return false;
    };
    finit_par_macro
        || valeur
            .strip_suffix('.')
            .unwrap_or(valeur)
            .rsplit_once('.')
            .is_some_and(|(_, etiquette)| toplabel(etiquette))
}

fn toplabel(etiquette: &str) -> bool {
    let alnum = |c: char| c.is_ascii_alphanumeric();
    etiquette.chars().all(|c| alnum(c) || c == '-')
        && etiquette.chars().next().is_some_and(alnum)
        && etiquette.chars().last().is_some_and(alnum)
        && etiquette
            .chars()
            .any(|c| c.is_ascii_alphabetic() || c == '-')
}

/// `Some(true)` si la chaîne est valide et finit par une expansion de macro.
fn macro_string(valeur: &str, lettres: &str) -> Option<bool> {
    let octets = valeur.as_bytes();
    let (mut i, mut finit_par_macro) = (0, false);
    while i < octets.len() {
        match octets[i] {
            b'%' => match octets.get(i + 1) {
                Some(b'%' | b'_' | b'-') => i += 2,
                Some(b'{') => {
                    let fin = valeur[i + 2..].find('}')?;
                    if !expansion(&valeur[i + 2..i + 2 + fin], lettres) {
                        return None;
                    }
                    i += fin + 3;
                }
                _ => return None,
            },
            0x21..=0x24 | 0x26..=0x7E => {
                i += 1;
                finit_par_macro = false;
                continue;
            }
            _ => return None,
        }
        finit_par_macro = true;
    }
    Some(finit_par_macro)
}

/// `macro-letter transformers *delimiter`.
fn expansion(contenu: &str, lettres: &str) -> bool {
    let mut caracteres = contenu.chars();
    let lettre = caracteres
        .next()
        .is_some_and(|l| lettres.contains(l.to_ascii_lowercase()));
    let reste = caracteres
        .as_str()
        .trim_start_matches(|c: char| c.is_ascii_digit());
    let reste = reste.strip_prefix(['r', 'R']).unwrap_or(reste);
    lettre && reste.chars().all(|c| ".-+,/_=".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enregistrements_valides() {
        for valide in [
            "v=spf1 -all",
            "V=SPF1 mx a:mail.exemple.fr/24 ip4:192.0.2.0/24 ip6:2001:db8::/32 ~all",
            "v=spf1 include:_spf.exemple.com redirect=exemple.org",
            "v=spf1 exists:%{i}._spf.%{d}.exemple.fr -all",
            "v=spf1 a/24//64 mx//64 ptr ?all  ",
            "v=spf1 inconnu=%{d}.x +all",
        ] {
            assert!(analyser(valide).is_ok(), "{valide}");
        }
    }

    #[test]
    fn enregistrements_invalides() {
        for invalide in [
            "v=spf1 foo -all",
            "v=spf1 ip4:300.1.1.1 -all",
            "v=spf1 ip4:192.0.2.0/33 -all",
            "v=spf1 include -all",
            "v=spf1 include:exemple -all",
            "v=spf1 all:x",
            "v=spf1 redirect=a.fr redirect=b.fr",
            "v=spf1\t-all",
            "v=spf1 a:%{q}.fr -all",
            "v=spf1 exists:%{c}.exemple.com -all",
            "v=spf1 include:%{R}.exemple.com -all",
            "v=spf1 redirect=%{t}.exemple.com",
            "v=spf1 -",
        ] {
            assert!(analyser(invalide).is_err(), "{invalide}");
        }
    }

    #[test]
    fn recherches_dns_comptees_jusqu_a_all() {
        let spf = analyser("v=spf1 a mx ip4:192.0.2.1 include:x.fr -all mx ptr").unwrap();
        assert_eq!(
            (spf.final_all, spf.recherches, spf.imbrique),
            (Some('-'), 3, true)
        );
        let spf = analyser("v=spf1 a redirect=x.fr").unwrap();
        assert_eq!(
            (spf.final_all, spf.redirect, spf.recherches),
            (None, true, 2)
        );
        // Un `redirect` est ignoré en présence de `all`, quel que soit l'ordre (§6.1).
        let spf = analyser("v=spf1 redirect=x.fr ~all").unwrap();
        assert_eq!(
            (spf.final_all, spf.redirect, spf.recherches),
            (Some('~'), false, 0)
        );
    }
}
