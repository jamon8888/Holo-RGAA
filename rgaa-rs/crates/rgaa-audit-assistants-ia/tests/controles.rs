//! Fixtures de `ia.prestataire`, `ia.mention`, `ia.accessibilite-widget`, sans réseau.
//! Niveau Assisté : aucun verdict n'est `pass` ni `fail` (R1, R7).

use std::path::Path;

use rgaa_audit_assistants_ia::{AuditeurAssistantsIa, Page, Referentiel, Role, Verdict};
use rgaa_core::CriterionStatus::NeedsReview;
use serde::Deserialize;

fn auditer(url: &str, html: &str, requetes: &[&str]) -> Vec<Verdict> {
    let requetes: Vec<String> = requetes.iter().map(ToString::to_string).collect();
    AuditeurAssistantsIa::auditer(
        &Referentiel::integre().unwrap(),
        &Page {
            url,
            html,
            requetes: &requetes,
        },
    )
    .unwrap()
}

fn verdict<'a>(v: &'a [Verdict], id: &str) -> &'a Verdict {
    v.iter()
        .find(|v| v.controle == id)
        .unwrap_or_else(|| panic!("pas de verdict {id} : {v:?}"))
}

#[test]
fn widget_de_prestataire_connu_donne_deployeur_et_cite_l_hote() {
    let v = auditer(
        "https://site.example/",
        "<p>Bonjour</p><script src=\"https://widget.intercom.io/widget/x\"></script>",
        &["https://widget.intercom.io/widget/x"],
    );
    let p = verdict(&v, "ia.prestataire");
    assert_eq!(p.prestataire.as_deref(), Some("intercom"));
    assert_eq!(p.role, Role::Deployeur);
    assert!(
        p.observe.iter().any(|o| o.contains("widget.intercom.io")),
        "{p:?}"
    );
    assert!(p.constat.contains("sous réserve du juriste"));
}

#[test]
fn tous_les_verdicts_sont_a_revoir_jamais_un_verdict() {
    let v = auditer("https://site.example/", "<div id=\"chatbot\"></div>", &[]);
    assert_eq!(v.len(), 3);
    assert!(v.iter().all(|v| v.statut == NeedsReview), "{v:?}");
}

#[test]
fn sans_widget_aucun_verdict_meme_avec_du_texte_sur_l_ia() {
    let v = auditer(
        "https://site.example/",
        "<p>Notre assistant virtuel, une intelligence artificielle</p><script>var chatbot=1</script>",
        &[],
    );
    assert!(
        v.is_empty(),
        "l'inventaire est un minimum, pas de verdict sur ce qui n'est pas détecté : {v:?}"
    );
}

#[test]
fn mention_trouvee_est_citee_et_absence_n_est_pas_un_manquement_pour_un_deployeur() {
    let src = "https://client.crisp.chat/l.js";
    let script = format!("<script src=\"{src}\"></script>");
    let avec = auditer(
        "https://s.example/",
        &format!("<p>Vous parlez à une IA</p>{script}"),
        &[src],
    );
    let m = verdict(&avec, "ia.mention");
    assert!(
        m.observe
            .iter()
            .any(|o| o.to_lowercase().contains("vous parlez à une ia")),
        "{m:?}"
    );

    let sans = auditer("https://s.example/", &script, &[src]);
    let m = verdict(&sans, "ia.mention");
    assert!(m.observe.is_empty());
    assert!(
        m.constat.contains("obligation du fournisseur"),
        "{}",
        m.constat
    );
    assert!(!m.constat.contains("manquement probable"));
}

#[test]
fn assistant_maison_sans_mention_est_un_manquement_probable_a_confirmer() {
    let v = auditer(
        "https://mairie.example/",
        "<div id=\"chatbot-widget\"></div><script src=\"/static/chatbot.js\"></script>",
        &["https://mairie.example/static/chatbot.js"],
    );
    let p = verdict(&v, "ia.prestataire");
    assert_eq!(
        (p.prestataire.as_deref(), p.role),
        (None, Role::FournisseurProbable)
    );
    assert!(verdict(&v, "ia.mention")
        .constat
        .contains("manquement probable"));
}

#[test]
fn prestataire_tiers_inconnu_reste_indetermine() {
    let v = auditer(
        "https://s.example/",
        "<div class=\"chatbot-launcher\"></div><script src=\"https://chatbot.inconnu.test/l.js\"></script>",
        &[],
    );
    assert_eq!(verdict(&v, "ia.prestataire").role, Role::Indetermine);
}

#[test]
fn iframe_sans_titre_est_signalee_et_avec_titre_ne_l_est_pas() {
    let frame = |attrs: &str| {
        auditer(
            "https://s.example/",
            &format!("<iframe src=\"https://www.chatbase.co/chatbot-iframe/x\" {attrs}></iframe>"),
            &[],
        )
    };
    let a = verdict(&frame(""), "ia.accessibilite-widget").clone();
    assert!(
        a.observe.iter().any(|o| o.starts_with("iframe sans titre")),
        "{a:?}"
    );
    let b = verdict(&frame("title=\"Assistant\""), "ia.accessibilite-widget").clone();
    assert!(b.observe.is_empty());
    assert!(
        b.constat.contains("rendu"),
        "le widget injecté se teste sur le rendu : {}",
        b.constat
    );
}

