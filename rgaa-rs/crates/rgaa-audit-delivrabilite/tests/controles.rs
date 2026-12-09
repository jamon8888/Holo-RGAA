//! Fixtures pass / fail / non applicable par contrôle, sur une preuve de collecte simulée
//! (aucun réseau : le collecteur fournit l'empreinte, le résolveur est remplacé par des valeurs).

use rgaa_audit_delivrabilite::{AuditError, Automatisation, DelivrabiliteAuditor, Rapport};
use rgaa_collecteur_domaine::{Collecte, Lecture, Mx, Preuve};
use rgaa_core::CriterionStatus::{self, Fail, NeedsReview, NotApplicable, Pass};

type Lues = Lecture<Vec<String>>;

fn txt(valeurs: &[&str]) -> Lues {
    Lecture::Lue(valeurs.iter().map(ToString::to_string).collect())
}

fn mx(valeurs: &[(u16, &str)]) -> Lecture<Vec<Mx>> {
    Lecture::Lue(
        valeurs
            .iter()
            .map(|&(preference, serveur)| Mx {
                preference,
                serveur: serveur.into(),
            })
            .collect(),
    )
}

fn collecte(spf: Lues, dmarc: Lues, mx: Lecture<Vec<Mx>>) -> Collecte {
    let preuve = Preuve {
        url: "https://exemple.fr/".into(),
        domaine: Some("exemple.fr".into()),
        resolveur: "simulé".into(),
        spf,
        dmarc,
        mx,
        certificat: Lecture::NonApplicable,
        http: Lecture::NonApplicable,
    };
    Collecte {
        sha256: preuve.sha256().unwrap(),
        preuve,
        collectee_le: chrono::Utc::now(),
    }
}

const SPF_OK: &str = "v=spf1 mx ip4:192.0.2.0/24 -all";
const DMARC_OK: &str = "v=DMARC1; p=reject; rua=mailto:dmarc@exemple.fr";

fn avec_spf(spf: &[&str]) -> Collecte {
    collecte(txt(spf), txt(&[DMARC_OK]), mx(&[(10, "mail.exemple.fr.")]))
}

fn avec_dmarc(dmarc: &[&str]) -> Collecte {
    collecte(txt(&[SPF_OK]), txt(dmarc), mx(&[(10, "mail.exemple.fr.")]))
}

fn rapport(collecte: &Collecte) -> Rapport {
    DelivrabiliteAuditor::auditer(collecte).unwrap()
}

/// Les contrôles listés ont le statut attendu ; les autres ne sont pas regardés.
fn verifie(nom: &str, collecte: &Collecte, attendus: &[(&str, CriterionStatus)]) {
    let rapport = rapport(collecte);
    for (id, statut) in attendus {
        let verdict = &rapport.verdicts[*id];
        assert_eq!(
            &verdict.statut, statut,
            "{nom} / {id} : {}",
            verdict.libelle
        );
    }
}

