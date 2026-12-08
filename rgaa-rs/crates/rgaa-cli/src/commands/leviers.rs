//! `rgaa leviers` : la barrière de revue humaine des propositions de leviers
//! (PRD F-VEI-5, R13). Aucun outil MCP n'expose cette décision.
//!
//! La décision est une approbation de livrable (F-CTL-3, #573) signée avec la
//! clé du relecteur sur les octets exacts de la proposition.

use std::io::Write;
use std::path::{Path, PathBuf};

use rgaa_leviers::{dossier_propositions, Proposition, MAX_PROPOSITION_BYTES};
use rgaa_remediation::{deliverable_hash, ApprovalKey, DeliverableApproval, DeliverableDecision};

use crate::commands::approve::{load_key, load_or_create_key};
use crate::CliError;

#[derive(Debug, clap::Args)]
pub struct LeviersArgs {
    /// Published lever registry (TOML).
    #[clap(long, env = "RGAA_COMPTE_LEVIERS", global = true)]
    pub registre: Option<PathBuf>,
    #[command(subcommand)]
    pub command: LeviersCommand,
}

#[derive(Debug, clap::Subcommand)]
pub enum LeviersCommand {
    /// List the proposals and their status.
    List,
    /// Print one proposal as a readable diff.
    Show { id: String },
    /// Sign the proposal and publish it in the registry.
    Approve {
        id: String,
        /// Your personal reviewer account.
        #[clap(long)]
        reviewer: String,
        /// Opportunity rules (TOML): a lever they use cannot be removed.
        #[clap(long, env = "RGAA_COMPTE_REGLES")]
        regles: Option<PathBuf>,
    },
    /// Sign a refusal; the registry is not touched.
    Reject {
        id: String,
        #[clap(long)]
        reviewer: String,
        #[clap(long)]
        reason: String,
    },
}

/// `key_file` is resolved before any project `.env` is loaded, as for `deliver`.
pub fn run(args: LeviersArgs, key_file: Option<PathBuf>) -> Result<i32, CliError> {
    let registre = args.registre.ok_or_else(|| {
        CliError::invalid_input("no lever registry: pass --registre or set RGAA_COMPTE_LEVIERS")
    })?;
    let key_file = key_file.ok_or_else(|| {
        CliError::execution("no config directory: set RGAA_APPROVAL_KEY_FILE to a private file")
    })?;
    match args.command {
        LeviersCommand::List => {
            for (id, statut, proposition) in lister(&registre, &key_file)? {
                println!("{id}  {statut}  {:?}", proposition.levier_id);
            }
        }
        LeviersCommand::Show { id } => {
            let (octets, proposition) = lire(&registre, &id)?;
            println!(
                "statut : {}\n{}",
                statut(&registre, &id, &octets, &key_file),
                proposition.diff()
            );
        }
        LeviersCommand::Approve {
            id,
            reviewer,
            regles,
        } => {
            if regles.is_none() {
                eprintln!("warning: opportunity rules not checked (no --regles)");
            }
            let key = load_or_create_key(&key_file)?;
            decider(
                &registre,
                &id,
                &reviewer,
                DeliverableDecision::Approved,
                regles.as_deref(),
                &key,
            )?;
            println!("approuvée : {id}");
        }
        LeviersCommand::Reject {
            id,
            reviewer,
            reason,
        } => {
            let key = load_or_create_key(&key_file)?;
            decider(
                &registre,
                &id,
                &reviewer,
                DeliverableDecision::Refused { reason },
                None,
                &key,
            )?;
            println!("rejetée : {id}");
        }
    }
    Ok(0)
}

fn erreur(chemin: &Path, cause: impl std::fmt::Display) -> CliError {
    CliError::execution(format!("{}: {cause}", chemin.display()))
}

fn lire_borne(chemin: &Path, max: usize) -> Result<Vec<u8>, CliError> {
    let metadata = std::fs::symlink_metadata(chemin).map_err(|e| erreur(chemin, e))?;
    if !metadata.is_file() || metadata.len() > max as u64 {
        return Err(erreur(
            chemin,
            "expected a regular file under the size limit",
        ));
    }
    std::fs::read(chemin).map_err(|e| erreur(chemin, e))
}