#[test]
fn empreinte_de_la_page_change_avec_la_page() {
    let a = auditer("https://s.example/", "<div id=\"chatbot\"></div>", &[]);
    let b = auditer(
        "https://s.example/",
        "<div id=\"chatbot\"></div><p>+</p>",
        &[],
    );
    assert_ne!(a[0].empreinte_page, b[0].empreinte_page);
    assert_eq!(a[0].empreinte_page, a[1].empreinte_page);
}

#[test]
fn referentiel_refuse_source_absente_identifiant_non_qualifie_niveau_autre_et_doublon() {
    let controle = |id: &str, source: &str, niveau: &str| {
        format!(
            "[[controles]]\nid = \"{id}\"\nregle = \"prestataire\"\nsource = \"{source}\"\n\
             automatisation = \"{niveau}\"\n"
        )
    };
    let charger = |corps: String| {
        Referentiel::charger(&format!(
            "schema_version = 1\nmarqueurs_widget = []\n{corps}"
        ))
    };
    assert!(charger(controle("ia.prestataire", "x", "assiste")).is_ok());
    assert!(charger(controle("ia.prestataire", " ", "assiste")).is_err());
    assert!(charger(controle("secu.prestataire", "x", "assiste")).is_err());
    assert!(charger(controle("ia.prestataire", "x", "automatique")).is_err());
    assert!(charger(controle("ia.prestataire", "x", "assiste").repeat(2)).is_err());
}

#[test]
fn referentiel_integre_chaque_prestataire_a_des_hotes_et_une_source() {
    let r = Referentiel::integre().unwrap();
    assert!(!r.prestataires.is_empty());
    for p in &r.prestataires {
        assert!(
            !p.hotes.is_empty() && p.source.starts_with("https://"),
            "{p:?}"
        );
    }
    assert!(r
        .controles
        .iter()
        .all(|c| c.id.starts_with("ia.") && !c.source.trim().is_empty()));
}

#[derive(Deserialize)]
struct Attendu {
    assistant: bool,
    prestataire: Option<String>,
    role: Option<Role>,
    mention: bool,
    iframe_sans_titre: bool,
}

#[derive(Deserialize)]
struct PageDoree {
    url: String,
    html: String,
    requetes: Vec<String>,
    attendu: Attendu,
}

#[derive(Debug, PartialEq)]
struct Faits {
    assistant: bool,
    prestataire: Option<String>,
    role: Option<Role>,
    mention: bool,
    iframe_sans_titre: bool,
}

fn lus(v: &[Verdict]) -> Faits {
    if v.is_empty() {
        return Faits {
            assistant: false,
            prestataire: None,
            role: None,
            mention: false,
            iframe_sans_titre: false,
        };
    }
    let p = verdict(v, "ia.prestataire");
    Faits {
        assistant: true,
        prestataire: p.prestataire.clone(),
        role: Some(p.role),
        mention: !verdict(v, "ia.mention").observe.is_empty(),
        iframe_sans_titre: verdict(v, "ia.accessibilite-widget")
            .observe
            .iter()
            .any(|o| o.starts_with("iframe sans titre")),
    }
}

/// Rappel sur les pages dorées : chaque fait attendu (assistant, prestataire, rôle, mention,
/// iframe sans titre) retrouvé compte pour un ; un fait positif non attendu fait échouer.
#[test]
fn rappel_sur_les_pages_dorees_au_moins_70_pour_cent_sans_fait_en_trop() {
    let dossier =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../rgaa-test-corpus/golden-assistants");
    let (mut attendus, mut trouves, mut en_trop) = (0, 0, Vec::new());
    for entree in std::fs::read_dir(dossier).unwrap() {
        let chemin = entree.unwrap().path();
        if chemin.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let nom = chemin.file_stem().unwrap().to_string_lossy().into_owned();
        let page: PageDoree =
            serde_json::from_str(&std::fs::read_to_string(&chemin).unwrap()).unwrap();
        let requetes: Vec<&str> = page.requetes.iter().map(String::as_str).collect();
        let (a, f) = (
            &page.attendu,
            lus(&auditer(&page.url, &page.html, &requetes)),
        );
        let paires = [
            (
                "assistant",
                a.assistant,
                f.assistant,
                a.assistant == f.assistant,
            ),
            (
                "prestataire",
                a.prestataire.is_some(),
                f.prestataire.is_some(),
                a.prestataire == f.prestataire,
            ),
            ("rôle", a.role.is_some(), f.role.is_some(), a.role == f.role),
            ("mention", a.mention, f.mention, a.mention == f.mention),
            (
                "iframe sans titre",
                a.iframe_sans_titre,
                f.iframe_sans_titre,
                a.iframe_sans_titre == f.iframe_sans_titre,
            ),
        ];
        for (quoi, attendu, trouve, egal) in paires {
            attendus += usize::from(attendu);
            trouves += usize::from(attendu && egal);
            if trouve && !egal {
                en_trop.push(format!("{nom} : {quoi} {f:?}"));
            }
        }
    }
    assert!(en_trop.is_empty(), "{en_trop:?}");
    assert!(attendus >= 10, "corpus trop mince : {attendus}");
    assert!(trouves * 10 >= attendus * 7, "rappel {trouves}/{attendus}");
}