fn scenarios() -> Vec<(&'static str, Collecte)> {
    let sans_ip = {
        let mut c = avec_spf(&[SPF_OK]);
        c.preuve.domaine = None;
        c.preuve.spf = Lecture::NonApplicable;
        c.preuve.dmarc = Lecture::NonApplicable;
        c.preuve.mx = Lecture::NonApplicable;
        c.sha256 = c.preuve.sha256().unwrap();
        c
    };
    let panne = collecte(
        Lecture::Echec("SERVFAIL".into()),
        Lecture::Echec("délai".into()),
        Lecture::Echec("REFUSED".into()),
    );
    let onze = format!("v=spf1 {} -all", ["a"; 11].join(" "));
    let dix = format!("v=spf1 {} -all", ["a"; 10].join(" "));
    vec![
        ("sain", avec_spf(&[SPF_OK])),
        ("tout absent", collecte(txt(&[]), txt(&[]), mx(&[]))),
        ("SPF multiple", avec_spf(&["v=spf1 -all", "v=spf1 mx -all"])),
        ("+all", avec_spf(&["v=spf1 +all"])),
        ("~all", avec_spf(&["v=spf1 mx ~all"])),
        ("?all", avec_spf(&["v=spf1 mx ?all"])),
        ("sans all", avec_spf(&["v=spf1 mx"])),
        ("redirect", avec_spf(&["v=spf1 redirect=_spf.exemple.fr"])),
        ("syntaxe invalide", avec_spf(&["v=spf1 foo -all"])),
        ("11 recherches", avec_spf(&[&onze])),
        ("10 recherches", avec_spf(&[&dix])),
        (
            "include",
            avec_spf(&["v=spf1 include:_spf.exemple.com -all"]),
        ),
        (
            "DMARC none",
            avec_dmarc(&["v=DMARC1; p=none; rua=mailto:r@exemple.fr"]),
        ),
        (
            "DMARC quarantine",
            avec_dmarc(&["v=DMARC1; p=quarantine; rua=mailto:r@exemple.fr"]),
        ),
        (
            "DMARC sans p",
            avec_dmarc(&["v=DMARC1; rua=mailto:r@exemple.fr"]),
        ),
        ("DMARC p invalide", avec_dmarc(&["v=DMARC1; p=bogus"])),
        (
            "DMARC test",
            avec_dmarc(&["v=DMARC1; p=reject; t=y; rua=mailto:r@exemple.fr"]),
        ),
        (
            "DMARC multiple",
            avec_dmarc(&["v=DMARC1; p=reject", "v=DMARC1; p=none"]),
        ),
        ("DMARC sans rua", avec_dmarc(&["v=DMARC1; p=reject"])),
        (
            "DMARC rua invalide",
            avec_dmarc(&["v=DMARC1; p=reject; rua=pas une uri"]),
        ),
        (
            "MX nul",
            collecte(txt(&[SPF_OK]), txt(&[DMARC_OK]), mx(&[(0, ".")])),
        ),
        (
            "MX nul et autre",
            collecte(
                txt(&[SPF_OK]),
                txt(&[DMARC_OK]),
                mx(&[(0, "."), (10, "m.exemple.fr.")]),
            ),
        ),
        ("URL à adresse IP", sans_ip),
        ("panne DNS", panne),
    ]
}

#[test]
fn domaine_sain_tout_passe() {
    let r = rapport(&avec_spf(&[SPF_OK]));
    assert!(r.verdicts.values().all(|v| v.statut == Pass), "{r:#?}");
}

#[test]
fn spf() {
    let absent = collecte(txt(&[]), txt(&[DMARC_OK]), mx(&[(10, "m.exemple.fr.")]));
    verifie(
        "absent",
        &absent,
        &[
            ("deliv.spf.present", Fail),
            ("deliv.spf.unique", NotApplicable),
            ("deliv.spf.syntaxe", NotApplicable),
            ("deliv.spf.mecanisme-final", NotApplicable),
            ("deliv.spf.recherches-dns", NotApplicable),
        ],
    );
    verifie(
        "multiple",
        &avec_spf(&["v=spf1 -all", "v=spf1 mx -all"]),
        &[
            ("deliv.spf.present", Pass),
            ("deliv.spf.unique", Fail),
            ("deliv.spf.syntaxe", NotApplicable),
        ],
    );
    verifie(
        "syntaxe",
        &avec_spf(&["v=spf1 foo -all"]),
        &[
            ("deliv.spf.syntaxe", Fail),
            ("deliv.spf.mecanisme-final", NotApplicable),
            ("deliv.spf.recherches-dns", NotApplicable),
        ],
    );
    for (spf, attendu) in [
        ("v=spf1 mx -all", Pass),
        ("v=spf1 mx ~all", NeedsReview),
        ("v=spf1 mx ?all", NeedsReview),
        ("v=spf1 +all", Fail),
        ("v=spf1 all", Fail),
        ("v=spf1 mx", NeedsReview),
        ("v=spf1 redirect=_spf.exemple.fr", NeedsReview),
        // `redirect` ignoré quand `all` existe : le `all` décide (§6.1).
        ("v=spf1 redirect=_spf.exemple.fr -all", Pass),
    ] {
        verifie(
            spf,
            &avec_spf(&[spf]),
            &[("deliv.spf.mecanisme-final", attendu)],
        );
    }
}