fn chemin_proposition(registre: &Path, id: &str, suffixe: &str) -> Result<PathBuf, CliError> {
    // The id becomes a file name: only a SHA-256 in hexadecimal is accepted.
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CliError::invalid_input(
            "proposal id must be 64 hex characters",
        ));
    }
    Ok(dossier_propositions(registre).join(format!("{id}{suffixe}")))
}

fn lire(registre: &Path, id: &str) -> Result<(Vec<u8>, Proposition), CliError> {
    let chemin = chemin_proposition(registre, id, ".json")?;
    let octets = lire_borne(&chemin, MAX_PROPOSITION_BYTES)?;
    let proposition = Proposition::lire(&octets, id).map_err(|e| erreur(&chemin, e))?;
    Ok((octets, proposition))
}

fn deliverable_id(id: &str) -> String {
    format!("levier-{id}")
}

/// `proposée`, `approuvée`, `rejetée`, or `décision invalide` for a decision
/// file that the reviewer's key did not sign.
fn statut(registre: &Path, id: &str, octets: &[u8], key_file: &Path) -> String {
    let Ok(chemin) = chemin_proposition(registre, id, ".decision.json") else {
        return "décision invalide".into();
    };
    if !chemin.exists() {
        return "proposée".into();
    }
    let decision = lire_borne(&chemin, MAX_PROPOSITION_BYTES)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<DeliverableApproval>(&bytes).ok());
    let (Some(decision), Ok(key)) = (decision, load_key(key_file)) else {
        return "décision invalide".into();
    };
    match decision.ensure_sendable(&deliverable_id(id), octets, &key) {
        Ok(()) => format!("approuvée par {:?}", decision.reviewer),
        Err(rgaa_remediation::DeliverableError::Refused(motif)) => {
            format!("rejetée par {:?} ({motif:?})", decision.reviewer)
        }
        Err(_) => "décision invalide".into(),
    }
}

fn lister(
    registre: &Path,
    key_file: &Path,
) -> Result<Vec<(String, String, Proposition)>, CliError> {
    let dossier = dossier_propositions(registre);
    if !dossier.exists() {
        return Ok(Vec::new());
    }
    let mut ids = Vec::new();
    for entree in std::fs::read_dir(&dossier).map_err(|e| erreur(&dossier, e))? {
        let nom = entree.map_err(|e| erreur(&dossier, e))?.file_name();
        if let Some(id) = nom.to_str().and_then(|nom| nom.strip_suffix(".json")) {
            if !id.ends_with(".decision") {
                ids.push(id.to_string());
            }
        }
    }
    ids.sort();
    let mut lignes = Vec::new();
    for id in ids {
        // One altered file must not hide the others.
        match lire(registre, &id) {
            Ok((octets, proposition)) => {
                let statut = statut(registre, &id, &octets, key_file);
                lignes.push((id, statut, proposition));
            }
            Err(error) => eprintln!("{error}"),
        }
    }
    Ok(lignes)
}

/// Lock file held while a decision is written, removed on drop.
struct Verrou(PathBuf);

impl Verrou {
    fn prendre(registre: &Path) -> Result<Self, CliError> {
        let mut chemin = registre.as_os_str().to_owned();
        chemin.push(".lock");
        let chemin = PathBuf::from(chemin);
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&chemin)
            .map_err(|e| {
                erreur(
                    &chemin,
                    format!("another decision is running, or remove this stale lock: {e}"),
                )
            })?;
        Ok(Self(chemin))
    }
}

