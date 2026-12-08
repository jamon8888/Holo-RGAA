//! F-REM-2 : gabarits, préservation de l'existant, vérification avant / après. Sans réseau.

use std::collections::BTreeMap;
use std::sync::Mutex;

use rgaa_collecteur_domaine::{Collecte, CollecteError, Lecture, Preuve, ReponseHttp};
use rgaa_remediation::correctifs::{
    gabarits, Cible, Collecteur, Constat, Controle, Correctif, CorrectifError, Correctifs,
    Emetteurs, Parametres, Politique, Resultat, Verdict,
};

fn cible() -> Cible {
    Cible {
        url: "https://exemple.fr/".into(),
        domaine: Some("exemple.fr".into()),
    }
}

fn resultat(controle: Controle, valeurs: &[&str], parametres: &Parametres) -> Resultat {
    let constat = Constat {
        controle,
        valeur: Lecture::Lue(valeurs.iter().map(ToString::to_string).collect()),
    };
    Correctifs::proposer(&constat, &cible(), parametres).unwrap()
}

fn proposition(controle: Controle, valeurs: &[&str], parametres: &Parametres) -> Correctif {
    match resultat(controle, valeurs, parametres) {
        Resultat::Proposition(correctif) => *correctif,
        autre => panic!("proposition attendue pour {valeurs:?} : {autre:?}"),
    }
}

fn rien() -> Parametres {
    Parametres::default()
}

fn derniere_ligne(correctif: &Correctif, variante: &str) -> String {
    correctif.variantes[variante]
        .lines()
        .last()
        .unwrap()
        .to_owned()
}

#[test]
fn chaque_controle_a_un_gabarit_source() {
    let gabarits = gabarits().unwrap();
    assert_eq!(gabarits.len(), 6);
    for (controle, gabarit) in gabarits {
        assert!(!gabarit.source.is_empty(), "{controle:?}");
        assert_eq!(gabarit.automatisation, "automatique", "{controle:?}");
    }
}

#[test]
fn en_tetes_absents_en_trois_variantes() {
    for (controle, nom, valeur, apache) in [
        (
            Controle::Hsts,
            "Strict-Transport-Security",
            "max-age=63072000",
            "set",
        ),
        (
            Controle::Nosniff,
            "X-Content-Type-Options",
            "nosniff",
            "set",
        ),
        (
            Controle::ReferrerPolicy,
            "Referrer-Policy",
            "strict-origin-when-cross-origin",
            "set",
        ),
        (
            Controle::FrameAncestors,
            "Content-Security-Policy",
            "frame-ancestors 'self'",
            "add",
        ),
    ] {
        let correctif = proposition(controle, &[], &rien());
        assert_eq!(
            derniere_ligne(&correctif, "nginx"),
            format!("add_header {nom} \"{valeur}\" always;")
        );
        assert_eq!(
            derniere_ligne(&correctif, "apache"),
            format!("Header always {apache} {nom} \"{valeur}\"")
        );
        assert_eq!(
            derniere_ligne(&correctif, "en-tete"),
            format!("{nom}: {valeur}")
        );
        for texte in correctif.variantes.values() {
            assert!(texte.starts_with("# PROPOSITION"), "{texte}");
        }
    }
}

#[test]
fn en_tetes_deja_en_place() {
    for (controle, valeur) in [
        (Controle::Hsts, "max-age=63072000; includeSubDomains"),
        (Controle::Nosniff, "NoSniff"),
        (Controle::ReferrerPolicy, "unsafe-url, no-referrer"),
        (
            Controle::FrameAncestors,
            "default-src 'self'; frame-ancestors 'none'",
        ),
        (
            Controle::FrameAncestors,
            "frame-ancestors https://partenaire.example",
        ),
    ] {
        assert_eq!(
            resultat(controle, &[valeur], &rien()),
            Resultat::DejaEnPlace,
            "{valeur}"
        );
    }
}

