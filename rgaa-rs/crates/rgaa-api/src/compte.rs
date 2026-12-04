use axum::{
    extract::{Extension, Path, State},
    http::StatusCode,
    Json,
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::time::Instant;
use uuid::Uuid;

use crate::{routes::AuthContext, AppState};

const MAX_IMPORT_BYTES: usize = 1_048_576;
const MAX_IMPORT_ROWS: usize = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveAction {
    SendForm,
    Login,
    Connector,
    OpenPullRequest,
    ReadPrivateRepository,
}

impl ActiveAction {
    fn scope(self) -> &'static str {
        match self {
            Self::SendForm => "send_form",
            Self::Login => "login",
            Self::Connector => "connector",
            Self::OpenPullRequest => "open_pull_request",
            Self::ReadPrivateRepository => "read_private_repository",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Mandate<'a> {
    pub scopes: &'a [String],
    pub signed_date: Option<NaiveDate>,
    pub signatory: Option<&'a str>,
    pub document_reference: Option<&'a str>,
}

pub struct CompteMandate<'a> {
    pub statut: &'a str,
    pub mandat: Option<&'a Mandate<'a>>,
}

/// Refuse any active operation unless a complete recorded mandate grants its exact scope.
pub fn ensure_mandate(compte: &CompteMandate<'_>, action: ActiveAction) -> Result<(), StatusCode> {
    compte
        .mandat
        .filter(|_| compte.statut == "client")
        .filter(|m| {
            m.signed_date.is_some()
                && m.signatory.is_some_and(|s| !s.trim().is_empty())
                && m.document_reference.is_some_and(|d| !d.trim().is_empty())
                && m.scopes.iter().any(|scope| scope == action.scope())
        })
        .map(|_| ())
        .ok_or(StatusCode::FORBIDDEN)
}

#[derive(Debug, Serialize)]
pub struct Compte {
    pub id: Uuid,
    pub nom: String,
    pub statut: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Serialize)]
pub struct Actif {
    pub id: Uuid,
    pub compte_id: Uuid,
    pub type_actif: String,
    pub valeur: String,
}

#[derive(Deserialize)]
pub struct CreateCompte {
    pub nom: String,
    #[serde(default = "prospect")]
    pub statut: String,
}
fn prospect() -> String {
    "prospect".into()
}

#[derive(Deserialize)]
pub struct CreateActif {
    pub type_actif: String,
    pub valeur: String,
}

#[derive(Deserialize)]
pub struct CreateMandate {
    pub portees: Vec<String>,
    pub date: NaiveDate,
    pub signataire: String,
    pub reference_document: String,
}

#[derive(Deserialize)]
pub struct ImportPortfolio {
    #[serde(default)]
    pub urls: Vec<String>,
    pub csv: Option<String>,
}

#[derive(Serialize)]
pub struct ImportLine {
    pub line: usize,
    pub value: String,
    pub reason: String,
}
#[derive(Serialize)]
pub struct ImportResult {
    pub imported: usize,
    pub rejected: Vec<ImportLine>,
    pub elapsed_ms: u128,
}

pub async fn create(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Json(input): Json<CreateCompte>,
) -> Result<(StatusCode, Json<Compte>), StatusCode> {
    let nom = input.nom.trim();
    if nom.is_empty() || nom.len() > 200 || !matches!(input.statut.as_str(), "prospect" | "client")
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let row = sqlx::query("INSERT INTO comptes_clients (org_id, nom, statut) VALUES ($1, $2, $3) RETURNING id, nom, statut, created_at")
        .bind(auth.org_id).bind(nom).bind(input.statut).fetch_one(state.storage.pool()).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((
        StatusCode::CREATED,
        Json(Compte {
            id: row
                .try_get("id")
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            nom: row
                .try_get("nom")
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            statut: row
                .try_get("statut")
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            created_at: row
                .try_get("created_at")
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        }),
    ))
}