impl Drop for Verrou {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Replaces the registry atomically, keeping its permissions.
fn publier(registre: &Path, contenu: &str) -> std::io::Result<()> {
    let parent = registre
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(contenu.as_bytes())?;
    temp.as_file()
        .set_permissions(std::fs::metadata(registre)?.permissions())?;
    temp.as_file().sync_all()?;
    temp.persist(registre).map(|_| ()).map_err(|e| e.error)
}

/// Signs `decision` and, for an approval, publishes the proposal. This is the
/// only code path that writes the registry.
fn decider(
    registre: &Path,
    id: &str,
    reviewer: &str,
    decision: DeliverableDecision,
    regles: Option<&Path>,
    key: &ApprovalKey,
) -> Result<(), CliError> {
    let chemin_decision = chemin_proposition(registre, id, ".decision.json")?;
    let chemin = chemin_proposition(registre, id, ".json")?;
    let _verrou = Verrou::prendre(registre)?;
    if chemin_decision.exists() {
        return Err(erreur(&chemin_decision, "proposal already decided"));
    }
    let octets = lire_borne(&chemin, MAX_PROPOSITION_BYTES)?;
    let approbation = DeliverableApproval::sign(
        &deliverable_id(id),
        &deliverable_hash(&octets),
        reviewer,
        decision,
        key,
    )
    .map_err(|e| CliError::invalid_input(e.to_string()))?;

    // Everything is checked before anything is written. A refusal needs no
    // check: even an unreadable proposal can be rejected.
    let nouveau = if approbation.decision == DeliverableDecision::Approved {
        let proposition = Proposition::lire(&octets, id).map_err(|e| erreur(&chemin, e))?;
        if let (None, Some(regles)) = (&proposition.apres, regles) {
            verifier_regles(regles, &proposition.levier_id)?;
        }
        let source = lire_borne(registre, rgaa_leviers::MAX_REGISTRE_BYTES)?;
        let source = String::from_utf8(source).map_err(|e| erreur(registre, e))?;
        let aujourd_hui = chrono::Utc::now().date_naive();
        Some(
            rgaa_leviers::appliquer(&source, &proposition, aujourd_hui)
                .map_err(|e| erreur(registre, e))?,
        )
    } else {
        None
    };

    // The signed record is written first: no lever is published without one.
    let json =
        serde_json::to_vec_pretty(&approbation).map_err(|e| CliError::execution(e.to_string()))?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&chemin_decision)
        .and_then(|mut fichier| fichier.write_all(&json))
        .map_err(|e| erreur(&chemin_decision, e))?;
    if let Some(nouveau) = nouveau {
        if let Err(error) = publier(registre, &nouveau) {
            let _ = std::fs::remove_file(&chemin_decision);
            return Err(erreur(registre, error));
        }
    }
    Ok(())
}