#[test]
fn en_tetes_insuffisants() {
    let hsts = proposition(Controle::Hsts, &["max-age=300; includeSubDomains"], &rien());
    assert_eq!(hsts.attendu, "max-age=63072000; includeSubDomains");
    assert!(hsts.variantes["apache"].contains("déjà envoyé"));
    // Seul le premier en-tête HSTS compte.
    proposition(Controle::Hsts, &["max-age=0", "max-age=63072000"], &rien());
    proposition(
        Controle::ReferrerPolicy,
        &["no-referrer, unsafe-url"],
        &rien(),
    );
    proposition(Controle::Nosniff, &["autre"], &rien());
    for permissive in [
        "frame-ancestors *",
        "frame-ancestors https:",
        "default-src 'self'",
    ] {
        proposition(Controle::FrameAncestors, &[permissive], &rien());
    }
}

#[test]
fn politiques_referrer_acceptees_sont_reconnues() {
    let gabarit = &gabarits().unwrap()[&Controle::ReferrerPolicy];
    for politique in &gabarit.acceptees {
        assert_eq!(
            resultat(Controle::ReferrerPolicy, &[politique], &rien()),
            Resultat::DejaEnPlace,
            "{politique} configurée comme acceptée mais pas reconnue"
        );
    }
}

#[test]
fn hsts_max_age_entre_guillemets_est_en_place() {
    let publie = "max-age=\"63072000\"";
    assert_eq!(
        resultat(Controle::Hsts, &[publie], &rien()),
        Resultat::DejaEnPlace
    );
    let correctif = proposition(Controle::Hsts, &[], &rien());
    let preuve = preuve(
        "",
        "",
        "https://exemple.fr/",
        &[("strict-transport-security", publie)],
    );
    assert!(matches!(
        Correctifs::verifier(&correctif, &preuve).unwrap(),
        Verdict::EnPlace
    ));
}

#[test]
fn spf_existant_preserve() {
    for (publie, attendu) in [
        (
            "v=spf1 mx ip4:192.0.2.0/24 include:_spf.example.net +all",
            "v=spf1 mx ip4:192.0.2.0/24 include:_spf.example.net ~all",
        ),
        ("v=spf1 a ?all exp=why.%{d}", "v=spf1 a exp=why.%{d} ~all"),
        (
            "v=spf1 include:_spf.example.net",
            "v=spf1 include:_spf.example.net ~all",
        ),
        ("v=spf1 all ip4:192.0.2.1", "v=spf1 ip4:192.0.2.1 ~all"),
    ] {
        // Les émetteurs fournis ne s'ajoutent pas à ceux déjà publiés.
        let parametres = Parametres {
            emetteurs: Some(Emetteurs::Mecanismes(vec!["mx".into()])),
            ..rien()
        };
        let correctif = proposition(Controle::Spf, &[publie], &parametres);
        assert_eq!(correctif.attendu, attendu, "{publie}");
        assert_eq!(
            derniere_ligne(&correctif, "zone"),
            format!("exemple.fr. IN TXT \"{attendu}\"")
        );
        assert!(correctif.variantes["zone"].starts_with("; PROPOSITION"));
    }
}

