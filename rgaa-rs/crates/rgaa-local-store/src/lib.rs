//! Mode Local of the audit storage contract (ADR 0009): one SQLite file,
//! `~/.rgaa/audits.db`, read and written by the TUI, `rgaa history` and the
//! MCP servers alike.

mod jetons;
pub use jetons::{ErreurJeton, JetonAcces, MagasinJetons};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditSummary {
    pub id: String,
    pub url: String,
    pub taux_global: f64,
    pub etat_conformite: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("content_conflict: audit {0} is already stored with different content")]
    Conflict(String),
    #[error("audit_id is required")]
    InvalidAuditId,
    #[error("cannot locate a home directory to store audits in; set HOME")]
    NoHomeDirectory,
}

pub struct Storage {
    conn: Connection,
}

impl Storage {
    /// Opens (creating if needed) the audit database at `db_path`.
    ///
    /// The directory and the file are restricted to the owner on Unix.
    /// `create_dir_all` and SQLite both apply the process umask, which is
    /// commonly 022 — leaving `~/.rgaa` world-readable. A stored audit holds
    /// every URL crawled, page titles and the full evaluation, so on a shared
    /// host that is a real disclosure. Nothing wrote to this database before,
    /// so the permissions never mattered; now they do.
    pub fn new(db_path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
            restrict_to_owner(parent, 0o700)?;
        }
        let conn = Connection::open(db_path)?;
        restrict_to_owner(db_path, 0o600)?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS audits (
                id TEXT PRIMARY KEY,
                url TEXT NOT NULL,
                data TEXT NOT NULL,
                taux_global REAL NOT NULL,
                etat_conformite TEXT NOT NULL,
                created_at TEXT NOT NULL
            )",
            [],
        )?;
        Ok(Self { conn })
    }

    /// Stores `audit` under its own `audit_id` and returns that id (ADR 0009:
    /// one canonical id, no second row id). Saving the same id with the same content again is a no-op;
    /// the same id with different content is a [`StorageError::Conflict`],
    /// never a silent replacement.
    pub fn save_audit(&self, audit: &rgaa_core::AuditResult) -> Result<String, StorageError> {
        if audit.audit_id.trim().is_empty() {
            return Err(StorageError::InvalidAuditId);
        }
        let id = audit.audit_id.clone();
        let data = serde_json::to_string(audit)?;
        let created_at = chrono::Utc::now().to_rfc3339();
        let inserted = self.conn.execute(
            "INSERT INTO audits (id, url, data, taux_global, etat_conformite, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT(id) DO NOTHING",
            params![
                id,
                &audit.url,
                &data,
                audit.taux_global,
                &audit.etat_conformite,
                created_at
            ],
        )?;
        if inserted == 0 {
            let existing: String = self.conn.query_row(
                "SELECT data FROM audits WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )?;
            return if existing == data {
                Ok(id)
            } else {
                Err(StorageError::Conflict(id))
            };
        }
        Ok(id)
    }

    pub fn get_audit(&self, id: &str) -> Result<Option<rgaa_core::AuditResult>, StorageError> {
        let mut stmt = self.conn.prepare("SELECT data FROM audits WHERE id = ?1")?;
        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            let data: String = row.get(0)?;
            let audit: rgaa_core::AuditResult = serde_json::from_str(&data)?;
            Ok(Some(audit))
        } else {
            Ok(None)
        }
    }

    pub fn list_audits(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<AuditSummary>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, url, taux_global, etat_conformite, created_at FROM audits ORDER BY created_at DESC, id DESC LIMIT ?1 OFFSET ?2",
        )?;
        let rows = stmt.query_map(
            params![
                limit.clamp(1, 200) as i64,
                offset.min(i64::MAX as usize) as i64
            ],
            |row| {
                let created_str: String = row.get(4)?;
                let created_at = chrono::DateTime::parse_from_rfc3339(&created_str)
                    .map(|dt| dt.with_timezone(&chrono::Utc))
                    .map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            4,
                            rusqlite::types::Type::Text,
                            Box::new(error),
                        )
                    })?;
                Ok(AuditSummary {
                    id: row.get(0)?,
                    url: row.get(1)?,
                    taux_global: row.get(2)?,
                    etat_conformite: row.get(3)?,
                    created_at,
                })
            },
        )?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row?);
        }
        Ok(results)
    }

    pub fn delete_audit(&self, id: &str) -> Result<(), StorageError> {
        let n = self
            .conn
            .execute("DELETE FROM audits WHERE id = ?1", params![id])?;
        if n == 0 {
            return Err(StorageError::NotFound(id.to_string()));
        }
        Ok(())
    }
}