fn verifier_regles(chemin: &Path, levier_id: &str) -> Result<(), CliError> {
    let source = lire_borne(chemin, rgaa_opportunites::MAX_OPPORTUNITES_BYTES)?;
    let source = String::from_utf8(source).map_err(|e| erreur(chemin, e))?;
    let regles = rgaa_opportunites::depuis_toml(&source).map_err(|e| erreur(chemin, e))?;
    if regles.regles.iter().any(|r| r.levier_id == levier_id) {
        return Err(erreur(
            chemin,
            format!("lever {levier_id:?} is still used by an opportunity rule"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgaa_leviers::{identifiant, preparer, Contenu, Operation};

    const REGISTRE: &str = "schema_version = 1\nleviers = []\n";

    struct Banc {
        _dir: tempfile::TempDir,
        registre: PathBuf,
        key_file: PathBuf,
        id: String,
    }

    impl Banc {
        fn publie(&self) -> String {
            std::fs::read_to_string(&self.registre).unwrap()
        }

        fn statut(&self) -> String {
            let (octets, _) = lire(&self.registre, &self.id).unwrap();
            statut(&self.registre, &self.id, &octets, &self.key_file)
        }

        fn decider(&self, decision: DeliverableDecision, reviewer: &str) -> Result<(), CliError> {
            let key = load_or_create_key(&self.key_file).unwrap();
            decider(&self.registre, &self.id, reviewer, decision, None, &key)
        }
    }

    /// A registry with one pending "add" proposal.
    fn banc() -> Banc {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let registre = dir.path().join("leviers.toml");
        std::fs::write(&registre, REGISTRE).unwrap();
        let aujourd_hui = chrono::Utc::now().date_naive();
        let octets = preparer(
            REGISTRE,
            Operation::Ajout,
            "levier-test",
            Some(Contenu {
                texte: "Levier-test fictif".into(),
                etat: "levier-test".into(),
                date: "2026-01-01".into(),
                source: "https://example.invalid/texte".into(),
            }),
            "https://example.invalid/veille",
            &aujourd_hui.to_string(),
            aujourd_hui,
        )
        .unwrap()
        .octets()
        .unwrap();
        let id = identifiant(&octets);
        let dossier = dossier_propositions(&registre);
        std::fs::create_dir(&dossier).unwrap();
        std::fs::write(dossier.join(format!("{id}.json")), octets).unwrap();
        Banc {
            key_file: dir.path().join("approval.key"),
            _dir: dir,
            registre,
            id,
        }
    }

    #[test]
    fn a_pending_proposal_leaves_the_registry_untouched() {
        let banc = banc();
        assert_eq!(banc.statut(), "proposée");
        assert_eq!(lister(&banc.registre, &banc.key_file).unwrap().len(), 1);
        assert_eq!(banc.publie(), REGISTRE);
    }

    #[test]
    fn approval_publishes_once_with_the_review_date() {
        let banc = banc();
        banc.decider(DeliverableDecision::Approved, "relectrice")
            .unwrap();
        assert_eq!(banc.statut(), "approuvée par \"relectrice\"");
        let registre = rgaa_leviers::charger(&banc.publie()).unwrap();
        assert_eq!(registre.leviers[0].id, "levier-test");
        assert_eq!(
            registre.leviers[0].date_revue_humaine,
            Some(chrono::Utc::now().date_naive().to_string())
        );
        assert!(banc
            .decider(DeliverableDecision::Approved, "relectrice")
            .is_err());
        assert!(!Path::new(&format!("{}.lock", banc.registre.display())).exists());
    }

    #[test]
    fn rejection_leaves_the_registry_untouched_and_is_final() {
        let banc = banc();
        let refus = DeliverableDecision::Refused {
            reason: "texte non promulgué".into(),
        };
        banc.decider(refus, "relecteur").unwrap();
        assert_eq!(
            banc.statut(),
            "rejetée par \"relecteur\" (\"texte non promulgué\")"
        );
        assert!(banc
            .decider(DeliverableDecision::Approved, "relecteur")
            .is_err());
        assert_eq!(banc.publie(), REGISTRE);
    }

    #[test]
    fn approval_needs_an_identified_reviewer_and_the_deposited_bytes() {
        let banc = banc();
        assert!(banc.decider(DeliverableDecision::Approved, " ").is_err());
        let chemin = chemin_proposition(&banc.registre, &banc.id, ".json").unwrap();
        let altere = std::fs::read_to_string(&chemin)
            .unwrap()
            .replace("Levier-test fictif", "Texte substitué");
        std::fs::write(chemin, altere).unwrap();
        assert!(banc
            .decider(DeliverableDecision::Approved, "relecteur")
            .is_err());
        assert_eq!(banc.publie(), REGISTRE);
    }

    #[test]
    fn a_hand_written_decision_is_not_an_approval() {
        let banc = banc();
        let chemin = chemin_proposition(&banc.registre, &banc.id, ".decision.json").unwrap();
        std::fs::write(chemin, r#"{"decision":"approved"}"#).unwrap();
        assert_eq!(banc.statut(), "décision invalide");
        assert_eq!(banc.publie(), REGISTRE);
    }

    #[test]
    fn a_lever_used_by_a_rule_cannot_be_removed() {
        let dir = tempfile::tempdir().unwrap();
        let regles = dir.path().join("regles.toml");
        std::fs::write(
            &regles,
            "schema_version = 1\n[[regles]]\nid = \"r\"\noffre_id = \"o\"\n\
             origine = \"verdict_automatique\"\ncontroles_rgaa = [\"1.1\"]\nmecanismes = []\n\
             levier_id = \"levier-test\"\n",
        )
        .unwrap();
        assert!(verifier_regles(&regles, "levier-test").is_err());
        assert!(verifier_regles(&regles, "autre").is_ok());
    }
}