#[test]
fn spf_sans_emetteur_publie_attend_le_titulaire() {
    for publie in [&[][..], &["v=spf1 +all"]] {
        assert!(matches!(
            resultat(Controle::Spf, publie, &rien()),
            Resultat::ARevoir(_)
        ));
    }
    let avec = |emetteurs| Parametres {
        emetteurs: Some(emetteurs),
        ..rien()
    };
    let aucun = proposition(Controle::Spf, &[], &avec(Emetteurs::Aucun));
    assert_eq!(aucun.attendu, "v=spf1 -all");
    let liste = avec(Emetteurs::Mecanismes(vec![
        "mx".into(),
        "include:_spf.example.net".into(),
    ]));
    let correctif = proposition(Controle::Spf, &[], &liste);
    assert_eq!(correctif.attendu, "v=spf1 mx include:_spf.example.net ~all");

    for accepte in [
        "-ip4:192.0.2.0/24",
        "ip6:2001:db8::/32",
        "a:mail.example.net/24//64",
        "mx//64",
        "exists:_spf.example.net.",
    ] {
        let liste = avec(Emetteurs::Mecanismes(vec![accepte.into()]));
        let correctif = proposition(Controle::Spf, &[], &liste);
        assert_eq!(correctif.attendu, format!("v=spf1 {accepte} ~all"));
    }

    for refuse in [
        "+all",
        "mx all",
        "include:a\"b",
        "redirect=example.net",
        "ip4:pas-une-ip",
        "ip4:192.0.2.0/33",
        "ip6:192.0.2.1",
        "include",
        "include:invalide..example.net",
        "a/",
        "++mx",
    ] {
        let constat = Constat {
            controle: Controle::Spf,
            valeur: Lecture::Lue(vec![]),
        };
        let parametres = avec(Emetteurs::Mecanismes(vec![refuse.into()]));
        assert!(
            matches!(
                Correctifs::proposer(&constat, &cible(), &parametres),
                Err(CorrectifError::Parametre(_))
            ),
            "{refuse}"
        );
    }
}

#[test]
fn spf_a_revoir_ou_deja_en_place() {
    assert_eq!(
        resultat(Controle::Spf, &["v=spf1 mx -all"], &rien()),
        Resultat::DejaEnPlace
    );
    for publies in [
        &["v=spf1 mx", "v=spf1 a"][..],
        &["v=spf1 redirect=_spf.example.net"],
        &["v=spf1 mx \" ; injection"],
    ] {
        assert!(
            matches!(
                resultat(Controle::Spf, publies, &rien()),
                Resultat::ARevoir(_)
            ),
            "{publies:?}"
        );
    }
}

#[test]
fn spf_long_decoupe_en_chaines_de_255_octets() {
    let publie = format!("v=spf1{} +all", " ip4:192.0.2.1".repeat(30));
    let correctif = proposition(Controle::Spf, &[&publie], &rien());
    let zone = derniere_ligne(&correctif, "zone");
    let chaines: Vec<&str> = zone.split('"').skip(1).step_by(2).collect();
    assert!(chaines.len() > 1 && chaines.iter().all(|c| c.len() <= 255));
    assert_eq!(chaines.concat(), correctif.attendu);
}

#[test]
fn dmarc_absent_sans_rua_inventee() {
    let correctif = proposition(Controle::Dmarc, &[], &rien());
    assert_eq!(correctif.attendu, "v=DMARC1; p=none");
    assert!(correctif.variantes.values().all(|t| !t.contains("mailto")));
    assert!(correctif.variantes["zone"].contains("Fournissez l'adresse"));
    assert_eq!(
        derniere_ligne(&correctif, "zone"),
        "_dmarc.exemple.fr. IN TXT \"v=DMARC1; p=none\""
    );

    let parametres = Parametres {
        rua: Some("dmarc@rapports.example".into()),
        ..rien()
    };
    let correctif = proposition(Controle::Dmarc, &[], &parametres);
    assert_eq!(
        correctif.attendu,
        "v=DMARC1; p=none; rua=mailto:dmarc@rapports.example"
    );
    assert!(correctif.variantes["zone"].contains("RFC 9990"));
}

#[test]
fn dmarc_existant_preserve_et_jamais_affaibli() {
    let publie = "v=DMARC1; p=none; rua=mailto:a@exemple.fr; adkim=s";
    assert!(matches!(
        resultat(Controle::Dmarc, &[publie], &rien()),
        Resultat::ARevoir(_)
    ));
    let durcir = Parametres {
        politique: Some(Politique::Quarantine),
        rua: Some("b@exemple.fr".into()),
        ..rien()
    };
    assert_eq!(
        proposition(Controle::Dmarc, &[publie], &durcir).attendu,
        "v=DMARC1; p=quarantine; rua=mailto:a@exemple.fr,mailto:b@exemple.fr; adkim=s"
    );
    let affaiblir = Parametres {
        politique: Some(Politique::None),
        ..rien()
    };
    assert_eq!(
        resultat(Controle::Dmarc, &["v=DMARC1; p=reject"], &affaiblir),
        Resultat::DejaEnPlace
    );
    assert_eq!(
        proposition(Controle::Dmarc, &["v=DMARC1; sp=reject"], &rien()).attendu,
        "v=DMARC1; p=none; sp=reject"
    );
}