/// Record a finished audit in the local database that the TUI History view
/// and `rgaa history` both read.
///
/// Failures are logged, never propagated: the audit itself succeeded, and
/// losing the bookkeeping must not lose the result the caller is holding.
pub async fn record_audit(audit: &rgaa_core::AuditResult) {
    match storage().await {
        Ok(storage) => {
            if let Err(e) = storage.save_audit(audit) {
                tracing::warn!(error = %e, "failed to record audit in local history");
            }
        }
        Err(e) => tracing::warn!(error = %e, "failed to open the local audit database"),
    }
}

/// Applies `mode` to `path` on Unix; a no-op elsewhere.
///
/// Set after creation rather than via the open call because neither
/// `create_dir_all` nor SQLite takes a mode, and both are subject to the
/// umask. The window between creation and this call is not closed, but it
/// narrows the exposure from permanent to momentary.
#[cfg(unix)]
fn restrict_to_owner(path: &Path, mode: u32) -> Result<(), StorageError> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict_to_owner(_path: &Path, _mode: u32) -> Result<(), StorageError> {
    Ok(())
}

/// The audit database under the user's home directory.
///
/// Fails rather than falling back to the current directory. The old fallback
/// wrote `./.rgaa/audits.db` wherever the process happened to be started —
/// a checkout, a shared temp directory, a web root — which is a surprising
/// place to leave full audit results. Callers treat this as non-fatal: an
/// audit that cannot be recorded is still a completed audit.
pub async fn storage() -> Result<Storage, StorageError> {
    Storage::new(&default_db_path()?)
}

