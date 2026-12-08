//! Fixtures pass / fail / non applicable par contrôle, sans aucun réseau.

use chrono::{DateTime, Utc};
use rgaa_audit_securite::{AuditeurSecurite, ErreurAudit, Referentiel, Verdict};
use rgaa_collecteur_domaine::{Certificat, Collecte, Lecture, Preuve, ReponseHttp};
use rgaa_core::CriterionStatus::{self, Fail, NeedsReview, NotApplicable, Pass};

fn date(texte: &str) -> DateTime<Utc> {
    texte.parse().unwrap()
}

fn certificat(hote: &str, pas_apres: &str, san: &[&str]) -> Lecture<Certificat> {
    Lecture::Lue(Certificat {
        hote: hote.into(),
        emetteur: "CN=Autorite de test".into(),
        pas_avant: date("2000-01-01T00:00:00Z"),
        pas_apres: date(pas_apres),
        san: san.iter().map(|s| (*s).into()).collect(),
    })
}

fn reponse(url: &str, statut: u16, en_tetes: &[(&str, &str)]) -> Lecture<ReponseHttp> {
    let mut lus = std::collections::BTreeMap::<String, Vec<String>>::new();
    for (nom, valeur) in en_tetes {
        lus.entry((*nom).into()).or_default().push((*valeur).into());
    }
    Lecture::Lue(ReponseHttp {
        url_finale: url.into(),
        statut,
        en_tetes: lus,
    })
}

fn page(en_tetes: &[(&str, &str)]) -> Lecture<ReponseHttp> {
    reponse("https://www.exemple.fr/", 200, en_tetes)
}

fn collecte(certificat: Lecture<Certificat>, http: Lecture<ReponseHttp>) -> Collecte {
    let preuve = Preuve {
        url: "https://www.exemple.fr/".into(),
        domaine: Some("exemple.fr".into()),
        resolveur: "test".into(),
        spf: Lecture::NonApplicable,
        dmarc: Lecture::NonApplicable,
        mx: Lecture::NonApplicable,
        certificat,
        http,
    };
    Collecte {
        sha256: preuve.sha256().unwrap(),
        preuve,
        collectee_le: date("2026-01-01T00:00:00Z"),
    }
}

fn bon_certificat() -> Lecture<Certificat> {
    certificat("www.exemple.fr", "2027-01-01T00:00:00Z", &["*.exemple.fr"])
}

fn auditer(referentiel: &Referentiel, c: &Collecte) -> Vec<Verdict> {
    let verdicts = AuditeurSecurite::auditer(referentiel, c).unwrap();
    assert_eq!(verdicts.len(), referentiel.controles.len());
    assert!(verdicts.iter().all(|v| v.empreinte_collecte == c.sha256));
    verdicts
}

fn verdict(c: &Collecte, id: &str) -> Verdict {
    auditer(&Referentiel::integre().unwrap(), c)
        .into_iter()
        .find(|v| v.controle == id)
        .unwrap()
}

fn entetes(id: &str, cas: &[(&[(&str, &str)], CriterionStatus)]) {
    for (en_tetes, attendu) in cas {
        let c = collecte(bon_certificat(), page(en_tetes));
        assert_eq!(verdict(&c, id).statut, *attendu, "{id} {en_tetes:?}");
    }
}

#[test]
fn hsts() {
    const H: &str = "strict-transport-security";
    entetes(
        "secu.hsts",
        &[
            (&[(H, "max-age=31536000; includeSubDomains")], Pass),
            (&[(H, "MAX-AGE=\"63072000\"")], Pass),
            (&[], Fail),
            (&[(H, "max-age=86400")], Fail),
            (&[(H, "max-age=0")], Fail),
            (&[(H, "includeSubDomains")], Fail),
            (&[(H, "max-age=\"63072000")], Fail),
            (&[(H, "max-age=63072000\"")], Fail),
            (&[(H, "max-age=1; max-age=63072000")], Fail),
            // Seul le premier en-tête compte.
            (&[(H, "max-age=0"), (H, "max-age=63072000")], Fail),
        ],
    );
    let en_http = collecte(
        Lecture::NonApplicable,
        reponse("http://www.exemple.fr/", 200, &[(H, "max-age=63072000")]),
    );
    assert_eq!(verdict(&en_http, "secu.hsts").statut, Fail);
}

