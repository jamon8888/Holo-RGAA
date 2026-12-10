//! Fixtures par robot (F-AUD-6), hors réseau : la collecte est construite à la main.

use rgaa_audit_lisibilite_ia::{Acces, AuditError, LisibiliteIaAuditor, Rapport};
use rgaa_collecteur_domaine::{
    CollecteRobots, FichierRobots, Lecture, PreuveRobots, ReponseRobots,
};
use rgaa_core::CriterionStatus::{self, Fail, NeedsReview, Pass};

/// `(jeton écrit par l'éditeur, peut passer outre robots.txt)`. Recopié ici à dessein : une
/// faute de frappe ou un retrait dans `controles.toml` doit faire échouer ces tests.
const ROBOTS: [(&str, bool); 18] = [
    ("GPTBot", false),
    ("OAI-SearchBot", false),
    ("ChatGPT-User", true),
    ("ClaudeBot", false),
    ("Claude-SearchBot", false),
    ("Claude-User", false),
    ("PerplexityBot", false),
    ("Perplexity-User", true),
    ("Google-Extended", false),
    ("Applebot-Extended", false),
    ("CCBot", false),
    ("meta-externalagent", false),
    ("meta-webindexer", false),
    ("meta-externalfetcher", true),
    ("Amazonbot", false),
    ("MistralAI-Training", false),
    ("MistralAI-Index", false),
    ("MistralAI-User", false),
];

const PAGES: [&str; 2] = [
    "https://exemple.test/",
    "https://exemple.test/blog/article?page=2",
];

fn reponse(statut: u16, contenu: &str) -> Lecture<ReponseRobots> {
    Lecture::Lue(ReponseRobots {
        statut,
        contenu: contenu.into(),
        tronque: false,
    })
}

fn collecte(pages: &[&str], fichiers: Vec<(&str, Lecture<ReponseRobots>)>) -> CollecteRobots {
    let preuve = PreuveRobots {
        pages: pages.iter().map(|p| (*p).to_owned()).collect(),
        fichiers: fichiers
            .into_iter()
            .map(|(url, reponse)| FichierRobots {
                url: url.into(),
                reponse,
            })
            .collect(),
    };
    CollecteRobots {
        sha256: preuve.sha256().unwrap(),
        preuve,
        collectee_le: chrono::Utc::now(),
    }
}

fn auditer(lecture: Lecture<ReponseRobots>) -> Rapport {
    let fichiers = vec![("https://exemple.test/robots.txt", lecture)];
    LisibiliteIaAuditor::auditer(&collecte(&PAGES, fichiers)).unwrap()
}

/// `(statut, accès de chaque page)` pour un robot.
fn issue(rapport: &Rapport, robot: &str) -> (CriterionStatus, Vec<Acces>) {
    let verdict = &rapport.verdicts[&format!("ia.robots.{}", robot.to_lowercase())];
    assert_eq!(verdict.robot, robot);
    assert_eq!(verdict.empreinte_collecte, rapport.empreinte_collecte);
    (
        verdict.statut.clone(),
        verdict.pages.iter().map(|p| p.acces).collect(),
    )
}

#[test]
fn les_donnees_declarent_ces_robots_avec_leur_source() {
    let controles = LisibiliteIaAuditor::controles().unwrap();
    let declares: Vec<(&str, bool)> = controles
        .iter()
        .map(|c| (c.robot.as_str(), c.reserve.is_some()))
        .collect();
    assert_eq!(declares, ROBOTS);
    for controle in controles {
        assert_eq!(
            controle.id,
            format!("ia.robots.{}", controle.robot.to_lowercase())
        );
        assert!(controle.source.starts_with("https://"), "{}", controle.id);
        assert_eq!(controle.consulte_le.len(), 10, "{}", controle.id);
    }
}

