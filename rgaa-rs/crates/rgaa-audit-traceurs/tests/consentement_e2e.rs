//! Parcours de consentement sous Obscura (F-MES-6), sans réseau réel.
//!
//! Un serveur local joue à la fois le site et le proxy HTTP d'Obscura (`HTTP_PROXY`) : le traceur
//! `www.google-analytics.com`, présent dans les listes, est « appelé » sans quitter la machine.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

use rgaa_audit_traceurs::consentement::{Banniere, ParcoursConsentement, RapportConsentement};
use rgaa_audit_traceurs::Nature;
use rgaa_core::CriterionStatus;
use rgaa_obscura::ObscuraBridge;

static E2E_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Sert les fixtures ; toute requête vers un autre hôte (le traceur) reçoit un script vide.
fn serve() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("port local");
    let port = listener.local_addr().expect("adresse").port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut buf = [0; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let cible = String::from_utf8_lossy(&buf[..n])
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .to_owned();
                let (hote, chemin) = match cible.strip_prefix("http://") {
                    Some(reste) => reste.split_once('/').unwrap_or((reste, "")),
                    None => ("127.0.0.1", cible.trim_start_matches('/')),
                };
                let (mime, corps) = if hote.starts_with("127.0.0.1") && chemin.ends_with(".html") {
                    let fichier = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("tests/fixtures")
                        .join(chemin);
                    ("text/html", std::fs::read(fichier).unwrap_or_default())
                } else {
                    ("text/javascript", b"void 0".to_vec())
                };
                let tete = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                    corps.len()
                );
                let _ = stream
                    .write_all(tete.as_bytes())
                    .and_then(|()| stream.write_all(&corps));
            });
        }
    });
    port
}

async fn parcourir(fixture: &str) -> RapportConsentement {
    rgaa_test_corpus::e2e::allow_private_network();
    let port = serve();
    // Hérités par `obscura serve` ; `NO_PROXY` garde le client CDP du pont hors du proxy.
    std::env::set_var("HTTP_PROXY", format!("http://127.0.0.1:{port}"));
    std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
    let mut bridge = ObscuraBridge::new()
        .with_ephemeral_port()
        .expect("port CDP éphémère");
    bridge.start_server().await.expect("serveur Obscura");
    let tout = |_: &str| true;
    ParcoursConsentement::parcourir(
        &bridge,
        &format!("http://127.0.0.1:{port}/{fixture}"),
        Some(&tout),
    )
    .await
    .expect("parcours")
}

fn connus(requetes: &[rgaa_audit_traceurs::RequeteTierce]) -> usize {
    requetes
        .iter()
        .filter(|r| matches!(r.nature, Nature::TraceurConnu(_)))
        .count()
}

#[tokio::test]
async fn traceur_charge_seulement_apres_acceptation() {
    if !rgaa_test_corpus::e2e::enabled("consentement_conforme") {
        return;
    }
    let _guard = E2E_LOCK.lock().await;
    let rapport = parcourir("consentement-conforme.html").await;
    assert!(
        matches!(&rapport.banniere, Banniere::Reconnue { cmp, .. } if cmp == "didomi"),
        "{rapport:#?}"
    );
    assert_eq!(connus(&rapport.avant.requetes_tierces), 0, "{rapport:#?}");
    assert_eq!(connus(&rapport.malgre_refus), 0, "{rapport:#?}");
    assert_eq!(connus(&rapport.apres_acceptation), 1, "{rapport:#?}");
    assert_eq!(rapport.statut, CriterionStatus::Pass);
    let noms = |cookies: &Option<Vec<rgaa_audit_traceurs::CookieDepose>>| -> Vec<String> {
        cookies
            .iter()
            .flatten()
            .map(|c| c.cookie.name.clone())
            .collect()
    };
    assert_eq!(noms(&rapport.cookies_apres_refus), ["didomi"]);
    assert_eq!(noms(&rapport.cookies_apres_acceptation), ["_ga"]);
}

#[tokio::test]
async fn traceur_charge_avant_consentement_est_separe_du_reste() {
    if !rgaa_test_corpus::e2e::enabled("consentement_fautif_avant") {
        return;
    }
    let _guard = E2E_LOCK.lock().await;
    let rapport = parcourir("consentement-fautif-avant.html").await;
    assert!(matches!(&rapport.banniere, Banniere::Reconnue { cmp, .. } if cmp == "onetrust"));
    assert_eq!(connus(&rapport.avant.requetes_tierces), 1, "{rapport:#?}");
    // Le traceur chargé avant le clic n'est pas imputé au refus ni à l'acceptation.
    assert_eq!(connus(&rapport.malgre_refus), 0, "{rapport:#?}");
    assert_eq!(connus(&rapport.apres_acceptation), 0, "{rapport:#?}");
    assert_eq!(rapport.statut, CriterionStatus::Fail);
}

#[tokio::test]
async fn traceur_charge_malgre_le_refus() {
    if !rgaa_test_corpus::e2e::enabled("consentement_fautif_refus") {
        return;
    }
    let _guard = E2E_LOCK.lock().await;
    let rapport = parcourir("consentement-fautif-refus.html").await;
    assert!(matches!(&rapport.banniere, Banniere::Reconnue { cmp, .. } if cmp == "tarteaucitron"));
    assert_eq!(connus(&rapport.avant.requetes_tierces), 0, "{rapport:#?}");
    assert_eq!(connus(&rapport.malgre_refus), 1, "{rapport:#?}");
    assert_eq!(rapport.statut, CriterionStatus::Fail);
}

#[tokio::test]
async fn banniere_inconnue_n_est_jamais_cliquee() {
    if !rgaa_test_corpus::e2e::enabled("consentement_inconnu") {
        return;
    }
    let _guard = E2E_LOCK.lock().await;
    let rapport = parcourir("consentement-inconnu.html").await;
    assert!(
        matches!(rapport.banniere, Banniere::NonReconnue { .. }),
        "{rapport:#?}"
    );
    assert!(rapport.libelle.contains("bannière non reconnue, à revoir"));
    // Un clic sur « OK » ou « Non merci » aurait appelé le traceur.
    assert!(rapport.malgre_refus.is_empty() && rapport.apres_acceptation.is_empty());
    assert_eq!(connus(&rapport.avant.requetes_tierces), 0);
    assert_eq!(rapport.statut, CriterionStatus::NeedsReview);
}