#[test]
fn csp() {
    const C: &str = "content-security-policy";
    entetes(
        "secu.csp",
        &[
            (&[(C, "default-src 'self'")], Pass),
            (&[], Fail),
            (&[(C, " ; ")], Fail),
            (
                &[("content-security-policy-report-only", "default-src 'self'")],
                Fail,
            ),
        ],
    );
}

#[test]
fn nosniff() {
    const X: &str = "x-content-type-options";
    entetes(
        "secu.nosniff",
        &[
            (&[(X, "NoSniff")], Pass),
            (&[], Fail),
            (&[(X, "sniff, nosniff")], Fail),
        ],
    );
}

#[test]
fn encadrement() {
    const C: &str = "content-security-policy";
    const X: &str = "x-frame-options";
    entetes(
        "secu.encadrement",
        &[
            (&[(C, "default-src *; Frame-Ancestors 'none'")], Pass),
            (&[(C, "frame-ancestors *, frame-ancestors 'self'")], Pass),
            (&[(X, "DENY")], Pass),
            (&[(X, "SAMEORIGIN")], Pass),
            (&[(X, "deny, allowall")], Pass),
            (&[], Fail),
            (&[(C, "default-src 'self'")], Fail),
            (&[(X, "ALLOW-FROM https://a.fr")], Fail),
            (&[(X, "allowall")], Fail),
            (&[(C, "frame-ancestors *.exemple.fr")], Pass),
            (&[(C, "frame-ancestors https://*.exemple.fr")], Pass),
            (&[(C, "frame-ancestors *.exemple.fr https://a.fr:*")], Pass),
            (&[(C, "frame-ancestors http://*:* https://*:*")], Fail),
            (&[(C, "frame-ancestors HTTPS://*")], Fail),
            (&[(C, "frame-ancestors *:443")], Fail),
            // frame-ancestors fait ignorer X-Frame-Options.
            (&[(C, "frame-ancestors https:"), (X, "DENY")], Fail),
        ],
    );
}

#[test]
fn referrer_policy() {
    const R: &str = "referrer-policy";
    entetes(
        "secu.referrer-policy",
        &[
            (&[(R, "strict-origin-when-cross-origin")], Pass),
            (&[(R, "unsafe-url, no-referrer")], Pass),
            (&[(R, "unsafe-url")], NeedsReview),
            (&[], Fail),
            (&[(R, "n'importe-quoi")], Fail),
        ],
    );
}

#[test]
fn version_exposee() {
    entetes(
        "secu.version-exposee",
        &[
            (&[], Pass),
            (&[("server", "nginx"), ("x-powered-by", "ASP.NET")], Pass),
            (&[("x-powered-by", "PHP/7.4.3")], Fail),
        ],
    );
    let c = collecte(bon_certificat(), page(&[("server", "Apache/2.4.41")]));
    let v = verdict(&c, "secu.version-exposee");
    assert_eq!(v.statut, Fail);
    assert_eq!(v.observe, ["server: Apache/2.4.41"]);
}

#[test]
fn certificat_validite() {
    let id = "secu.certificat.validite";
    let statut = |c| verdict(&collecte(c, page(&[])), id).statut;
    assert_eq!(statut(bon_certificat()), Pass);
    // Dates de la fixture `expire.pem` du collecteur.
    let expire = certificat("www.exemple.fr", "2001-01-01T00:00:00Z", &[]);
    assert_eq!(statut(expire), Fail);
    let Lecture::Lue(mut futur) = bon_certificat() else {
        unreachable!()
    };
    futur.pas_avant = date("2026-06-01T00:00:00Z");
    assert_eq!(statut(Lecture::Lue(futur)), Fail);
    assert_eq!(statut(Lecture::NonApplicable), NotApplicable);
}

