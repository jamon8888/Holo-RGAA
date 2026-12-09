use axum::{
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use csv::ReaderBuilder;
use serde::{Deserialize, Serialize};
use sqlx::{postgres::PgRow, Row};
use std::{fmt::Display, time::Instant};
use url::Url;
use uuid::Uuid;

use crate::{routes::AuthContext, AppState};

const MAX_IMPORT_BYTES: usize = 1_048_576;
const MAX_IMPORT_ROWS: usize = 1_000;
const MAX_NOM_CHARS: usize = 200;
const MAX_ACTIF_CHARS: usize = 2_048;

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

/// Décide si un compte client peut effectuer l'action active demandée.
pub fn ensure_mandate(compte: &CompteMandate<'_>, action: ActiveAction) -> Result<(), StatusCode> {
    compte
        .mandat
        .filter(|_| compte.statut == "client")
        .filter(|mandat| {
            mandate_is_complete(mandat)
                && mandat
                    .signed_date
                    .is_some_and(|date| date <= chrono::Utc::now().date_naive())
                && mandat.scopes.iter().any(|scope| scope == action.scope())
        })
        .map(|_| ())
        .ok_or(StatusCode::FORBIDDEN)
}

fn parse_active_action(value: &str) -> Option<ActiveAction> {
    Some(match value {
        "send-form" => ActiveAction::SendForm,
        "login" => ActiveAction::Login,
        "connector" => ActiveAction::Connector,
        "open-pull-request" => ActiveAction::OpenPullRequest,
        "read-private-repository" => ActiveAction::ReadPrivateRepository,
        _ => return None,
    })
}

/// Gate every active action on the account's current, complete mandate.
pub async fn active_action(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path((id, action)): Path<(Uuid, String)>,
) -> Result<StatusCode, StatusCode> {
    let action = parse_active_action(&action).ok_or(StatusCode::NOT_FOUND)?;
    let row = sqlx::query(
        "SELECT statut, mandat_portees, mandat_date, mandat_signataire, mandat_document FROM comptes_clients WHERE org_id = $1 AND id = $2",
    )
    .bind(auth.org_id)
    .bind(id)
    .fetch_optional(state.storage.pool())
    .await
    .map_err(|error| internal_error("load account mandate", error))?
    .ok_or(StatusCode::NOT_FOUND)?;
    let statut: String = row
        .try_get("statut")
        .map_err(|error| internal_error("decode account status", error))?;
    let scopes: Vec<String> = row
        .try_get("mandat_portees")
        .map_err(|error| internal_error("decode mandate scopes", error))?;
    let signatory: Option<String> = row
        .try_get("mandat_signataire")
        .map_err(|error| internal_error("decode mandate signatory", error))?;
    let document: Option<String> = row
        .try_get("mandat_document")
        .map_err(|error| internal_error("decode mandate document", error))?;
    let mandate_date: Option<NaiveDate> = row
        .try_get("mandat_date")
        .map_err(|error| internal_error("decode mandate date", error))?;
    let mandate = mandate_date.map(|signed_date| Mandate {
        scopes: &scopes,
        signed_date: Some(signed_date),
        signatory: signatory.as_deref(),
        document_reference: document.as_deref(),
    });
    let compte = CompteMandate {
        statut: &statut,
        mandat: mandate.as_ref(),
    };
    ensure_mandate(&compte, action)?;
    Ok(StatusCode::NO_CONTENT)
}

fn mandate_is_complete(mandat: &Mandate<'_>) -> bool {
    !mandat.scopes.is_empty()
        && mandat
            .signatory
            .is_some_and(|value| !value.trim().is_empty())
        && mandat
            .document_reference
            .is_some_and(|value| !value.trim().is_empty())
}

#[derive(Debug, Serialize)]
pub struct Compte {
    pub id: Uuid,
    pub nom: String,
    pub statut: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub suivi_termine_at: Option<NaiveDate>,
    pub mandat_present: bool,
}

/// Mémoire commerciale de l'agence, conservée dans son instance.
#[derive(Debug, Serialize)]
pub struct AgenceMemoire {
    pub ton: String,
    pub secteurs: Vec<String>,
    pub references: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateAgenceMemoire {
    pub ton: String,
    pub secteurs: Vec<String>,
    pub references: Vec<String>,
}

pub async fn get_memoire(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
) -> Result<Json<AgenceMemoire>, StatusCode> {
    let row = sqlx::query(
        "SELECT ton, secteurs, references_agence FROM agence_memoires WHERE org_id = $1",
    )
    .bind(auth.org_id)
    .fetch_optional(state.storage.pool())
    .await
    .map_err(|error| internal_error("get agency memory", error))?;
    let Some(row) = row else {
        return Ok(Json(AgenceMemoire {
            ton: String::new(),
            secteurs: Vec::new(),
            references: Vec::new(),
        }));
    };
    Ok(Json(AgenceMemoire {
        ton: row
            .try_get("ton")
            .map_err(|error| internal_error("decode agency tone", error))?,
        secteurs: row
            .try_get("secteurs")
            .map_err(|error| internal_error("decode agency sectors", error))?,
        references: row
            .try_get("references_agence")
            .map_err(|error| internal_error("decode agency references", error))?,
    }))
}

pub async fn update_memoire(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Json(input): Json<UpdateAgenceMemoire>,
) -> Result<Json<AgenceMemoire>, StatusCode> {
    if !valid_memoire(&input) {
        return Err(StatusCode::BAD_REQUEST);
    }
    sqlx::query("INSERT INTO agence_memoires (org_id, ton, secteurs, references_agence) VALUES ($1, $2, $3, $4) ON CONFLICT (org_id) DO UPDATE SET ton = EXCLUDED.ton, secteurs = EXCLUDED.secteurs, references_agence = EXCLUDED.references_agence, updated_at = now()")
        .bind(auth.org_id)
        .bind(&input.ton)
        .bind(&input.secteurs)
        .bind(&input.references)
        .execute(state.storage.pool())
        .await
        .map_err(|error| internal_error("update agency memory", error))?;
    Ok(Json(AgenceMemoire {
        ton: input.ton,
        secteurs: input.secteurs,
        references: input.references,
    }))
}

fn valid_memoire(input: &UpdateAgenceMemoire) -> bool {
    input.ton.chars().count() <= 2_000
        && input.secteurs.len() <= 100
        && input.references.len() <= 100
        && input.secteurs.iter().all(|v| v.chars().count() <= 200)
        && input.references.iter().all(|v| v.chars().count() <= 2_000)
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
    #[serde(default)]
    pub statut: Option<String>,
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
pub struct EndFollowUp {
    pub date: NaiveDate,
}

#[derive(Deserialize)]
pub struct ImportPortfolio {
    /// One-column CSV with the `url` header, or a list of URLs; provide exactly one source.
    pub urls: Option<Vec<String>>,
    pub csv: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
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

#[derive(Debug, PartialEq, Eq)]
struct ParsedImport {
    lines: Vec<(usize, String)>,
    rejected: Vec<ImportLine>,
}

#[derive(Deserialize)]
pub struct ListQuery {
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RetentionReason {
    ProspectSansConversionDepuis12Mois,
    ClientSuiviTermineDepuis12Mois,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetentionDecision {
    Conserver,
    Purger(RetentionReason),
}

/// Décide si le compte peut être purgé selon la règle de conservation DC-12.
pub fn retention_decision(compte: &Compte, now: DateTime<Utc>) -> RetentionDecision {
    match compte.statut.as_str() {
        "prospect"
            if compte
                .created_at
                .checked_add_months(chrono::Months::new(12))
                .is_some_and(|expires| expires <= now) =>
        {
            RetentionDecision::Purger(RetentionReason::ProspectSansConversionDepuis12Mois)
        }
        "client"
            if compte.suivi_termine_at.is_some_and(|date| {
                date.checked_add_months(chrono::Months::new(12))
                    .is_some_and(|expiry| expiry <= now.date_naive())
            }) =>
        {
            RetentionDecision::Purger(RetentionReason::ClientSuiviTermineDepuis12Mois)
        }
        _ => RetentionDecision::Conserver,
    }
}

#[derive(Debug, Serialize)]
pub struct PurgeCandidate {
    pub id: Uuid,
    pub statut: String,
    pub raison: RetentionReason,
}

#[derive(Deserialize)]
pub struct PurgeRequest {
    pub org_id: Uuid,
    #[serde(default = "default_dry_run")]
    pub dry_run: bool,
}

fn default_dry_run() -> bool {
    true
}

#[derive(Serialize)]
pub struct PurgeReport {
    pub dry_run: bool,
    pub comptes: Vec<PurgeCandidate>,
}

pub async fn purge(
    State(state): State<AppState>,
    Json(input): Json<PurgeRequest>,
) -> Result<Json<PurgeReport>, StatusCode> {
    let mut tx = state
        .storage
        .pool()
        .begin()
        .await
        .map_err(|error| internal_error("begin account purge", error))?;
    let rows = sqlx::query("SELECT id, nom, statut, created_at, suivi_termine_at, mandat_date IS NOT NULL AS mandat_present FROM comptes_clients WHERE org_id = $1 ORDER BY id FOR UPDATE")
        .bind(input.org_id).fetch_all(&mut *tx).await
        .map_err(|error| internal_error("list accounts for purge", error))?;
    let accounts = rows
        .iter()
        .map(account_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    let now = Utc::now();
    let candidates = rows
        .iter()
        .zip(&accounts)
        .filter_map(|(row, compte)| match retention_decision(compte, now) {
            RetentionDecision::Purger(raison) => Some(
                row.try_get("id")
                    .map(|id| PurgeCandidate {
                        id,
                        statut: compte.statut.clone(),
                        raison,
                    })
                    .map_err(|error| internal_error("decode purge account id", error)),
            ),
            RetentionDecision::Conserver => None,
        })
        .collect::<Result<Vec<_>, StatusCode>>()?;
    if !input.dry_run && !candidates.is_empty() {
        let ids: Vec<Uuid> = candidates.iter().map(|candidate| candidate.id).collect();
        sqlx::query("DELETE FROM comptes_clients WHERE org_id = $1 AND id = ANY($2)")
            .bind(input.org_id)
            .bind(&ids)
            .execute(&mut *tx)
            .await
            .map_err(|error| internal_error("purge accounts", error))?;
        tracing::info!(org_id = %input.org_id, count = ids.len(), "purged eligible accounts");
    }
    tx.commit()
        .await
        .map_err(|error| internal_error("commit account purge", error))?;
    Ok(Json(PurgeReport {
        dry_run: input.dry_run,
        comptes: candidates,
    }))
}

pub async fn create(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Json(input): Json<CreateCompte>,
) -> Result<(StatusCode, Json<Compte>), StatusCode> {
    let nom = input.nom.trim();
    if !valid_compte_name(nom) || !valid_initial_status(input.statut.as_deref()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let row = sqlx::query("INSERT INTO comptes_clients (org_id, nom, statut) VALUES ($1, $2, 'prospect') RETURNING id, nom, statut, created_at, suivi_termine_at, FALSE AS mandat_present")
        .bind(auth.org_id)
        .bind(nom)
        .fetch_one(state.storage.pool())
        .await
        .map_err(|error| internal_error("create account", error))?;
    Ok((StatusCode::CREATED, Json(account_from_row(&row)?)))
}

fn valid_compte_name(nom: &str) -> bool {
    !nom.is_empty() && nom.chars().count() <= MAX_NOM_CHARS
}

fn valid_initial_status(statut: Option<&str>) -> bool {
    match statut {
        None | Some("prospect") => true,
        Some(_) => false,
    }
}

fn account_from_row(row: &PgRow) -> Result<Compte, StatusCode> {
    Ok(Compte {
        id: row
            .try_get("id")
            .map_err(|error| internal_error("decode account id", error))?,
        nom: row
            .try_get("nom")
            .map_err(|error| internal_error("decode account name", error))?,
        statut: row
            .try_get("statut")
            .map_err(|error| internal_error("decode account status", error))?,
        created_at: row
            .try_get("created_at")
            .map_err(|error| internal_error("decode account date", error))?,
        suivi_termine_at: row
            .try_get("suivi_termine_at")
            .map_err(|error| internal_error("decode account follow-up end date", error))?,
        mandat_present: row
            .try_get("mandat_present")
            .map_err(|error| internal_error("decode account mandate presence", error))?,
    })
}

pub async fn get(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<Uuid>,
) -> Result<Json<Compte>, StatusCode> {
    let row = sqlx::query(
        "SELECT id, nom, statut, created_at, suivi_termine_at, mandat_date IS NOT NULL AS mandat_present FROM comptes_clients WHERE org_id = $1 AND id = $2",
    )
    .bind(auth.org_id)
    .bind(id)
    .fetch_optional(state.storage.pool())
    .await
    .map_err(|error| internal_error("get account", error))?
    .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(account_from_row(&row)?))
}

pub async fn list_assets(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<Actif>>, StatusCode> {
    owned_account(&state, auth.org_id, id).await?;
    let rows = sqlx::query("SELECT id, compte_id, type, valeur FROM actifs WHERE org_id = $1 AND compte_id = $2 ORDER BY created_at, id")
        .bind(auth.org_id)
        .bind(id)
        .fetch_all(state.storage.pool())
        .await
        .map_err(|error| internal_error("list account assets", error))?;
    rows.iter()
        .map(|row| {
            Ok(Actif {
                id: row
                    .try_get("id")
                    .map_err(|error| internal_error("decode asset id", error))?,
                compte_id: row
                    .try_get("compte_id")
                    .map_err(|error| internal_error("decode asset account", error))?,
                type_actif: row
                    .try_get("type")
                    .map_err(|error| internal_error("decode asset type", error))?,
                valeur: row
                    .try_get("valeur")
                    .map_err(|error| internal_error("decode asset value", error))?,
            })
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Json)
}

pub async fn list(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Vec<Compte>>, StatusCode> {
    let rows = sqlx::query("SELECT id, nom, statut, created_at, suivi_termine_at, mandat_date IS NOT NULL AS mandat_present FROM comptes_clients WHERE org_id = $1 ORDER BY created_at DESC, id LIMIT $2 OFFSET $3")
        .bind(auth.org_id)
        .bind(page_limit(query.limit))
        .bind(i64::from(query.offset.unwrap_or_default()))
        .fetch_all(state.storage.pool())
        .await
        .map_err(|error| internal_error("list accounts", error))?;
    rows.iter()
        .map(account_from_row)
        .collect::<Result<Vec<_>, _>>()
        .map(Json)
}

fn page_limit(limit: Option<u32>) -> i64 {
    i64::from(limit.unwrap_or(100).clamp(1, 500))
}

pub(crate) async fn owned_account(
    state: &AppState,
    org_id: Uuid,
    id: Uuid,
) -> Result<(), StatusCode> {
    sqlx::query("SELECT 1 FROM comptes_clients WHERE org_id = $1 AND id = $2")
        .bind(org_id)
        .bind(id)
        .fetch_optional(state.storage.pool())
        .await
        .map_err(|error| internal_error("check account ownership", error))?
        .ok_or(StatusCode::NOT_FOUND)
        .map(|_| ())
}

pub async fn add_asset(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<CreateActif>,
) -> Result<(StatusCode, Json<Actif>), StatusCode> {
    let kind = input.type_actif.as_str();
    let mut value = input.valeur.trim().to_owned();
    let host = if kind == "url" {
        let (normalized, host) =
            validate_import_url(&value).map_err(|_| StatusCode::BAD_REQUEST)?;
        value = normalized;
        Some(host)
    } else {
        None
    };
    if !matches!(kind, "url" | "domaine" | "depot") || !valid_asset_value(&value) {
        return Err(StatusCode::BAD_REQUEST);
    }
    owned_account(&state, auth.org_id, id).await?;
    let result = sqlx::query("INSERT INTO actifs (org_id, compte_id, type, valeur, hote) VALUES ($1, $2, $3, $4, $5) RETURNING id")
        .bind(auth.org_id)
        .bind(id)
        .bind(kind)
        .bind(&value)
        .bind(host)
        .fetch_one(state.storage.pool())
        .await;
    let row = match result {
        Ok(row) => row,
        Err(error) => return Err(sql_error_status("add account asset", error)),
    };
    Ok((
        StatusCode::CREATED,
        Json(Actif {
            id: row
                .try_get("id")
                .map_err(|error| internal_error("decode asset id", error))?,
            compte_id: id,
            type_actif: kind.into(),
            valeur: value,
        }),
    ))
}

fn valid_asset_value(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= MAX_ACTIF_CHARS
}

fn parse_http_url(value: &str) -> Result<Url, &'static str> {
    let parsed = Url::parse(value).map_err(|_| "URL invalide (http(s) requis)")?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err("URL invalide (http(s) requis)");
    }
    if parsed.as_str().chars().count() > MAX_ACTIF_CHARS {
        return Err("URL supérieure à 2048 caractères");
    }
    Ok(parsed)
}

pub async fn record_mandate(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<CreateMandate>,
) -> Result<StatusCode, StatusCode> {
    let today = chrono::Utc::now().date_naive();
    if input.portees.is_empty()
        || input.portees.iter().any(|scope| {
            !matches!(
                scope.as_str(),
                "send_form"
                    | "login"
                    | "connector"
                    | "open_pull_request"
                    | "read_private_repository"
            )
        })
        || input.date > today
        || input.signataire.trim().is_empty()
        || input.signataire.trim().chars().count() > MAX_NOM_CHARS
        || input.reference_document.trim().is_empty()
        || input.reference_document.trim().chars().count() > 500
    {
        return Err(StatusCode::BAD_REQUEST);
    }

    let mut tx = state
        .storage
        .pool()
        .begin()
        .await
        .map_err(|error| internal_error("begin mandate transaction", error))?;
    sqlx::query("SELECT id FROM comptes_clients WHERE org_id = $1 AND id = $2 FOR UPDATE")
        .bind(auth.org_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| internal_error("lock account for mandate", error))?
        .ok_or(StatusCode::NOT_FOUND)?;
    // shortcut: le dernier mandat validé gagne; historique/versionnement à ajouter si l'agence doit conserver plusieurs actes.
    sqlx::query("UPDATE comptes_clients SET statut='client', mandat_portees=$1, mandat_date=$2, mandat_signataire=$3, mandat_document=$4, updated_at=now() WHERE org_id=$5 AND id=$6")
        .bind(input.portees)
        .bind(input.date)
        .bind(input.signataire.trim())
        .bind(input.reference_document.trim())
        .bind(auth.org_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|error| internal_error("record mandate", error))?;
    tx.commit()
        .await
        .map_err(|error| internal_error("commit mandate", error))?;
    Ok(StatusCode::NO_CONTENT)
}

fn validate_follow_up_end(
    statut: &str,
    date: NaiveDate,
    created_at: DateTime<Utc>,
    today: NaiveDate,
) -> Result<(), StatusCode> {
    if statut != "client" || date > today || date < created_at.date_naive() {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(())
}

pub async fn end_follow_up(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(id): Path<Uuid>,
    Json(input): Json<EndFollowUp>,
) -> Result<StatusCode, StatusCode> {
    let mut tx = state
        .storage
        .pool()
        .begin()
        .await
        .map_err(|error| internal_error("begin follow-up transaction", error))?;
    let row = sqlx::query(
        "SELECT statut, created_at FROM comptes_clients WHERE org_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(auth.org_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| internal_error("lock account for follow-up end", error))?
    .ok_or(StatusCode::NOT_FOUND)?;
    let statut: String = row
        .try_get("statut")
        .map_err(|error| internal_error("decode account status", error))?;
    let created_at: DateTime<Utc> = row
        .try_get("created_at")
        .map_err(|error| internal_error("decode account creation date", error))?;
    validate_follow_up_end(&statut, input.date, created_at, Utc::now().date_naive())?;
    sqlx::query("UPDATE comptes_clients SET suivi_termine_at = $1, updated_at = now() WHERE org_id = $2 AND id = $3")
        .bind(input.date)
        .bind(auth.org_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|error| internal_error("record follow-up end", error))?;
    tx.commit()
        .await
        .map_err(|error| internal_error("commit follow-up transaction", error))?;
    tracing::info!(org_id = %auth.org_id, compte_id = %id, "account follow-up ended");
    Ok(StatusCode::NO_CONTENT)
}

pub async fn import(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Json(input): Json<ImportPortfolio>,
) -> Result<Json<ImportResult>, StatusCode> {
    let started = Instant::now();
    let ParsedImport {
        lines,
        mut rejected,
    } = import_lines(input)?;
    let mut seen = std::collections::HashSet::with_capacity(lines.len());
    let mut accepted = Vec::with_capacity(lines.len());
    for (line, raw) in lines {
        let (normalized, host) = match validate_import_url(&raw) {
            Ok(valid) => valid,
            Err(reason) => {
                rejected.push(ImportLine {
                    line,
                    value: raw,
                    reason,
                });
                continue;
            }
        };
        if !seen.insert(normalized.clone()) {
            rejected.push(ImportLine {
                line,
                value: raw,
                reason: "URL dupliquée".into(),
            });
            continue;
        }
        accepted.push((line, normalized, host));
    }

    let mut imported = 0;
    if !accepted.is_empty() {
        let mut tx = state
            .storage
            .pool()
            .begin()
            .await
            .map_err(|error| internal_error("begin portfolio import", error))?;
        for (_, value, host) in accepted {
            let existing = sqlx::query("SELECT compte_id FROM actifs WHERE org_id = $1 AND type = 'url' AND hote = $2 ORDER BY created_at, id LIMIT 1")
                .bind(auth.org_id)
                .bind(&host)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|error| internal_error("find account by asset host", error))?;
            let id: Uuid = if let Some(row) = existing {
                row.try_get("compte_id")
                    .map_err(|error| internal_error("decode asset account id", error))?
            } else {
                let row = sqlx::query("INSERT INTO comptes_clients (org_id, nom, hote_import, statut) VALUES ($1, $2, $3, 'prospect') ON CONFLICT (org_id, hote_import) DO UPDATE SET updated_at = now() RETURNING id")
                    .bind(auth.org_id)
                    .bind(&host)
                    .bind(&host)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|error| internal_error("upsert imported account", error))?;
                row.try_get("id")
                    .map_err(|error| internal_error("decode imported account id", error))?
            };
            sqlx::query("INSERT INTO actifs (org_id, compte_id, type, valeur, hote) VALUES ($1, $2, 'url', $3, $4) ON CONFLICT (org_id, compte_id, type, valeur) DO NOTHING")
                .bind(auth.org_id)
                .bind(id)
                .bind(value)
                .bind(&host)
                .execute(&mut *tx)
                .await
                .map_err(|error| internal_error("insert imported asset", error))?;
            imported += 1;
        }
        tx.commit()
            .await
            .map_err(|error| internal_error("commit portfolio import", error))?;
    }
    rejected.sort_by_key(|line| line.line);
    Ok(Json(ImportResult {
        imported,
        rejected,
        elapsed_ms: started.elapsed().as_millis(),
    }))
}

fn import_lines(input: ImportPortfolio) -> Result<ParsedImport, StatusCode> {
    match (input.csv, input.urls) {
        (Some(_), Some(_)) | (None, None) => Err(StatusCode::BAD_REQUEST),
        (Some(csv), None) => {
            if csv.len() > MAX_IMPORT_BYTES {
                return Err(StatusCode::PAYLOAD_TOO_LARGE);
            }
            let mut reader = ReaderBuilder::new().from_reader(csv.as_bytes());
            let headers = reader.headers().map_err(|_| StatusCode::BAD_REQUEST)?;
            if headers.len() != 1 || headers.get(0) != Some("url") {
                return Err(StatusCode::BAD_REQUEST);
            }
            let mut lines = Vec::new();
            let mut rejected = Vec::new();
            for record in reader.records() {
                if lines.len() + rejected.len() >= MAX_IMPORT_ROWS {
                    return Err(StatusCode::PAYLOAD_TOO_LARGE);
                }
                match record {
                    Ok(record) => {
                        let line = record
                            .position()
                            .map_or(lines.len() + rejected.len() + 2, |p| p.line() as usize);
                        if let Some(value) = record.get(0) {
                            lines.push((line, value.to_owned()));
                        } else {
                            rejected.push(ImportLine {
                                line,
                                value: String::new(),
                                reason: "CSV invalide (une colonne url attendue)".into(),
                            });
                        }
                    }
                    Err(error) => {
                        let line = error
                            .position()
                            .map_or(lines.len() + rejected.len() + 2, |p| p.line() as usize);
                        rejected.push(ImportLine {
                            line,
                            value: String::new(),
                            reason: "CSV invalide (une colonne url attendue)".into(),
                        });
                    }
                }
            }
            if lines.is_empty() && rejected.is_empty() {
                return Err(StatusCode::BAD_REQUEST);
            }
            Ok(ParsedImport { lines, rejected })
        }
        (None, Some(urls)) => {
            if urls.is_empty() {
                return Err(StatusCode::BAD_REQUEST);
            }
            if urls.iter().map(String::len).sum::<usize>() > MAX_IMPORT_BYTES {
                return Err(StatusCode::PAYLOAD_TOO_LARGE);
            }
            if urls.len() > MAX_IMPORT_ROWS {
                return Err(StatusCode::PAYLOAD_TOO_LARGE);
            }
            Ok(ParsedImport {
                lines: urls
                    .into_iter()
                    .enumerate()
                    .map(|(i, url)| (i + 1, url))
                    .collect(),
                rejected: Vec::new(),
            })
        }
    }
}

fn validate_import_url(raw: &str) -> Result<(String, String), String> {
    let parsed = parse_http_url(raw.trim()).map_err(str::to_owned)?;
    let host = parsed.host_str().ok_or("URL sans hôte")?.to_owned();
    if host.chars().count() > MAX_NOM_CHARS {
        return Err("nom de compte supérieur à 200 caractères".into());
    }
    Ok((parsed.to_string(), host))
}

pub(crate) fn internal_error(operation: &'static str, error: impl Display) -> StatusCode {
    tracing::error!(operation, error = %error, "compte API operation failed");
    StatusCode::INTERNAL_SERVER_ERROR
}

pub(crate) fn sql_error_status(operation: &'static str, error: sqlx::Error) -> StatusCode {
    let status = sqlstate_status(
        error
            .as_database_error()
            .and_then(|database_error| database_error.code())
            .as_deref(),
    );
    if status.is_server_error() {
        internal_error(operation, error)
    } else {
        status
    }
}

fn sqlstate_status(code: Option<&str>) -> StatusCode {
    if code == Some("23505") {
        StatusCode::CONFLICT
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memoire_agence_est_bornee_et_ne_contient_pas_de_prix() {
        let input = UpdateAgenceMemoire {
            ton: "sobre".into(),
            secteurs: vec!["e-commerce".into()],
            references: vec!["référence fictive".into()],
        };
        assert!(valid_memoire(&input));
        assert!(!serde_json::to_string(&input)
            .unwrap_or_default()
            .contains("prix"));
        let trop_long = UpdateAgenceMemoire {
            ton: "x".repeat(2_001),
            secteurs: vec![],
            references: vec![],
        };
        assert!(!valid_memoire(&trop_long));
    }

    #[test]
    fn account_response_exposes_mandate_presence_without_mandate_details() {
        let account = Compte {
            id: Uuid::nil(),
            nom: "Agence".into(),
            statut: "prospect".into(),
            created_at: Utc::now(),
            suivi_termine_at: None,
            mandat_present: true,
        };
        let value = serde_json::to_value(account).expect("account JSON");
        assert_eq!(value["mandat_present"], true);
        assert!(value.get("mandat_portees").is_none());
        assert!(value.get("mandat_signataire").is_none());
    }

    fn mandate<'a>(date: NaiveDate, scopes: &'a [String]) -> Mandate<'a> {
        Mandate {
            scopes,
            signed_date: Some(date),
            signatory: Some("Agence"),
            document_reference: Some("mandat.pdf"),
        }
    }

    #[test]
    fn follow_up_end_rejects_prospects_future_and_pre_creation_dates() {
        let created_at = Utc::now();
        let today = created_at.date_naive();
        assert_eq!(
            validate_follow_up_end("prospect", today, created_at, today),
            Err(StatusCode::BAD_REQUEST)
        );
        assert_eq!(
            validate_follow_up_end("client", today.succ_opt().unwrap(), created_at, today),
            Err(StatusCode::BAD_REQUEST)
        );
        assert_eq!(
            validate_follow_up_end("client", today.pred_opt().unwrap(), created_at, today),
            Err(StatusCode::BAD_REQUEST)
        );
        assert_eq!(
            validate_follow_up_end("client", today, created_at, today),
            Ok(())
        );
    }

    #[test]
    fn r12_actions_require_exact_complete_current_client_mandate() {
        let scopes = vec!["send_form".into()];
        let record = mandate(chrono::Utc::now().date_naive(), &scopes);
        let compte = CompteMandate {
            statut: "client",
            mandat: Some(&record),
        };
        for action in [
            ActiveAction::SendForm,
            ActiveAction::Login,
            ActiveAction::Connector,
            ActiveAction::OpenPullRequest,
            ActiveAction::ReadPrivateRepository,
        ] {
            assert_eq!(
                ensure_mandate(&compte, action).is_ok(),
                action == ActiveAction::SendForm
            );
        }
        let future = mandate(
            chrono::Utc::now()
                .date_naive()
                .succ_opt()
                .expect("tomorrow"),
            &scopes,
        );
        assert_eq!(
            ensure_mandate(
                &CompteMandate {
                    statut: "client",
                    mandat: Some(&future)
                },
                ActiveAction::SendForm
            ),
            Err(StatusCode::FORBIDDEN)
        );
        assert_eq!(
            ensure_mandate(
                &CompteMandate {
                    statut: "prospect",
                    mandat: Some(&record)
                },
                ActiveAction::SendForm
            ),
            Err(StatusCode::FORBIDDEN)
        );
    }

    #[test]
    fn import_validation_enforces_character_and_source_limits() {
        let too_long_url = format!("https://example.test/{}", "a".repeat(MAX_ACTIF_CHARS));
        assert_eq!(
            parse_http_url(&too_long_url),
            Err("URL supérieure à 2048 caractères")
        );
        assert!(valid_compte_name(&"é".repeat(MAX_NOM_CHARS)));
        assert!(!valid_compte_name(&"é".repeat(MAX_NOM_CHARS + 1)));
        assert!(valid_asset_value(&"é".repeat(MAX_ACTIF_CHARS)));
        assert!(!valid_asset_value(&"é".repeat(MAX_ACTIF_CHARS + 1)));
        assert_eq!(
            import_lines(ImportPortfolio {
                urls: None,
                csv: None
            }),
            Err(StatusCode::BAD_REQUEST)
        );
        assert_eq!(
            import_lines(ImportPortfolio {
                urls: Some(vec![]),
                csv: Some("url\n".into())
            }),
            Err(StatusCode::BAD_REQUEST)
        );
        assert_eq!(page_limit(None), 100);
        assert_eq!(page_limit(Some(900)), 500);
        assert_eq!(page_limit(Some(0)), 1);
        assert_eq!(
            import_lines(ImportPortfolio {
                urls: Some(vec!["x".repeat(MAX_IMPORT_BYTES + 1)]),
                csv: None,
            }),
            Err(StatusCode::PAYLOAD_TOO_LARGE)
        );
        assert_eq!(
            import_lines(ImportPortfolio {
                urls: None,
                csv: Some("x".repeat(MAX_IMPORT_BYTES + 1)),
            }),
            Err(StatusCode::PAYLOAD_TOO_LARGE)
        );
    }

    #[test]
    fn create_only_accepts_prospects_and_sql_errors_only_conflict_on_unique() {
        assert!(valid_initial_status(None));
        assert!(valid_initial_status(Some("prospect")));
        assert!(!valid_initial_status(Some("client")));
        assert_eq!(
            internal_error("test", "db down"),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(sqlstate_status(Some("23505")), StatusCode::CONFLICT);
        assert_eq!(
            sqlstate_status(Some("23503")),
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }

    #[test]
    fn csv_accepts_quoted_commas_and_reports_duplicate_rows_after_validation() {
        let ParsedImport { lines, rejected } = import_lines(ImportPortfolio {
            urls: None,
            csv: Some("url\n\"https://example.test/a,b\"\n".into()),
        })
        .expect("valid csv");
        assert!(rejected.is_empty());
        assert_eq!(lines[0].1, "https://example.test/a,b");
        assert_eq!(
            parse_http_url("https://example.test")
                .expect("url")
                .as_str(),
            "https://example.test/"
        );
    }

    #[test]
    fn invalid_url_and_hostname_lengths_are_rejected_before_database_writes() {
        let too_long_host = format!(
            "https://{}.{}.{}.{}.{}/",
            "a".repeat(60),
            "b".repeat(60),
            "c".repeat(60),
            "d".repeat(60),
            "e".repeat(4)
        );
        assert!(validate_import_url(&too_long_host).is_err());
        assert!(parse_http_url("ftp://example.test").is_err());
    }

    #[test]
    fn retention_decision_obeys_calendar_month_boundaries() {
        let created = chrono::DateTime::parse_from_rfc3339("2025-01-01T00:00:00Z")
            .unwrap()
            .to_utc();
        let now = |date: &str| {
            chrono::DateTime::parse_from_rfc3339(&format!("{date}T00:00:00Z"))
                .unwrap()
                .to_utc()
        };
        let prospect = |created_at| Compte {
            id: Uuid::nil(),
            nom: String::new(),
            statut: "prospect".into(),
            created_at,
            suivi_termine_at: None,
            mandat_present: false,
        };
        let cases = [
            (
                "11 months 29 days",
                prospect(created),
                "2025-12-30",
                RetentionDecision::Conserver,
            ),
            (
                "12 months exactly",
                prospect(created),
                "2026-01-01",
                RetentionDecision::Purger(RetentionReason::ProspectSansConversionDepuis12Mois),
            ),
        ];
        for (label, compte, date, expected) in cases {
            assert_eq!(retention_decision(&compte, now(date)), expected, "{label}");
        }

        let client = Compte {
            statut: "client".into(),
            suivi_termine_at: Some(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap()),
            ..prospect(created)
        };
        assert_eq!(
            retention_decision(&client, now("2025-12-30")),
            RetentionDecision::Conserver
        );
        assert_eq!(
            retention_decision(&client, now("2026-01-01")),
            RetentionDecision::Purger(RetentionReason::ClientSuiviTermineDepuis12Mois)
        );
        let suivi_ouvert = Compte {
            suivi_termine_at: None,
            ..client
        };
        assert_eq!(
            retention_decision(&suivi_ouvert, now("2030-01-01")),
            RetentionDecision::Conserver
        );
    }

    #[test]
    fn shared_url_validation_rejects_hostnames_over_200_characters() {
        let host = format!("{}.example", "a".repeat(200));
        assert!(validate_import_url(&format!("https://{host}/")).is_err());
        assert!(validate_import_url("https://example.test/").is_ok());
    }
}
