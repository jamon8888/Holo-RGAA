//! Règles sur les en-têtes de la réponse finale.

use rgaa_collecteur_domaine::ReponseHttp;
use rgaa_core::CriterionStatus::{Fail, NeedsReview, Pass};

use crate::Issue;

fn valeurs<'a>(reponse: &'a ReponseHttp, nom: &str) -> &'a [String] {
    reponse.en_tetes.get(nom).map_or(&[], Vec::as_slice)
}

/// Les en-têtes d'une page d'erreur ou de blocage ne disent rien de la page visée.
fn page_non_observee(reponse: &ReponseHttp) -> Option<Issue> {
    (!(200..300).contains(&reponse.statut)).then(|| {
        Issue::new(
            NeedsReview,
            format!("statut HTTP {} : page non observée", reponse.statut),
        )
    })
}

pub(crate) fn hsts(reponse: &ReponseHttp, max_age_min: Option<u64>) -> Issue {
    if let Some(issue) = page_non_observee(reponse) {
        return issue;
    }
    if !reponse.url_finale.starts_with("https:") {
        return Issue::new(
            Fail,
            "réponse finale en HTTP : HSTS ne peut pas s'appliquer (RFC 6797 §8.1)",
        );
    }
    // RFC 6797 §8.1 : seul le premier en-tête est traité.
    let Some(valeur) = valeurs(reponse, "strict-transport-security").first() else {
        return Issue::new(Fail, "en-tête Strict-Transport-Security absent");
    };
    let issue = |statut, constat: String| Issue::new(statut, constat).avec([valeur.clone()]);
    let ages: Vec<&str> = valeur
        .split(';')
        .filter_map(|directive| {
            let (nom, age) = directive.split_once('=').unwrap_or((directive, ""));
            let age = age.trim();
            // Un guillemet non refermé rend l'en-tête invalide : seule une paire est retirée.
            let sans_guillemets = age.strip_prefix('"').and_then(|a| a.strip_suffix('"'));
            nom.trim()
                .eq_ignore_ascii_case("max-age")
                .then(|| sans_guillemets.unwrap_or(age))
        })
        .collect();
    let age = match ages.as_slice() {
        [age] if !age.is_empty() && age.bytes().all(|o| o.is_ascii_digit()) => {
            // Seul un dépassement de capacité peut encore échouer.
            age.parse().unwrap_or(u64::MAX)
        }
        _ => {
            return issue(
                Fail,
                "max-age absent, répété ou illisible : en-tête ignoré".into(),
            )
        }
    };
    match max_age_min {
        _ if age == 0 => issue(Fail, "max-age=0 désactive HSTS".into()),
        None => issue(NeedsReview, format!("max-age={age} ; aucun seuil fixé")),
        Some(min) if age < min => issue(Fail, format!("max-age={age}, inférieur à {min}")),
        Some(min) => issue(Pass, format!("max-age={age}, au moins {min}")),
    }
}

/// Directives des politiques imposées ; un en-tête peut en porter plusieurs (`,`).
fn politiques(reponse: &ReponseHttp) -> impl Iterator<Item = Vec<Vec<&str>>> {
    valeurs(reponse, "content-security-policy")
        .iter()
        .flat_map(|valeur| valeur.split(','))
        .map(|politique| {
            politique
                .split(';')
                .map(|d| d.split_ascii_whitespace().collect::<Vec<_>>())
                .filter(|d| !d.is_empty())
                .collect()
        })
        .filter(|politique: &Vec<_>| !politique.is_empty())
}

pub(crate) fn csp(reponse: &ReponseHttp) -> Issue {
    if let Some(issue) = page_non_observee(reponse) {
        return issue;
    }
    if politiques(reponse).next().is_some() {
        return Issue::new(Pass, "politique présente ; son contenu n'est pas jugé")
            .avec(valeurs(reponse, "content-security-policy").to_vec());
    }
    let suivi = valeurs(reponse, "content-security-policy-report-only");
    let constat = if suivi.is_empty() {
        "en-tête Content-Security-Policy absent (une politique en <meta> n'est pas observée)"
    } else {
        "politique en mode rapport seul : rien n'est imposé"
    };
    Issue::new(Fail, constat).avec(suivi.to_vec())
}

pub(crate) fn nosniff(reponse: &ReponseHttp) -> Issue {
    if let Some(issue) = page_non_observee(reponse) {
        return issue;
    }
    let lues = valeurs(reponse, "x-content-type-options");
    // Fetch : seule la première valeur de la liste compte.
    let premiere = lues.first().and_then(|v| v.split(',').next());
    let (statut, constat) = match premiere {
        Some(v) if v.trim().eq_ignore_ascii_case("nosniff") => (Pass, "nosniff"),
        Some(_) => (Fail, "X-Content-Type-Options ne vaut pas nosniff"),
        None => (Fail, "en-tête X-Content-Type-Options absent"),
    };
    Issue::new(statut, constat).avec(lues.to_vec())
}

/// `*`, `https:`, `https://*:*`, `*:443` : n'importe quel site peut encadrer.
fn toute_origine(source: &str) -> bool {
    let source = source.to_ascii_lowercase();
    let hote = match source.split_once("://") {
        Some(("http" | "https", reste)) => reste,
        Some(_) => return false,
        None if source == "http:" || source == "https:" => return true,
        None => &source,
    };
    // Seul le joker complet est sans restriction ; `*.exemple.fr` limite aux sous-domaines.
    hote.split([':', '/']).next().unwrap_or_default() == "*"
}

