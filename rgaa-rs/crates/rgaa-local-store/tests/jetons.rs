//! F-CPT-6 : aucun jeton dans les journaux ni les bundles ; révocation effective.

use rgaa_local_store::{ErreurJeton, JetonAcces, MagasinJetons, Storage};
use std::io::Write;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const VALEUR: &str = "jeton-synthetique-a-ne-jamais-divulguer";

fn jeton() -> JetonAcces {
    JetonAcces::new(VALEUR).expect("jeton non vide")
}

#[derive(Clone, Default)]
struct Journal(Arc<Mutex<Vec<u8>>>);

impl Write for Journal {
    fn write(&mut self, tampon: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("journal").extend_from_slice(tampon);
        Ok(tampon.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn le_jeton_napparait_ni_dans_les_journaux_ni_dans_debug_display_serialize() {
    let racine = tempfile::tempdir().expect("répertoire temporaire");
    let magasin = MagasinJetons::new(racine.path());
    let compte = Uuid::new_v4();
    let journal = Journal::default();
    let ecrivain = journal.clone();
    let abonne = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || ecrivain.clone())
        .finish();

    tracing::subscriber::with_default(abonne, || {
        magasin
            .enregistrer(compte, "search-console", &jeton())
            .expect("enregistrer");
        let lu = magasin.lire(compte, "search-console").expect("lire");
        assert_eq!(lu.exposer(), VALEUR);
        // Un appelant négligent qui journalise le jeton n'écrit que le masque.
        tracing::error!(jeton = ?lu, affiche = %lu, "usage");
        // Arguments inversés : l'erreur ne reprend pas la valeur.
        let erreur = magasin.lire(compte, VALEUR.to_uppercase().as_str());
        tracing::error!(?erreur, "refus");
        magasin
            .revoquer(compte, "search-console")
            .expect("révoquer");
    });

    let journal = String::from_utf8(journal.0.lock().expect("journal").clone()).expect("utf-8");
    assert!(journal.contains("jeton d'accès révoqué"), "rien capturé");
    assert!(!journal.to_lowercase().contains(VALEUR), "{journal}");

    let rendu = format!(
        "{:?} {} {}",
        jeton(),
        jeton(),
        serde_json::to_string(&[jeton()]).expect("sérialiser")
    );
    assert!(!rendu.contains(VALEUR), "{rendu}");
}

#[test]
fn le_jeton_nentre_ni_dans_la_base_ni_dans_un_bundle_exporte() {
    let racine = tempfile::tempdir().expect("répertoire temporaire");
    let magasin = MagasinJetons::new(racine.path().join("jetons"));
    magasin
        .enregistrer(Uuid::new_v4(), "depot", &jeton())
        .expect("enregistrer");

    let base = racine.path().join("audits.db");
    let stockage = Storage::new(&base).expect("base");
    let audit: rgaa_core::AuditResult = serde_json::from_value(serde_json::json!({
        "audit_id": "a1", "url": "https://example.com", "pages": [],
        "total_criteria": 0, "passed": 0, "failed": 0, "na": 0,
        "overall_compliance": 0.0, "taux_global": 0.0, "coverage_percent": 0.0,
        "etat_conformite": "partielle", "duration_ms": 1
    }))
    .expect("audit");
    stockage.save_audit(&audit).expect("sauver");
    let relu = stockage.get_audit("a1").expect("relire").expect("présent");
    let bundle = rgaa_core::AuditBundle::try_from(relu).expect("bundle");

    assert!(!serde_json::to_string(&bundle)
        .expect("exporter")
        .contains(VALEUR));
    let octets = std::fs::read(&base).expect("lire la base");
    assert!(!octets.windows(VALEUR.len()).any(|f| f == VALEUR.as_bytes()));
}

#[test]
fn revocation_rotation_et_liste_par_compte_et_par_connecteur() {
    let racine = tempfile::tempdir().expect("répertoire temporaire");
    let magasin = MagasinJetons::new(racine.path());
    let (compte, autre) = (Uuid::new_v4(), Uuid::new_v4());
    for connecteur in ["ga4", "depot"] {
        magasin
            .enregistrer(compte, connecteur, &jeton())
            .expect("enregistrer");
    }
    assert_eq!(magasin.lister(compte).expect("lister"), ["depot", "ga4"]);
    assert!(magasin.lister(autre).expect("lister").is_empty());
    assert!(matches!(
        magasin.lire(autre, "ga4"),
        Err(ErreurJeton::Absent)
    ));

    let nouveau = JetonAcces::new("second-jeton-synthetique").expect("jeton");
    magasin
        .enregistrer(compte, "ga4", &nouveau)
        .expect("rotation");
    assert_eq!(
        magasin.lire(compte, "ga4").expect("lire").exposer(),
        "second-jeton-synthetique"
    );

    magasin.revoquer(compte, "ga4").expect("révoquer");
    assert!(matches!(
        magasin.lire(compte, "ga4"),
        Err(ErreurJeton::Absent)
    ));
    assert!(matches!(
        magasin.revoquer(compte, "ga4"),
        Err(ErreurJeton::Absent)
    ));
    assert_eq!(magasin.lister(compte).expect("lister"), ["depot"]);
    // Effacement effectif : aucun fichier, temporaire compris, ne garde la valeur.
    let dossier = racine.path().join(compte.to_string());
    assert_eq!(std::fs::read_dir(dossier).expect("dossier").count(), 1);
}

#[test]
fn refuse_le_vide_et_les_noms_qui_sortent_du_magasin() {
    assert!(matches!(JetonAcces::new("  "), Err(ErreurJeton::Vide)));
    let racine = tempfile::tempdir().expect("répertoire temporaire");
    let magasin = MagasinJetons::new(racine.path());
    for nom in ["", "..", "../x", "a/b", ".cache"] {
        assert!(matches!(
            magasin.enregistrer(Uuid::new_v4(), nom, &jeton()),
            Err(ErreurJeton::Connecteur)
        ));
    }
}

#[cfg(unix)]
#[test]
fn les_fichiers_sont_prives_et_un_fichier_expose_est_refuse() {
    use std::os::unix::fs::PermissionsExt;

    let racine = tempfile::tempdir().expect("répertoire temporaire");
    let magasin = MagasinJetons::new(racine.path().join("jetons"));
    let compte = Uuid::new_v4();
    magasin
        .enregistrer(compte, "ga4", &jeton())
        .expect("enregistrer");
    let dossier = racine.path().join("jetons").join(compte.to_string());
    let fichier = dossier.join("ga4");
    let mode = |chemin: &std::path::Path| {
        std::fs::metadata(chemin)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777
    };
    assert_eq!(mode(&dossier), 0o700);
    assert_eq!(mode(&fichier), 0o600);

    std::fs::set_permissions(&fichier, std::fs::Permissions::from_mode(0o644)).expect("chmod");
    assert!(matches!(
        magasin.lire(compte, "ga4"),
        Err(ErreurJeton::Expose)
    ));

    std::os::unix::fs::symlink(&fichier, dossier.join("lien")).expect("lien");
    assert!(matches!(
        magasin.lire(compte, "lien"),
        Err(ErreurJeton::Expose)
    ));
}