#[test]
fn dmarc_illisible_ou_parametre_invalide() {
    for publies in [
        &["v=DMARC1; p=none", "v=DMARC1; p=reject"][..],
        &["v=DMARC1; p=bloque"],
        &["v=DMARC1; p"],
    ] {
        assert!(matches!(
            resultat(Controle::Dmarc, publies, &rien()),
            Resultat::ARevoir(_)
        ));
    }
    let constat = Constat {
        controle: Controle::Dmarc,
        valeur: Lecture::Lue(vec![]),
    };
    for rua in ["a@exemple.fr; p=none", "mailto:a@exemple.fr", "a"] {
        let parametres = Parametres {
            rua: Some(rua.into()),
            ..rien()
        };
        assert!(
            Correctifs::proposer(&constat, &cible(), &parametres).is_err(),
            "{rua}"
        );
    }
}

#[test]
fn echec_et_non_applicable_ne_proposent_rien() {
    let issue = |valeur| {
        let constat = Constat {
            controle: Controle::Spf,
            valeur,
        };
        Correctifs::proposer(&constat, &cible(), &rien()).unwrap()
    };
    assert!(matches!(
        issue(Lecture::Echec("SERVFAIL".into())),
        Resultat::ARevoir(_)
    ));
    assert_eq!(issue(Lecture::NonApplicable), Resultat::NonApplicable);
}

#[test]
fn le_constat_a_un_identifiant_qualifie() {
    let constat = Constat {
        controle: Controle::FrameAncestors,
        valeur: Lecture::Lue(vec![]),
    };
    assert_eq!(
        serde_json::to_value(&constat).unwrap()["controle"],
        "secu.frame-ancestors"
    );
}

/// Rend les preuves dans l'ordre : avant, puis après le correctif.
struct Simule(Mutex<Vec<Preuve>>);

impl Collecteur for Simule {
    async fn collecter(&self, url: &str) -> Result<Collecte, CollecteError> {
        assert_eq!(url, "https://exemple.fr/");
        let preuve = self.0.lock().unwrap().remove(0);
        Ok(Collecte {
            sha256: preuve.sha256()?,
            preuve,
            collectee_le: Default::default(),
        })
    }
}

fn preuve(spf: &str, dmarc: &str, url_finale: &str, en_tetes: &[(&str, &str)]) -> Preuve {
    let enregistrements = |texte: &str| {
        Lecture::Lue(if texte.is_empty() {
            vec![]
        } else {
            vec![texte.to_owned()]
        })
    };
    Preuve {
        url: "https://exemple.fr/".into(),
        domaine: Some("exemple.fr".into()),
        resolveur: "simulé".into(),
        spf: enregistrements(spf),
        dmarc: enregistrements(dmarc),
        mx: Lecture::Lue(vec![]),
        certificat: Lecture::NonApplicable,
        http: Lecture::Lue(ReponseHttp {
            url_finale: url_finale.into(),
            statut: 200,
            en_tetes: en_tetes
                .iter()
                .map(|(n, v)| ((*n).to_owned(), vec![(*v).to_owned()]))
                .collect::<BTreeMap<_, _>>(),
        }),
    }
}