/// `~/.rgaa/audits.db`, the one local database every surface shares.
pub fn default_db_path() -> Result<PathBuf, StorageError> {
    Ok(dirs::home_dir()
        .ok_or(StorageError::NoHomeDirectory)?
        .join(".rgaa")
        .join("audits.db"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    /// A database of its own per test, so the suite never touches
    /// `~/.rgaa/audits.db`.
    fn temp_db() -> (tempfile::TempDir, std::path::PathBuf) {
        let directory = tempfile::tempdir().expect("private temporary directory");
        #[cfg(unix)]
        std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o755))
            .expect("make fixture directory permissive before storage opens it");
        let path = directory.path().join("audits.db");
        (directory, path)
    }

    /// A stored audit holds every crawled URL, page titles and the full
    /// evaluation, so the database must not be readable by other local users.
    /// `create_dir_all` and SQLite both honour the umask, which is commonly
    /// 022, so without an explicit chmod this lands world-readable.
    #[cfg(unix)]
    #[test]
    fn the_database_and_its_directory_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;

        let (_directory, path) = temp_db();
        let _storage = Storage::new(&path).expect("open");

        let dir_mode = std::fs::metadata(path.parent().expect("parent"))
            .expect("dir metadata")
            .permissions()
            .mode()
            & 0o777;
        let file_mode = std::fs::metadata(&path)
            .expect("file metadata")
            .permissions()
            .mode()
            & 0o777;

        assert_eq!(
            dir_mode, 0o700,
            "directory must not be group/world readable"
        );
        assert_eq!(
            file_mode, 0o600,
            "database must not be group/world readable"
        );
    }

    fn audit(url: &str, taux: f64) -> rgaa_core::AuditResult {
        rgaa_core::AuditResult {
            // One pipeline id per audit, as the orchestrator assigns.
            audit_id: format!("pipeline-{url}"),
            navigateur_audit: None,
            url: url.to_string(),
            pages: Vec::new(),
            site_criteria: Vec::new(),
            total_criteria: 0,
            passed: 0,
            failed: 0,
            na: 0,
            overall_compliance: taux,
            taux_global: taux,
            coverage_percent: 0.0,
            automatic_verdict_coverage_percent: 0.0,
            test_evidence_coverage_percent: 0.0,
            verified_compliance_percent: 0.0,
            etat_conformite: "partielle".to_string(),
            duration_ms: 12,
            audit_complete: false,
            audit_type: rgaa_core::AuditType::Complet,
            domain_observations: Vec::new(),
        }
    }

    #[test]
    fn saved_audits_round_trip() {
        let (_directory, path) = temp_db();
        let storage = Storage::new(&path).expect("open database");

        let first = storage
            .save_audit(&audit("https://example.com/one", 40.0))
            .expect("save first");
        let second = storage
            .save_audit(&audit("https://example.com/two", 90.0))
            .expect("save second");
        assert_ne!(first, second, "each audit gets its own id");

        let listed = storage.list_audits(10, 0).expect("list audits");
        assert_eq!(listed.len(), 2);
        let urls: Vec<&str> = listed.iter().map(|a| a.url.as_str()).collect();
        assert!(urls.contains(&"https://example.com/one"));
        assert!(urls.contains(&"https://example.com/two"));

        let stored = storage.get_audit(&second).expect("get audit");
        assert_eq!(
            stored.map(|a| a.taux_global),
            Some(90.0),
            "the full result round-trips, not just the summary"
        );

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn list_honours_the_limit_and_delete_reports_a_miss() {
        let (_directory, path) = temp_db();
        let storage = Storage::new(&path).expect("open database");
        for i in 0..3 {
            storage
                .save_audit(&audit(&format!("https://example.com/{i}"), 50.0))
                .expect("save");
        }

        assert_eq!(storage.list_audits(2, 0).expect("list").len(), 2);
        assert!(matches!(
            storage.delete_audit("no-such-id"),
            Err(StorageError::NotFound(_))
        ));

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn list_paginates_and_clamps_its_page_size() {
        let (_directory, path) = temp_db();
        let storage = Storage::new(&path).expect("open database");
        for i in 0..3 {
            storage
                .save_audit(&audit(&format!("https://example.com/{i}"), i as f64))
                .expect("save");
        }
        storage
            .conn
            .execute(
                "UPDATE audits SET created_at = '2026-01-01T00:00:00+00:00'",
                [],
            )
            .expect("tie timestamps");
        let first = storage.list_audits(0, 0).expect("zero limit clamps to one");
        let second = storage.list_audits(1, 1).expect("second page");
        assert_eq!(first.len(), 1);
        assert_eq!(second.len(), 1);
        assert_ne!(first[0].id, second[0].id);
        let mut ids = [first[0].id.as_str(), second[0].id.as_str()];
        ids.sort_unstable_by(|a, b| b.cmp(a));
        assert_eq!(
            first[0].id, ids[0],
            "equal timestamps sort by descending id"
        );
        assert_eq!(
            storage
                .list_audits(usize::MAX, 0)
                .expect("large limit clamps")
                .len(),
            3
        );
        assert!(storage
            .list_audits(1, usize::MAX)
            .expect("large offset clamps")
            .is_empty());
    }

    /// ADR 0009: the id the pipeline gave the audit is the id it is stored
    /// and read back under, so `audit_url` can hand it out as relisible.
    #[test]
    fn an_audit_is_stored_under_its_own_id_and_resaving_it_is_idempotent() {
        let (_directory, path) = temp_db();
        let storage = Storage::new(&path).expect("open database");
        let original = audit("https://example.com/", 75.0);

        let id = storage.save_audit(&original).expect("save");
        assert_eq!(id, original.audit_id);
        assert_eq!(
            storage.save_audit(&original).expect("same content again"),
            id
        );
        assert_eq!(storage.list_audits(10, 0).expect("list").len(), 1);
        assert_eq!(
            storage.get_audit(&id).expect("get").map(|a| a.audit_id),
            Some(id.clone())
        );

        let mut changed = original.clone();
        changed.taux_global = 10.0;
        assert!(
            matches!(storage.save_audit(&changed), Err(StorageError::Conflict(ref c)) if *c == id),
            "same id, different content must not replace the stored audit"
        );
        assert_eq!(
            storage.get_audit(&id).expect("get").map(|a| a.taux_global),
            Some(75.0)
        );
    }

    #[test]
    fn an_audit_without_an_id_is_rejected() {
        let (_directory, path) = temp_db();
        let storage = Storage::new(&path).expect("open database");
        let mut anonymous = audit("https://example.com/", 50.0);
        anonymous.audit_id = String::new();

        assert!(matches!(
            storage.save_audit(&anonymous),
            Err(StorageError::InvalidAuditId)
        ));
    }
}