#[test]
fn certificat_echeance() {
    let id = "secu.certificat.echeance";
    let dans_dix_jours = || {
        collecte(
            certificat("www.exemple.fr", "2026-01-11T00:00:00Z", &[]),
            page(&[]),
        )
    };
    // Référentiel livré : aucun seuil, donc « à revoir ».
    assert_eq!(verdict(&dans_dix_jours(), id).statut, NeedsReview);

    for (jours, attendu) in [(30, Fail), (10, Pass), (5, Pass)] {
        let source = include_str!("../controles.toml").replace(
            "# jours = (à fixer par l'agence)",
            &format!("jours = {jours} #"),
        );
        let verdicts = auditer(&Referentiel::charger(&source).unwrap(), &dans_dix_jours());
        let v = verdicts.iter().find(|v| v.controle == id).unwrap();
        assert_eq!(v.statut, attendu, "seuil {jours}");
    }

    let expire = collecte(
        certificat("www.exemple.fr", "2001-01-01T00:00:00Z", &[]),
        page(&[]),
    );
    assert_eq!(verdict(&expire, id).statut, NotApplicable);
}

#[test]
fn certificat_nom_hote() {
    for (hote, san, attendu) in [
        ("www.exemple.fr", "WWW.exemple.fr", Pass),
        ("www.exemple.fr", "*.exemple.fr", Pass),
        ("www.exemple.fr.", "www.exemple.fr", Pass),
        ("93.184.216.34", "93.184.216.34", Pass),
        ("[2001:db8::1]", "2001:db8::1", Pass),
        ("www.exemple.fr", "autre.fr", Fail),
        ("exemple.fr", "*.exemple.fr", Fail),
        ("a.b.exemple.fr", "*.exemple.fr", Fail),
        ("93.184.216.34", "exemple.fr", Fail),
    ] {
        let c = collecte(certificat(hote, "2027-01-01T00:00:00Z", &[san]), page(&[]));
        assert_eq!(
            verdict(&c, "secu.certificat.nom-hote").statut,
            attendu,
            "{hote} {san}"
        );
    }
}

#[test]
fn ce_qui_n_est_pas_observe_reste_a_revoir() {
    let referentiel = Referentiel::integre().unwrap();
    let echec = collecte(
        Lecture::Echec("délai".into()),
        Lecture::Echec("délai".into()),
    );
    assert!(auditer(&referentiel, &echec)
        .iter()
        .all(|v| v.statut == NeedsReview));

    let bloquee = collecte(
        Lecture::NonApplicable,
        reponse("https://www.exemple.fr/", 403, &[]),
    );
    assert!(auditer(&referentiel, &bloquee)
        .iter()
        .all(|v| matches!(v.statut, NeedsReview | NotApplicable)));
}

#[test]
fn collecte_alteree_refusee() {
    let mut c = collecte(bon_certificat(), page(&[]));
    c.preuve.url = "https://autre.fr/".into();
    let issue = AuditeurSecurite::auditer(&Referentiel::integre().unwrap(), &c);
    assert!(matches!(issue, Err(ErreurAudit::Empreinte)));
}

#[test]
fn referentiel_sans_source_ou_en_double_refuse() {
    let controle = |source: &str| {
        format!(
            "[[controles]]\nid = \"secu.csp\"\nregle = \"csp\"\nsource = \"{source}\"\n\
             capture = \"http\"\nautomatisation = \"automatique\"\n"
        )
    };
    let charger = |corps: String| Referentiel::charger(&format!("schema_version = 1\n{corps}"));
    assert!(charger(controle("RFC")).is_ok());
    assert!(charger(controle(" ")).is_err());
    assert!(charger(controle("RFC").repeat(2)).is_err());
    assert!(charger(controle("RFC").replace("\"http\"", "\"htp\"")).is_err());
}