#[tokio::test]
async fn verification_avant_puis_apres_pour_chaque_controle() {
    let avant = preuve("v=spf1 mx +all", "", "https://exemple.fr/", &[]);
    let apres = preuve(
        "v=spf1 mx -all",
        "v=DMARC1;p=reject",
        "https://exemple.fr/",
        &[
            ("strict-transport-security", "max-age=63072000"),
            ("x-content-type-options", "nosniff"),
            ("referrer-policy", "strict-origin-when-cross-origin"),
            ("content-security-policy", "frame-ancestors 'self'"),
        ],
    );
    for controle in gabarits().unwrap().keys().copied() {
        let constat = Constat::depuis(controle, &avant).unwrap();
        let Resultat::Proposition(correctif) =
            Correctifs::proposer(&constat, &Cible::from(&avant), &rien()).unwrap()
        else {
            panic!("proposition attendue : {controle:?}");
        };
        let collecteur = Simule(Mutex::new(vec![avant.clone(), apres.clone()]));
        let premiere = Correctifs::reverifier(&correctif, &collecteur)
            .await
            .unwrap();
        assert!(
            matches!(premiere.verdict, Verdict::PasEnPlace(_)),
            "{controle:?}"
        );
        let seconde = Correctifs::reverifier(&correctif, &collecteur)
            .await
            .unwrap();
        assert_eq!(seconde.verdict, Verdict::EnPlace, "{controle:?}");
        assert_eq!(seconde.sha256, apres.sha256().unwrap());
    }
}

#[test]
fn verification_prudente() {
    let hsts = proposition(Controle::Hsts, &[], &rien());
    let en_http = preuve(
        "",
        "",
        "http://exemple.fr/",
        &[("strict-transport-security", "max-age=63072000")],
    );
    assert!(matches!(
        Correctifs::verifier(&hsts, &en_http).unwrap(),
        Verdict::PasEnPlace(_)
    ));

    let mut en_panne = preuve("", "", "https://exemple.fr/", &[]);
    en_panne.http = Lecture::Echec("délai dépassé".into());
    assert!(matches!(
        Correctifs::verifier(&hsts, &en_panne).unwrap(),
        Verdict::ARevoir(_)
    ));

    let dmarc = proposition(Controle::Dmarc, &[], &rien());
    let en_essai = preuve("", "v=DMARC1; p=none; t=y", "https://exemple.fr/", &[]);
    assert!(matches!(
        Correctifs::verifier(&dmarc, &en_essai).unwrap(),
        Verdict::PasEnPlace(_)
    ));
}

#[test]
fn dmarc_en_mode_test_n_est_pas_en_place() {
    let publie = "v=DMARC1; p=reject; t=y";
    assert!(matches!(
        resultat(Controle::Dmarc, &[publie], &rien()),
        Resultat::ARevoir(_)
    ));
    let appliquer = |politique| Parametres {
        politique: Some(politique),
        ..rien()
    };
    // Demander moins que le publié ne suffit pas à activer le reject.
    assert!(matches!(
        resultat(
            Controle::Dmarc,
            &[publie],
            &appliquer(Politique::Quarantine)
        ),
        Resultat::ARevoir(_)
    ));
    for publie in [publie, "v=DMARC1; p=none; t=y"] {
        let correctif = proposition(Controle::Dmarc, &[publie], &appliquer(Politique::Reject));
        assert_eq!(correctif.attendu, "v=DMARC1; p=reject", "{publie}");
    }
    let rua = Parametres {
        rua: Some("a@exemple.fr".into()),
        ..rien()
    };
    let correctif = proposition(Controle::Dmarc, &[publie], &rua);
    assert!(correctif.variantes["zone"].contains("t=y conservé"));
}

#[test]
fn hsts_recu_en_http_ne_compte_pas() {
    let en_http = preuve(
        "",
        "",
        "http://exemple.fr/",
        &[("strict-transport-security", "max-age=63072000")],
    );
    let constat = Constat::depuis(Controle::Hsts, &en_http).unwrap();
    assert!(matches!(
        Correctifs::proposer(&constat, &cible(), &rien()).unwrap(),
        Resultat::Proposition(_)
    ));
}
