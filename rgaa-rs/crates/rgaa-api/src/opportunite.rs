//! Cycle de vie des opportunités (F-OPP-5) et tableau de bord agence (F-OPP-6).
//!
//! Saisie par l'agence uniquement : aucun outil MCP n'écrit un statut (R7).

use axum::{
    extract::{Extension, Path, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use rgaa_opportunites::cycle::{
    indicateur_o2, offres_phares, ErreurTransition, Etat, IndicateurO2, OffrePhare, Suivi,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    compte::{internal_error, owned_account, sql_error_status},
    routes::AuthContext,
    AppState,
};

const MAX_ID_CHARS: usize = 200;
const MAX_PREUVES: usize = 100;

/// Aucun champ de prix : un montant envoyé par le client est refusé (R9).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateOpportunite {
    pub regle_id: String,
    pub offre_id: String,
    pub actif: String,
    pub levier_id: String,
    pub preuves: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub etat: Etat,
    pub motif_perte: Option<String>,
}

#[derive(Serialize)]
pub struct Opportunite {
    pub id: Uuid,
    pub compte_id: Uuid,
    pub regle_id: String,
    pub actif: String,
    pub levier_id: String,
    pub preuves: Vec<String>,
    #[serde(flatten)]
    pub suivi: Suivi,
}

#[derive(Serialize)]
pub struct TableauDeBord {
    pub o2: IndicateurO2,
    /// `null` : non évaluées, faute de catalogue d'instance (`RGAA_COMPTE_CATALOGUE`).
    pub offres_phares: Option<Vec<OffrePhare>>,
}

#[derive(sqlx::FromRow)]
struct Ligne {
    id: Uuid,
    compte_id: Uuid,
    regle_id: String,
    offre_id: String,
    actif: String,
    levier_id: String,
    preuves: Vec<String>,
    etat: String,
    proposee_le: DateTime<Utc>,
    presentee_le: Option<DateTime<Utc>>,
    devis_le: Option<DateTime<Utc>>,
    cloture_le: Option<DateTime<Utc>>,
    motif_perte: Option<String>,
}

impl Ligne {
    fn decode(self) -> Result<Opportunite, StatusCode> {
        let etat = serde_json::from_value(serde_json::Value::String(self.etat))
            .map_err(|error| internal_error("decode opportunity state", error))?;
        Ok(Opportunite {
            id: self.id,
            compte_id: self.compte_id,
            regle_id: self.regle_id,
            actif: self.actif,
            levier_id: self.levier_id,
            preuves: self.preuves,
            suivi: Suivi {
                offre_id: self.offre_id,
                etat,
                proposee_le: self.proposee_le,
                presentee_le: self.presentee_le,
                devis_le: self.devis_le,
                cloture_le: self.cloture_le,
                motif_perte: self.motif_perte,
            },
        })
    }
}

/// R8 : au moins une preuve, et chacune est une empreinte hachée.
fn valid_create(input: &CreateOpportunite) -> bool {
    let id = |value: &str| !value.trim().is_empty() && value.chars().count() <= MAX_ID_CHARS;
    id(&input.regle_id)
        && id(&input.offre_id)
        && id(&input.levier_id)
        && !input.preuves.is_empty()
        && input.preuves.len() <= MAX_PREUVES
        && input.preuves.iter().all(|preuve| {
            preuve.strip_prefix("sha256:").is_some_and(|empreinte| {
                empreinte.len() == 64 && empreinte.bytes().all(|b| b.is_ascii_hexdigit())
            })
        })
}

pub async fn create(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(compte_id): Path<Uuid>,
    Json(input): Json<CreateOpportunite>,
) -> Result<(StatusCode, Json<Opportunite>), StatusCode> {
    if !valid_create(&input) {
        return Err(StatusCode::BAD_REQUEST);
    }
    owned_account(&state, auth.org_id, compte_id).await?;
    sqlx::query("SELECT 1 FROM actifs WHERE org_id = $1 AND compte_id = $2 AND valeur = $3")
        .bind(auth.org_id)
        .bind(compte_id)
        .bind(&input.actif)
        .fetch_optional(state.storage.pool())
        .await
        .map_err(|error| internal_error("check opportunity asset", error))?
        .ok_or(StatusCode::BAD_REQUEST)?;
    let suivi = Suivi::nouveau(input.offre_id, Utc::now());
    let row: Ligne = sqlx::query_as("INSERT INTO opportunites (org_id, compte_id, regle_id, offre_id, actif, levier_id, preuves, etat, proposee_le) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING *")
        .bind(auth.org_id)
        .bind(compte_id)
        .bind(&input.regle_id)
        .bind(&suivi.offre_id)
        .bind(&input.actif)
        .bind(&input.levier_id)
        .bind(&input.preuves)
        .bind(suivi.etat.code())
        .bind(suivi.proposee_le)
        .fetch_one(state.storage.pool())
        .await
        .map_err(|error| sql_error_status("create opportunity", error))?;
    Ok((StatusCode::CREATED, Json(row.decode()?)))
}

pub async fn list(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(compte_id): Path<Uuid>,
) -> Result<Json<Vec<Opportunite>>, StatusCode> {
    owned_account(&state, auth.org_id, compte_id).await?;
    let rows: Vec<Ligne> = sqlx::query_as(
        "SELECT * FROM opportunites WHERE org_id = $1 AND compte_id = $2 ORDER BY proposee_le, id",
    )
    .bind(auth.org_id)
    .bind(compte_id)
    .fetch_all(state.storage.pool())
    .await
    .map_err(|error| internal_error("list opportunities", error))?;
    rows.into_iter()
        .map(Ligne::decode)
        .collect::<Result<Vec<_>, _>>()
        .map(Json)
}

fn transition_status(error: &ErreurTransition) -> StatusCode {
    match error {
        ErreurTransition::Interdite { .. } => StatusCode::CONFLICT,
        ErreurTransition::MotifManquant
        | ErreurTransition::MotifInattendu
        | ErreurTransition::MotifTropLong => StatusCode::BAD_REQUEST,
    }
}

pub async fn advance(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path((compte_id, opportunite_id)): Path<(Uuid, Uuid)>,
    Json(input): Json<Transition>,
) -> Result<Json<Opportunite>, StatusCode> {
    let mut tx = state
        .storage
        .pool()
        .begin()
        .await
        .map_err(|error| internal_error("begin opportunity transition", error))?;
    let row: Ligne = sqlx::query_as(
        "SELECT * FROM opportunites WHERE org_id = $1 AND compte_id = $2 AND id = $3 FOR UPDATE",
    )
    .bind(auth.org_id)
    .bind(compte_id)
    .bind(opportunite_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| internal_error("lock opportunity", error))?
    .ok_or(StatusCode::NOT_FOUND)?;
    let mut opportunite = row.decode()?;
    let suivi = &mut opportunite.suivi;
    suivi
        .avancer(input.etat, input.motif_perte.as_deref(), Utc::now())
        .map_err(|error| transition_status(&error))?;
    sqlx::query("UPDATE opportunites SET etat = $1, presentee_le = $2, devis_le = $3, cloture_le = $4, motif_perte = $5 WHERE org_id = $6 AND id = $7")
        .bind(suivi.etat.code())
        .bind(suivi.presentee_le)
        .bind(suivi.devis_le)
        .bind(suivi.cloture_le)
        .bind(&suivi.motif_perte)
        .bind(auth.org_id)
        .bind(opportunite_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| internal_error("record opportunity transition", error))?;
    tx.commit()
        .await
        .map_err(|error| internal_error("commit opportunity transition", error))?;
    Ok(Json(opportunite))
}

async fn instance_catalogue() -> Result<Option<rgaa_catalogue::Catalogue>, StatusCode> {
    let Some(path) = std::env::var_os("RGAA_COMPTE_CATALOGUE").filter(|path| !path.is_empty())
    else {
        return Ok(None);
    };
    let source = tokio::fs::read_to_string(path)
        .await
        .map_err(|error| internal_error("read instance catalogue", error))?;
    let catalogue = rgaa_catalogue::depuis_toml(&source)
        .map_err(|error| internal_error("parse instance catalogue", error))?;
    rgaa_catalogue::validate(&catalogue)
        .map_err(|_| internal_error("validate instance catalogue", "invariants non tenus"))?;
    Ok(Some(catalogue))
}

pub async fn dashboard(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
) -> Result<Json<TableauDeBord>, StatusCode> {
    // shortcut: tout le portefeuille est chargé à chaque lecture ; agréger en SQL s'il dépasse quelques milliers de lignes.
    let rows: Vec<Ligne> = sqlx::query_as("SELECT * FROM opportunites WHERE org_id = $1")
        .bind(auth.org_id)
        .fetch_all(state.storage.pool())
        .await
        .map_err(|error| internal_error("list portfolio opportunities", error))?;
    let suivis = rows
        .into_iter()
        .map(|row| row.decode().map(|opportunite| opportunite.suivi))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(TableauDeBord {
        o2: indicateur_o2(&suivis),
        offres_phares: instance_catalogue()
            .await?
            .map(|catalogue| offres_phares(&suivis, &catalogue)),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(preuves: &[&str]) -> CreateOpportunite {
        CreateOpportunite {
            regle_id: "regle-fixture".into(),
            offre_id: "offre-fixture".into(),
            actif: "https://example.test/".into(),
            levier_id: "levier-fixture".into(),
            preuves: preuves.iter().map(|p| (*p).to_owned()).collect(),
        }
    }

    #[test]
    fn creation_exige_une_preuve_hachee_et_refuse_tout_prix() {
        let hachee = format!("sha256:{}", "a1".repeat(32));
        assert!(valid_create(&input(&[&hachee])));
        let courte = &hachee[..hachee.len() - 1];
        let non_hexa = format!("sha256:{}", "g".repeat(64));
        for preuves in [
            &[][..],
            &["sha256:"],
            &["fixture"],
            &[courte],
            &[non_hexa.as_str()],
            &[hachee.as_str(), ""],
        ] {
            assert!(!valid_create(&input(preuves)), "{preuves:?}");
        }
        let avec_prix = serde_json::json!({
            "regle_id": "r", "offre_id": "o", "actif": "a", "levier_id": "l",
            "preuves": ["sha256:a"], "prix": 100
        });
        assert!(serde_json::from_value::<CreateOpportunite>(avec_prix).is_err());
    }

    #[test]
    fn transition_interdite_est_un_conflit_et_motif_une_requete_invalide() {
        assert_eq!(
            transition_status(&ErreurTransition::Interdite {
                depuis: Etat::Gagnee,
                vers: Etat::Devis
            }),
            StatusCode::CONFLICT
        );
        assert_eq!(
            transition_status(&ErreurTransition::MotifManquant),
            StatusCode::BAD_REQUEST
        );
    }
}