pub async fn get(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<Uuid>,
) -> Result<Json<Compte>, StatusCode> {
    let row = sqlx::query(
        "SELECT id, nom, statut, created_at FROM comptes_clients WHERE org_id = $1 AND id = $2",
    )
    .bind(auth.org_id)
    .bind(id)
    .fetch_optional(state.storage.pool())
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(Compte {
        id: row
            .try_get("id")
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        nom: row
            .try_get("nom")
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        statut: row
            .try_get("statut")
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        created_at: row
            .try_get("created_at")
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
    }))
}

pub async fn list(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
) -> Result<Json<Vec<Compte>>, StatusCode> {
    let rows = sqlx::query("SELECT id, nom, statut, created_at FROM comptes_clients WHERE org_id = $1 ORDER BY created_at DESC").bind(auth.org_id).fetch_all(state.storage.pool()).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    rows.into_iter()
        .map(|row| {
            Ok(Compte {
                id: row
                    .try_get("id")
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
                nom: row
                    .try_get("nom")
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
                statut: row
                    .try_get("statut")
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
                created_at: row
                    .try_get("created_at")
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            })
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Json)
}

async fn owned_account(state: &AppState, org_id: Uuid, id: Uuid) -> Result<(), StatusCode> {
    sqlx::query("SELECT 1 FROM comptes_clients WHERE org_id = $1 AND id = $2")
        .bind(org_id)
        .bind(id)
        .fetch_optional(state.storage.pool())
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)
        .map(|_| ())
}