#[test]
fn chaque_robot_bloque_seul_par_son_groupe() {
    for (robot, reserve) in ROBOTS {
        let contenu = format!("User-agent: *\nAllow: /\n\nUser-agent: {robot}\nDisallow: /\n");
        let rapport = auditer(reponse(200, &contenu));
        let attendu = if reserve { NeedsReview } else { Fail };
        assert_eq!(
            issue(&rapport, robot),
            (attendu, vec![Acces::Bloque; 2]),
            "{robot}"
        );
        for (autre, _) in ROBOTS.iter().filter(|(autre, _)| *autre != robot) {
            assert_eq!(
                issue(&rapport, autre),
                (Pass, vec![Acces::Autorise; 2]),
                "{autre} quand {robot} est bloqué"
            );
        }
    }
}

#[test]
fn chaque_robot_autorise_seul_quand_tout_le_reste_est_bloque() {
    for (robot, _) in ROBOTS {
        let contenu = format!("User-agent: {robot}\nDisallow:\n\nUser-agent: *\nDisallow: /\n");
        let rapport = auditer(reponse(200, &contenu));
        assert_eq!(
            issue(&rapport, robot),
            (Pass, vec![Acces::Autorise; 2]),
            "{robot}"
        );
        for (autre, reserve) in ROBOTS.iter().filter(|(autre, _)| *autre != robot) {
            let attendu = if *reserve { NeedsReview } else { Fail };
            assert_eq!(issue(&rapport, autre).0, attendu, "{autre}");
        }
    }
}

#[test]
fn le_blocage_d_une_seule_page_est_dit_page_par_page() {
    let contenu = "User-agent: GPTBot\nDisallow: /blog/\nAllow: /blog/public/\n";
    let rapport = auditer(reponse(200, contenu));
    assert_eq!(
        issue(&rapport, "GPTBot"),
        (Fail, vec![Acces::Autorise, Acces::Bloque])
    );
    let verdict = &rapport.verdicts["ia.robots.gptbot"];
    assert_eq!(
        verdict.libelle,
        "GPTBot : bloqué par robots.txt sur 1 page(s) sur 2"
    );
    assert_eq!(
        verdict.pages[1].motif,
        "« Disallow: /blog/ » du groupe « gptbot »"
    );
}

#[test]
fn la_requete_de_l_url_compte() {
    let rapport = auditer(reponse(200, "User-agent: *\nDisallow: /*?page=\n"));
    assert_eq!(
        issue(&rapport, "CCBot"),
        (Fail, vec![Acces::Autorise, Acces::Bloque])
    );
}

#[test]
fn issues_de_la_lecture_selon_la_rfc() {
    for (lecture, statut, acces) in [
        (reponse(404, ""), Pass, Acces::Autorise),
        (reponse(410, ""), Pass, Acces::Autorise),
        (reponse(301, ""), Pass, Acces::Autorise),
        (reponse(500, ""), Fail, Acces::Bloque),
        (reponse(503, ""), Fail, Acces::Bloque),
        (reponse(403, ""), NeedsReview, Acces::Inconnu),
        (reponse(429, ""), NeedsReview, Acces::Inconnu),
        (Lecture::Echec("délai".into()), NeedsReview, Acces::Inconnu),
    ] {
        let rapport = auditer(lecture.clone());
        assert_eq!(
            issue(&rapport, "ClaudeBot"),
            (statut, vec![acces; 2]),
            "{lecture:?}"
        );
    }
}

#[test]
fn chaque_origine_a_son_fichier() {
    let pages = ["https://a.test/x", "https://b.test/x", "https://c.test/x"];
    let fichiers = vec![
        ("https://a.test/robots.txt", reponse(200, "")),
        (
            "https://b.test/robots.txt",
            reponse(200, "User-agent: *\nDisallow: /\n"),
        ),
    ];
    let rapport = LisibiliteIaAuditor::auditer(&collecte(&pages, fichiers)).unwrap();
    assert_eq!(
        issue(&rapport, "PerplexityBot"),
        (Fail, vec![Acces::Autorise, Acces::Bloque, Acces::Inconnu])
    );
}

#[test]
fn une_preuve_alteree_est_refusee() {
    let mut collecte = collecte(&PAGES, vec![]);
    collecte.preuve.pages.pop();
    assert!(matches!(
        LisibiliteIaAuditor::auditer(&collecte),
        Err(AuditError::EmpreinteIncoherente)
    ));
}