#[test]
fn limite_de_recherches_dns() {
    let n = |n: usize| format!("v=spf1 {} -all", vec!["a"; n].join(" "));
    verifie(
        "10",
        &avec_spf(&[&n(10)]),
        &[("deliv.spf.recherches-dns", Pass)],
    );
    verifie(
        "11",
        &avec_spf(&[&n(11)]),
        &[("deliv.spf.recherches-dns", Fail)],
    );
    // Après `all`, rien n'est évalué (§5.1).
    let apres = format!("v=spf1 -all {}", ["a"; 20].join(" "));
    verifie(
        "après all",
        &avec_spf(&[&apres]),
        &[("deliv.spf.recherches-dns", Pass)],
    );
    // `include` : d'autres recherches existent hors de la collecte.
    verifie(
        "include",
        &avec_spf(&["v=spf1 include:_spf.exemple.com -all"]),
        &[("deliv.spf.recherches-dns", NeedsReview)],
    );
    // Au-delà de la limite dans l'enregistrement seul, l'imbrication ne change plus rien.
    let trop = format!("v=spf1 include:x.fr {} -all", ["a"; 10].join(" "));
    verifie(
        "include + 10",
        &avec_spf(&[&trop]),
        &[("deliv.spf.recherches-dns", Fail)],
    );
}

#[test]
fn dmarc() {
    let absent = avec_dmarc(&[]);
    verifie(
        "absent",
        &absent,
        &[
            ("deliv.dmarc.present", Fail),
            ("deliv.dmarc.politique", NotApplicable),
            ("deliv.dmarc.rua", NotApplicable),
        ],
    );
    for (dmarc, attendu) in [
        ("v=DMARC1; p=reject; rua=mailto:r@exemple.fr", Pass),
        ("v=DMARC1; p=QUARANTINE", Pass),
        ("v=DMARC1; p=none; rua=mailto:r@exemple.fr", Fail),
        ("v=DMARC1; rua=mailto:r@exemple.fr", Fail),
        ("v=DMARC1; p=bogus", Fail),
        ("v=DMARC1; p=reject; t=y", NeedsReview),
        // Balise répétée : toute la liste est invalide (RFC 6376 §3.2).
        ("v=DMARC1; p=reject; p=none", Fail),
        // `t=y` sans effet sur `p=none`.
        ("v=DMARC1; p=none; t=y", Fail),
    ] {
        verifie(
            dmarc,
            &avec_dmarc(&[dmarc]),
            &[("deliv.dmarc.politique", attendu)],
        );
    }
    verifie(
        "multiple",
        &avec_dmarc(&["v=DMARC1; p=reject", "v=DMARC1; p=none"]),
        &[
            ("deliv.dmarc.present", Fail),
            ("deliv.dmarc.politique", NotApplicable),
        ],
    );
    for (dmarc, attendu) in [
        (
            "v=DMARC1; p=reject; rua=mailto:a@exemple.fr,mailto:b@exemple.fr!10m",
            Pass,
        ),
        ("v=DMARC1; p=reject", Fail),
        ("v=DMARC1; p=reject; rua=pas une uri", Fail),
        ("v=DMARC1; p=reject; ruf=mailto:a@exemple.fr", Fail),
        ("v=DMARC1; p=reject; p=none; rua=mailto:a@exemple.fr", Fail),
    ] {
        verifie(
            dmarc,
            &avec_dmarc(&[dmarc]),
            &[("deliv.dmarc.rua", attendu)],
        );
    }
}