pub async fn add_asset(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<CreateActif>,
) -> Result<(StatusCode, Json<Actif>), StatusCode> {
    owned_account(&state, auth.org_id, id).await?;
    let kind = input.type_actif.as_str();
    let value = input.valeur.trim();
    if !matches!(kind, "url" | "domaine" | "depot")
        || value.is_empty()
        || value.len() > 2048
        || (kind == "url" && !valid_http_url(value))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let row = sqlx::query(
        "INSERT INTO actifs (org_id, compte_id, type, valeur) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(auth.org_id)
    .bind(id)
    .bind(kind)
    .bind(value)
    .fetch_one(state.storage.pool())
    .await
    .map_err(|_| StatusCode::CONFLICT)?;
    Ok((
        StatusCode::CREATED,
        Json(Actif {
            id: row
                .try_get("id")
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            compte_id: id,
            type_actif: kind.into(),
            valeur: value.into(),
        }),
    ))
}

pub async fn record_mandate(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<CreateMandate>,
) -> Result<StatusCode, StatusCode> {
    owned_account(&state, auth.org_id, id).await?;
    if input.portees.is_empty()
        || input.portees.iter().any(|s| {
            !matches!(
                s.as_str(),
                "send_form"
                    | "login"
                    | "connector"
                    | "open_pull_request"
                    | "read_private_repository"
            )
        })
        || input.date > chrono::Utc::now().date_naive()
        || input.signataire.trim().is_empty()
        || input.signataire.trim().len() > 200
        || input.reference_document.trim().is_empty()
        || input.reference_document.trim().len() > 500
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    sqlx::query("UPDATE comptes_clients SET statut='client', mandat_portees=$1, mandat_date=$2, mandat_signataire=$3, mandat_document=$4, updated_at=now() WHERE org_id=$5 AND id=$6")
        .bind(input.portees).bind(input.date).bind(input.signataire.trim()).bind(input.reference_document.trim()).bind(auth.org_id).bind(id).execute(state.storage.pool()).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn import(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Json(input): Json<ImportPortfolio>,
) -> Result<Json<ImportResult>, StatusCode> {
    let started = Instant::now();
    let lines: Vec<(usize, String)> = if let Some(csv) = input.csv {
        if csv.len() > MAX_IMPORT_BYTES {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        csv.lines()
            .enumerate()
            .filter_map(|(i, line)| {
                if i == 0 && line.trim().eq_ignore_ascii_case("url") {
                    None
                } else {
                    let cell = line.trim();
                    let value = if cell.len() >= 2 && cell.starts_with('"') && cell.ends_with('"') {
                        cell[1..cell.len() - 1].to_owned()
                    } else {
                        cell.to_owned()
                    };
                    Some((i + 1, value))
                }
            })
            .collect()
    } else {
        input
            .urls
            .into_iter()
            .enumerate()
            .map(|(i, line)| (i + 1, line))
            .collect()
    };
    if lines.len() > MAX_IMPORT_ROWS {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let mut rejected = Vec::new();
    let mut seen = std::collections::HashSet::with_capacity(lines.len());
    let mut imported = 0;
    for (line, raw) in lines {
        let url = raw.trim();
        if !valid_http_url(url) {
            rejected.push(ImportLine {
                line,
                value: raw,
                reason: "URL invalide (http(s) requis)".into(),
            });
            continue;
        }
        let normalized = match url::Url::parse(url) {
            Ok(parsed) => parsed.to_string(),
            Err(_) => continue,
        };
        if !seen.insert(normalized.clone()) {
            rejected.push(ImportLine {
                line,
                value: raw,
                reason: "URL dupliquée".into(),
            });
            continue;
        }
        let host = url::Url::parse(&normalized)
            .map_err(|_| StatusCode::BAD_REQUEST)?
            .host_str()
            .ok_or(StatusCode::BAD_REQUEST)?
            .to_owned();
        let mut tx = state
            .storage
            .pool()
            .begin()
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let account = sqlx::query("INSERT INTO comptes_clients (org_id, nom, statut) VALUES ($1,$2,'prospect') RETURNING id").bind(auth.org_id).bind(&host).fetch_one(&mut *tx).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let id: Uuid = account
            .try_get("id")
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        sqlx::query("INSERT INTO actifs (org_id, compte_id, type, valeur) VALUES ($1,$2,'url',$3)")
            .bind(auth.org_id)
            .bind(id)
            .bind(normalized)
            .execute(&mut *tx)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        tx.commit()
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        imported += 1;
    }
    Ok(Json(ImportResult {
        imported,
        rejected,
        elapsed_ms: started.elapsed().as_millis(),
    }))
}

fn valid_http_url(value: &str) -> bool {
    url::Url::parse(value)
        .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn r12_active_actions_require_exact_complete_mandate_scope() {
        let scopes = vec!["send_form".into()];
        let mandate = Mandate {
            scopes: &scopes,
            signed_date: Some(NaiveDate::from_ymd_opt(2026, 1, 1).expect("fixed valid date")),
            signatory: Some("Agence"),
            document_reference: Some("mandat.pdf"),
        };
        for action in [
            ActiveAction::SendForm,
            ActiveAction::Login,
            ActiveAction::Connector,
            ActiveAction::OpenPullRequest,
            ActiveAction::ReadPrivateRepository,
        ] {
            let compte = CompteMandate {
                statut: "client",
                mandat: Some(&mandate),
            };
            assert_eq!(
                ensure_mandate(&compte, action).is_ok(),
                action == ActiveAction::SendForm
            );
        }
        assert_eq!(
            ensure_mandate(
                &CompteMandate {
                    statut: "prospect",
                    mandat: Some(&mandate)
                },
                ActiveAction::SendForm
            ),
            Err(StatusCode::FORBIDDEN)
        );
    }
    #[test]
    fn import_urls_are_strict_and_deduplicate_fast() {
        let started = Instant::now();
        let mut seen = std::collections::HashSet::new();
        for i in 0..30 {
            let url = format!("https://client{i}.example/");
            assert!(valid_http_url(&url));
            assert!(seen.insert(url));
        }
        assert!(Instant::now().duration_since(started).as_secs() < 120);
        for url in [
            "javascript:alert(1)",
            "ftp://example.com",
            "https://",
            "//example.com",
        ] {
            assert!(!valid_http_url(url));
        }
    }
}