pub(crate) fn encadrement(reponse: &ReponseHttp) -> Issue {
    if let Some(issue) = page_non_observee(reponse) {
        return issue;
    }
    let ancetres: Vec<Vec<&str>> = politiques(reponse)
        .filter_map(|politique| {
            politique
                .into_iter()
                .find(|d| d[0].eq_ignore_ascii_case("frame-ancestors"))
        })
        .collect();
    let xfo = valeurs(reponse, "x-frame-options");
    // `frame-ancestors` fait ignorer X-Frame-Options.
    if !ancetres.is_empty() {
        let restreint = ancetres
            .iter()
            .any(|directive| !directive[1..].iter().any(|s| toute_origine(s)));
        let (statut, constat) = if restreint {
            (Pass, "frame-ancestors restreint l'encadrement")
        } else {
            (Fail, "frame-ancestors autorise toute origine")
        };
        return Issue::new(statut, constat).avec(ancetres.iter().map(|d| d.join(" ")));
    }
    // Algorithme HTML : des valeurs contradictoires dont une connue bloquent aussi.
    let mut lues: Vec<String> = xfo
        .iter()
        .flat_map(|v| v.split(','))
        .map(|v| v.trim().to_ascii_lowercase())
        .collect();
    lues.sort();
    lues.dedup();
    let protege = match lues.as_slice() {
        [seule] => seule == "deny" || seule == "sameorigin",
        plusieurs => plusieurs
            .iter()
            .any(|v| ["deny", "sameorigin", "allowall"].contains(&v.as_str())),
    };
    let (statut, constat) = if protege {
        (Pass, "X-Frame-Options restreint l'encadrement")
    } else if xfo.is_empty() {
        (Fail, "ni frame-ancestors ni X-Frame-Options")
    } else {
        (
            Fail,
            "valeur X-Frame-Options sans effet dans les navigateurs",
        )
    };
    Issue::new(statut, constat).avec(xfo.to_vec())
}

pub(crate) fn referrer_policy(
    reponse: &ReponseHttp,
    connues: &[String],
    a_revoir: &[String],
) -> Issue {
    if let Some(issue) = page_non_observee(reponse) {
        return issue;
    }
    let lues = valeurs(reponse, "referrer-policy");
    // La dernière valeur reconnue l'emporte.
    let retenue = lues
        .iter()
        .flat_map(|v| v.split(','))
        .filter_map(|v| connues.iter().find(|c| c.eq_ignore_ascii_case(v.trim())))
        .next_back();
    let (statut, constat) = match retenue {
        Some(v) if a_revoir.contains(v) => (NeedsReview, format!("politique {v} à justifier")),
        Some(v) => (Pass, format!("politique {v}")),
        None if lues.is_empty() => (
            Fail,
            "en-tête Referrer-Policy absent (une politique en <meta> n'est pas observée)".into(),
        ),
        None => (Fail, "aucune valeur reconnue".into()),
    };
    Issue::new(statut, constat).avec(lues.to_vec())
}

/// `produit/2`, `produit/v2` ou un numéro à points. `AmazonS3` n'est pas une version.
fn contient_version(valeur: &str) -> bool {
    valeur
        .as_bytes()
        .windows(3)
        .any(|f| f[0].is_ascii_digit() && f[1] == b'.' && f[2].is_ascii_digit())
        || valeur.split('/').skip(1).any(|suite| {
            suite
                .trim_start_matches(['v', 'V'])
                .starts_with(|c: char| c.is_ascii_digit())
        })
}

pub(crate) fn version_exposee(reponse: &ReponseHttp, noms: &[String]) -> Issue {
    let exposees: Vec<String> = noms
        .iter()
        .flat_map(|nom| {
            valeurs(reponse, &nom.to_ascii_lowercase())
                .iter()
                .filter(|v| contient_version(v))
                .map(move |v| format!("{nom}: {v}"))
        })
        .collect();
    // Une version lue reste exposée, même sur une page d'erreur.
    if !exposees.is_empty() {
        return Issue::new(Fail, "version exposée").avec(exposees);
    }
    page_non_observee(reponse)
        .unwrap_or_else(|| Issue::new(Pass, "aucun numéro de version dans les en-têtes lus"))
}

#[cfg(test)]
mod tests {
    use super::{contient_version, toute_origine};

    #[test]
    fn numeros_de_version() {
        for v in [
            "Apache/2.4.41 (Ubuntu)",
            "PHP/8",
            "Microsoft-IIS/10.0",
            "Phusion Passenger 6.0.4",
            "thing/v3",
        ] {
            assert!(contient_version(v), "{v}");
        }
        for v in ["nginx", "cloudflare", "AmazonS3", "ASP.NET", "Next.js", ""] {
            assert!(!contient_version(v), "{v}");
        }
    }

    #[test]
    fn origines_sans_restriction() {
        for source in [
            "*",
            "http:",
            "https:",
            "https://*",
            "HTTP://*:*",
            "*:",
            "*:443",
        ] {
            assert!(toute_origine(source), "{source}");
        }
        for source in [
            "https://exemple.fr",
            "https://*.exemple.fr",
            "*.exemple.fr",
            "data:",
            "https://exemple.fr:443",
        ] {
            assert!(!toute_origine(source), "{source}");
        }
    }
}