#[test]
fn mx_present_absent_et_nul() {
    let avec = |m| collecte(txt(&[SPF_OK]), txt(&[DMARC_OK]), m);
    verifie(
        "présent",
        &avec(mx(&[(10, "a.exemple.fr."), (20, "b.exemple.fr.")])),
        &[("deliv.mx.present", Pass)],
    );
    verifie("absent", &avec(mx(&[])), &[("deliv.mx.present", Fail)]);
    verifie(
        "nul",
        &avec(mx(&[(0, ".")])),
        &[("deliv.mx.present", NotApplicable)],
    );
    verifie(
        "nul et autre",
        &avec(mx(&[(0, "."), (10, "a.exemple.fr.")])),
        &[("deliv.mx.present", Fail)],
    );
}

#[test]
fn une_panne_est_a_revoir_jamais_une_absence() {
    let panne = collecte(
        Lecture::Echec("SERVFAIL".into()),
        Lecture::Echec("délai".into()),
        Lecture::Echec("REFUSED".into()),
    );
    let r = rapport(&panne);
    assert!(
        r.verdicts.values().all(|v| v.statut == NeedsReview),
        "{r:#?}"
    );
    assert!(r.verdicts["deliv.spf.present"].libelle.contains("SERVFAIL"));
}

#[test]
fn url_a_adresse_ip_non_applicable() {
    let (_, sans_ip) = scenarios()
        .into_iter()
        .find(|(n, _)| *n == "URL à adresse IP")
        .unwrap();
    let r = rapport(&sans_ip);
    assert!(
        r.verdicts.values().all(|v| v.statut == NotApplicable),
        "{r:#?}"
    );
}

#[test]
fn chaque_controle_a_une_fixture_pass_fail_et_non_applicable() {
    let rapports: Vec<Rapport> = scenarios().iter().map(|(_, c)| rapport(c)).collect();
    for controle in DelivrabiliteAuditor::controles().unwrap() {
        for statut in [Pass, Fail, NotApplicable] {
            assert!(
                rapports
                    .iter()
                    .any(|r| r.verdicts[controle.id.as_str()].statut == statut),
                "{} : aucune fixture {statut:?}",
                controle.id
            );
        }
    }
}

#[test]
fn chaque_verdict_porte_l_empreinte_de_la_collecte() {
    for (nom, collecte) in scenarios() {
        let r = rapport(&collecte);
        assert_eq!(r.empreinte_collecte, collecte.sha256, "{nom}");
        assert!(
            r.verdicts
                .values()
                .all(|v| v.empreinte_collecte == collecte.sha256),
            "{nom}"
        );
    }
}

#[test]
fn une_collecte_alteree_est_refusee() {
    let mut c = avec_spf(&[SPF_OK]);
    c.preuve.spf = txt(&["v=spf1 +all"]);
    assert!(matches!(
        DelivrabiliteAuditor::auditer(&c),
        Err(AuditError::EmpreinteIncoherente)
    ));
}

/// Invariants des données, comme ceux de `registry.rs`.
#[test]
fn controles_declares_en_donnees() {
    let controles = DelivrabiliteAuditor::controles().unwrap();
    let ids: Vec<&str> = controles.iter().map(|c| c.id.as_str()).collect();
    let mut uniques = ids.clone();
    uniques.sort_unstable();
    uniques.dedup();
    assert_eq!(uniques.len(), ids.len(), "identifiants en double");
    for c in controles {
        assert!(c.id.starts_with("deliv."), "{}", c.id);
        assert!(c.source.contains("RFC"), "{} : source sans RFC", c.id);
        assert!(
            c.seuils.iter().all(|s| s.source.contains("RFC")),
            "{}",
            c.id
        );
        assert!(
            c.statuts.values().all(|r| r.source.contains("RFC")),
            "{}",
            c.id
        );
        assert_eq!(c.automatisation, Automatisation::Automatique, "{}", c.id);
    }
    // L'ordre du rapport est celui des données.
    let r = rapport(&avec_spf(&[SPF_OK]));
    assert_eq!(
        r.verdicts.keys().map(String::as_str).collect::<Vec<_>>(),
        ids
    );
}
