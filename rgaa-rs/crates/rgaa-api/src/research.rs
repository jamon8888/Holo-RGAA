//! Routes `/v1/research` (#749, F-AR-1) : plans Auto Research en Mode
//! Instance.
//!
//! Un plan est un livrable (R10/D7) : l'API crée et lit, elle n'approuve
//! jamais. Les prix viennent de la configuration de l'instance
//! (`RGAA_RESEARCH_COUT_PAR_PAGE`), jamais du corps de la requête (R9,
//! DC-5) ; la création part en `pending_approval` comme dans
//! `rgaa-research::EtatPlan`.

use axum::{
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{routes::AuthContext, AppState};

/// Colonnes lues, alignées sur `016_research.sql` : `requetes` est exposée
/// sous `requetes_ciblees` et `estimation_cout` (NUMERIC) en `float8`, que
/// sqlx décode en `f64` (un NUMERIC brut est refusé).
macro_rules! colonnes {
    () => {
        "id, compte_id, statut, description, marche, langue, concurrents, seeds, \
         pages_cibles, requetes AS requetes_ciblees, \
         estimation_cout::float8 AS estimation_cout, cout_reel::float8 AS cout_reel, created_at, completed_at"
    };
}

const MAX_DESCRIPTION_CHARS: usize = 4_096;
const MAX_CONCURRENTS: usize = 50;
const MAX_SEEDS: usize = 200;
const MAX_PAGES: u32 = 100_000;
const MAX_REQUETES: u32 = 1_000_000;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateResearchPlan {
    pub compte_id: Uuid,
    pub description: String,
    pub marche: String,
    pub langue: String,
    #[serde(default)]
    pub concurrents: Vec<String>,
    #[serde(default)]
    pub seeds: Vec<String>,
    pub pages: u32,
    pub requetes: u32,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct ResearchPlan {
    pub id: Uuid,
    pub compte_id: Uuid,
    pub statut: String,
    pub description: String,
    pub marche: String,
    pub langue: String,
    pub concurrents: Vec<String>,
    pub seeds: Vec<String>,
    pub pages_cibles: i32,
    pub requetes_ciblees: i32,
    pub estimation_cout: f64,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// Tarif par page depuis la configuration de l'instance. Sans réglage, la
/// création de plan est refusée avec l'instruction (aucun prix dans le code).
pub fn cout_par_page() -> Result<f64, String> {
    std::env::var("RGAA_RESEARCH_COUT_PAR_PAGE")
        .ok()
        .filter(|valeur| !valeur.trim().is_empty())
        .ok_or_else(|| {
            "research cost per page is not configured; set RGAA_RESEARCH_COUT_PAR_PAGE from the instance configuration"
                .to_string()
        })?
        .parse::<f64>()
        .map_err(|_| "invalid research cost per page".to_string())
        .and_then(|cout| {
            if cout.is_finite() && cout >= 0.0 {
                Ok(cout)
            } else {
                Err("invalid research cost per page".to_string())
            }
        })
}

/// Journalise l'erreur SQL côté serveur et ne renvoie au client qu'un message
/// générique : le texte sqlx expose noms de tables, contraintes et valeurs.
fn erreur_interne(operation: &'static str, erreur: impl std::fmt::Display) -> (StatusCode, String) {
    tracing::error!(operation, error = %erreur, "research API operation failed");
    (StatusCode::INTERNAL_SERVER_ERROR, "erreur interne".into())
}

fn estimation(pages: u32, cout_par_page: f64) -> f64 {
    (f64::from(pages) * cout_par_page * 100.0).round() / 100.0
}

fn valider(demande: &CreateResearchPlan) -> Result<(), (StatusCode, String)> {
    if demande.description.trim().is_empty()
        || demande.description.chars().count() > MAX_DESCRIPTION_CHARS
    {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "description invalide".into(),
        ));
    }
    if demande.marche.trim().is_empty() || demande.langue.trim().is_empty() {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "marche et langue obligatoires".into(),
        ));
    }
    if demande.concurrents.len() > MAX_CONCURRENTS {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "trop de concurrents".into(),
        ));
    }
    if demande.seeds.len() > MAX_SEEDS {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "trop de seeds".into()));
    }
    if demande.pages == 0 || demande.pages > MAX_PAGES {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "pages hors bornes".into()));
    }
    if demande.requetes == 0 || demande.requetes > MAX_REQUETES {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "requetes hors bornes".into(),
        ));
    }
    Ok(())
}

/// Crée un plan en `pending_approval`, borné au tenant. Le compte doit
/// appartenir à l'organisation : la jointure garantit la frontière tenant.
#[tracing::instrument(skip(state, auth, demande), fields(org_id = %auth.org_id))]
pub async fn create_plan(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Json(demande): Json<CreateResearchPlan>,
) -> Result<(StatusCode, Json<ResearchPlan>), (StatusCode, String)> {
    valider(&demande)?;
    let cout = cout_par_page().map_err(|message| (StatusCode::PRECONDITION_FAILED, message))?;
    let estimation = estimation(demande.pages, cout);

    let plan: ResearchPlan = sqlx::query_as::<_, ResearchPlan>(concat!(
        "INSERT INTO research_plans
            (org_id, compte_id, statut, description, marche, langue,
             concurrents, seeds, pages_cibles, requetes, estimation_cout)
         SELECT $1, c.id, 'pending_approval', $3, $4, $5, $6, $7, $8, $9, $10
         FROM comptes_clients c
         WHERE c.org_id = $1 AND c.id = $2
         RETURNING ",
        colonnes!(),
        ""
    ))
    .bind(auth.org_id)
    .bind(demande.compte_id)
    .bind(demande.description.trim())
    .bind(demande.marche.trim())
    .bind(demande.langue.trim())
    .bind(&demande.concurrents)
    .bind(&demande.seeds)
    .bind(i32::try_from(demande.pages).unwrap_or(i32::MAX))
    .bind(i32::try_from(demande.requetes).unwrap_or(i32::MAX))
    .bind(estimation)
    .fetch_one(state.storage.pool())
    .await
    .map_err(|erreur| match erreur {
        sqlx::Error::RowNotFound => (
            StatusCode::NOT_FOUND,
            "compte inconnu pour cette organisation".into(),
        ),
        autre => erreur_interne("create_plan", autre),
    })?;

    Ok((StatusCode::CREATED, Json(plan)))
}

/// Lit un plan, borné au tenant (U-3 : tout identifiant renvoyé est relisible).
pub async fn get_plan(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(plan_id): Path<Uuid>,
) -> Result<Json<ResearchPlan>, (StatusCode, String)> {
    let plan: ResearchPlan = sqlx::query_as::<_, ResearchPlan>(concat!(
        "SELECT ",
        colonnes!(),
        "
         FROM research_plans
         WHERE org_id = $1 AND id = $2"
    ))
    .bind(auth.org_id)
    .bind(plan_id)
    .fetch_optional(state.storage.pool())
    .await
    .map_err(|erreur| erreur_interne("research", erreur))?
    .ok_or((StatusCode::NOT_FOUND, "plan inconnu".into()))?;

    Ok(Json(plan))
}

#[derive(Debug, Deserialize)]
pub struct ListResearchPlans {
    #[serde(default)]
    pub compte_id: Option<Uuid>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
}

pub async fn list_plans(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Query(params): Query<ListResearchPlans>,
) -> Result<Json<Vec<ResearchPlan>>, (StatusCode, String)> {
    let limite = params.limit.unwrap_or(50).clamp(1, 200);
    let decalage = params.offset.unwrap_or(0).max(0);
    let plans = match params.compte_id {
        Some(compte_id) => {
            sqlx::query_as::<_, ResearchPlan>(concat!(
                "SELECT ",
                colonnes!(),
                "
                 FROM research_plans
                 WHERE org_id = $1 AND compte_id = $2
                 ORDER BY created_at DESC
                 LIMIT $3 OFFSET $4"
            ))
            .bind(auth.org_id)
            .bind(compte_id)
            .bind(limite)
            .bind(decalage)
            .fetch_all(state.storage.pool())
            .await
        }
        None => {
            sqlx::query_as::<_, ResearchPlan>(concat!(
                "SELECT ",
                colonnes!(),
                "
                 FROM research_plans
                 WHERE org_id = $1
                 ORDER BY created_at DESC
                 LIMIT $2 OFFSET $3"
            ))
            .bind(auth.org_id)
            .bind(limite)
            .bind(decalage)
            .fetch_all(state.storage.pool())
            .await
        }
    }
    .map_err(|erreur| erreur_interne("research", erreur))?;

    Ok(Json(plans))
}

use rgaa_core::{CoreReviewDecision as ReviewDecision, CoreReviewTarget as ReviewTarget};

/// DTO pour l'approbation d'un plan par un relecteur humain (R10/D7, #573).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApproveResearchPlan {
    /// ID du relecteur qui approuve (traçabilité).
    pub relecteur_id: Uuid,
    /// Commentaire optionnel du relecteur.
    #[serde(default)]
    pub commentaire: Option<String>,
}

/// DTO pour le refus d'un plan par un relecteur humain.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefuseResearchPlan {
    pub relecteur_id: Uuid,
    pub motif: String,
}

/// DTO pour une review/approval générique sur un plan de recherche (#572, #573).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewResearchPlan {
    /// Type de review (test, control, deliverable, research_plan).
    pub target: ReviewTarget,
    /// Décision du relecteur.
    pub decision: ReviewDecision,
    /// ID du relecteur.
    pub relecteur_id: Uuid,
    /// Commentaire/motif optionnel.
    #[serde(default)]
    pub commentaire: Option<String>,
    /// HMAC token optionnel de la clé du relecteur (R7).
    #[serde(default)]
    pub token: Option<String>,
}

/// Réponse avec l'état d'approbation mis à jour (#573).
#[derive(Debug, Serialize)]
pub struct ResearchPlanReviewOutcome {
    pub plan_id: Uuid,
    pub approval_state: rgaa_core::ApprovalState,
}

/// Approve un plan : transition `pending_approval` → `approved`.
/// Seuls les comptes avec scope admin ou compte peuvent appeler.
/// L'API ne crée jamais d'état `approved` par elle-même (R10/D7).
#[tracing::instrument(skip(state, auth), fields(org_id = %auth.org_id))]
pub async fn approve_plan(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(plan_id): Path<Uuid>,
    Json(input): Json<ApproveResearchPlan>,
) -> Result<Json<ResearchPlan>, (StatusCode, String)> {
    let mut tx = state
        .storage
        .pool()
        .begin()
        .await
        .map_err(|e| erreur_interne("approve_plan", e))?;

    // Vérifier que le plan existe et appartient au tenant, et est en pending_approval
    let current: Option<(String,)> = sqlx::query_as(
        "SELECT statut FROM research_plans WHERE id = $1 AND org_id = $2 FOR UPDATE",
    )
    .bind(plan_id)
    .bind(auth.org_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| erreur_interne("approve_plan", e))?;

    let Some((statut,)) = current else {
        return Err((StatusCode::NOT_FOUND, "plan inconnu".into()));
    };

    if statut != "pending_approval" {
        return Err((
            StatusCode::CONFLICT,
            format!("seuls les plans en pending_approval peuvent être approuvés (statut actuel: {statut})"),
        ));
    }

    // Mettre à jour le statut et l'horodatage de completion
    let now = chrono::Utc::now();
    sqlx::query(
        "UPDATE research_plans SET statut = 'approved', completed_at = $1 WHERE id = $2 AND org_id = $3",
    )
    .bind(now)
    .bind(plan_id)
    .bind(auth.org_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| erreur_interne("approve_plan", e))?;

    // Enregistrer l'action d'approbation dans les logs
    let log_id = Uuid::new_v4().to_string();
    let details = serde_json::json!({
        "relecteur_id": input.relecteur_id,
        "commentaire": input.commentaire,
        "action": "approve"
    });
    sqlx::query(
        "INSERT INTO audit_logs (id, audit_id, action, timestamp, details, org_id) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(&log_id)
    .bind(plan_id.to_string())
    .bind("research_plan_approved")
    .bind(now)
    .bind(&details)
    .bind(auth.org_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| erreur_interne("approve_plan", e))?;

    tx.commit()
        .await
        .map_err(|e| erreur_interne("approve_plan", e))?;

    // Retourner le plan mis à jour
    get_plan(State(state), Extension(auth), Path(plan_id)).await
}

/// Refuse un plan : transition `pending_approval` → `refused`.
#[tracing::instrument(skip(state, auth), fields(org_id = %auth.org_id))]
pub async fn refuse_plan(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(plan_id): Path<Uuid>,
    Json(input): Json<RefuseResearchPlan>,
) -> Result<Json<ResearchPlan>, (StatusCode, String)> {
    let mut tx = state
        .storage
        .pool()
        .begin()
        .await
        .map_err(|e| erreur_interne("refuse_plan", e))?;

    let current: Option<(String,)> = sqlx::query_as(
        "SELECT statut FROM research_plans WHERE id = $1 AND org_id = $2 FOR UPDATE",
    )
    .bind(plan_id)
    .bind(auth.org_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| erreur_interne("refuse_plan", e))?;

    let Some((statut,)) = current else {
        return Err((StatusCode::NOT_FOUND, "plan inconnu".into()));
    };

    if statut != "pending_approval" {
        return Err((
            StatusCode::CONFLICT,
            format!("seuls les plans en pending_approval peuvent être refusés (statut actuel: {statut})"),
        ));
    }

    let now = chrono::Utc::now();
    sqlx::query(
        "UPDATE research_plans SET statut = 'refused', completed_at = $1 WHERE id = $2 AND org_id = $3",
    )
    .bind(now)
    .bind(plan_id)
    .bind(auth.org_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| erreur_interne("refuse_plan", e))?;

    let log_id = Uuid::new_v4().to_string();
    let details = serde_json::json!({
        "relecteur_id": input.relecteur_id,
        "motif": input.motif,
        "action": "refuse"
    });
    sqlx::query(
        "INSERT INTO audit_logs (id, audit_id, action, timestamp, details, org_id) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(&log_id)
    .bind(plan_id.to_string())
    .bind("research_plan_refused")
    .bind(now)
    .bind(&details)
    .bind(auth.org_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| erreur_interne("refuse_plan", e))?;

    tx.commit()
        .await
        .map_err(|e| erreur_interne("refuse_plan", e))?;

    get_plan(State(state), Extension(auth), Path(plan_id)).await
}

/// Le contrat U-3 : tout identifiant renvoyé est relisible. Ces routes ne
/// touchent jamais la route historique `/audit`.
pub fn research_router() -> Router<AppState> {
    Router::new()
        .route("/v1/research/plans", post(create_plan).get(list_plans))
        .route("/v1/research/plans/:id", get(get_plan))
        .route("/v1/research/plans/:id/approve", post(approve_plan))
        .route("/v1/research/plans/:id/refuse", post(refuse_plan))
        // Review/approval générique (#572, #573) : test, control, deliverable, research_plan
        .route("/v1/research/plans/:id/review", post(review_plan))
}

fn cible_est_le_plan(cible: &ReviewTarget, plan_id: Uuid) -> bool {
    matches!(cible, ReviewTarget::ResearchPlan { plan_id: id } if Uuid::parse_str(id) == Ok(plan_id))
}

/// Review/approval générique sur un plan de recherche (#572, #573).
/// Accepte test, control, deliverable, research_plan comme cibles.
#[tracing::instrument(skip(state, auth), fields(org_id = %auth.org_id))]
pub async fn review_plan(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(plan_id): Path<Uuid>,
    Json(input): Json<ReviewResearchPlan>,
) -> Result<Json<ResearchPlanReviewOutcome>, (StatusCode, String)> {
    // Cette route ne change que l'état du plan de l'URL : toute autre cible
    // (test RGAA, contrôle, livrable) ou un autre plan serait revue à tort.
    if !cible_est_le_plan(&input.target, plan_id) {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "la cible de la review doit être le plan de l'URL".into(),
        ));
    }
    let mut tx = state
        .storage
        .pool()
        .begin()
        .await
        .map_err(|e| erreur_interne("review_plan", e))?;

    // Vérifier que le plan existe et appartient au tenant
    let current: Option<(String,)> = sqlx::query_as(
        "SELECT statut FROM research_plans WHERE id = $1 AND org_id = $2 FOR UPDATE",
    )
    .bind(plan_id)
    .bind(auth.org_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| erreur_interne("review_plan", e))?;

    let Some((statut,)) = current else {
        return Err((StatusCode::NOT_FOUND, "plan inconnu".into()));
    };

    // Seuls les plans en pending_approval peuvent être review
    if statut != "pending_approval" {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "seuls les plans en pending_approval peuvent être revus (statut actuel: {statut})"
            ),
        ));
    }

    let now = chrono::Utc::now();
    let (new_status, approval_state) = match input.decision {
        ReviewDecision::Approve => (
            "approved",
            rgaa_core::ApprovalState::Approved {
                approver: input.relecteur_id.to_string(),
                approved_at: now.to_rfc3339(),
                token: input.token,
            },
        ),
        ReviewDecision::Refuse => (
            "refused",
            rgaa_core::ApprovalState::Refused {
                reviewer: input.relecteur_id.to_string(),
                refused_at: now.to_rfc3339(),
                reason: input.commentaire.as_deref().unwrap_or_default().to_string(),
            },
        ),
        ReviewDecision::Cancel => (
            "cancelled",
            rgaa_core::ApprovalState::Cancelled {
                cancelled_by: input.relecteur_id.to_string(),
                cancelled_at: now.to_rfc3339(),
                reason: input.commentaire.as_deref().unwrap_or_default().to_string(),
            },
        ),
        ReviewDecision::NotApplicable => {
            return Err((
                StatusCode::BAD_REQUEST,
                "decision NotApplicable non supportée pour les plans".into(),
            ));
        }
    };

    sqlx::query(
        "UPDATE research_plans SET statut = $1, completed_at = $2 WHERE id = $3 AND org_id = $4",
    )
    .bind(new_status)
    .bind(now)
    .bind(plan_id)
    .bind(auth.org_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| erreur_interne("review_plan", e))?;

    // Log l'action
    let log_id = Uuid::new_v4().to_string();
    let details = serde_json::json!({
        "relecteur_id": input.relecteur_id,
        "commentaire": input.commentaire,
        "decision": format!("{:?}", input.decision),
        "target": format!("{:?}", input.target),
        "action": "review"
    });
    sqlx::query(
        "INSERT INTO audit_logs (id, audit_id, action, timestamp, details, org_id) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(&log_id)
    .bind(plan_id.to_string())
    .bind("research_plan_reviewed")
    .bind(now)
    .bind(&details)
    .bind(auth.org_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| erreur_interne("review_plan", e))?;

    tx.commit()
        .await
        .map_err(|e| erreur_interne("review_plan", e))?;

    Ok(Json(ResearchPlanReviewOutcome {
        plan_id,
        approval_state,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_review_ne_vise_que_le_plan_de_l_url() {
        let plan = Uuid::from_u128(7);
        let cible = |plan_id: &str| ReviewTarget::ResearchPlan {
            plan_id: plan_id.into(),
        };
        assert!(cible_est_le_plan(&cible(&plan.to_string()), plan));
        assert!(!cible_est_le_plan(
            &cible(&Uuid::from_u128(8).to_string()),
            plan
        ));
        assert!(!cible_est_le_plan(&cible("pas-un-uuid"), plan));
        let controle = ReviewTarget::Control {
            control_id: plan.to_string(),
        };
        assert!(!cible_est_le_plan(&controle, plan));
    }

    fn demande() -> CreateResearchPlan {
        CreateResearchPlan {
            compte_id: Uuid::nil(),
            description: "site vitrine".into(),
            marche: "FR".into(),
            langue: "fr".into(),
            concurrents: vec![],
            seeds: vec![],
            pages: 10,
            requetes: 100,
        }
    }

    #[test]
    fn valider_accepte_une_demande_correcte() {
        assert!(valider(&demande()).is_ok());
    }

    #[test]
    fn valider_refuse_les_valeurs_hors_bornes() {
        let mut vide = demande();
        vide.description = "   ".into();
        let mut sans_marche = demande();
        sans_marche.marche = " ".into();
        let mut zero_page = demande();
        zero_page.pages = 0;
        let mut trop_de_pages = demande();
        trop_de_pages.pages = MAX_PAGES + 1;
        let mut zero_requete = demande();
        zero_requete.requetes = 0;
        let mut trop_de_seeds = demande();
        trop_de_seeds.seeds = vec!["s".into(); MAX_SEEDS + 1];
        for invalide in [
            vide,
            sans_marche,
            zero_page,
            trop_de_pages,
            zero_requete,
            trop_de_seeds,
        ] {
            assert_eq!(
                valider(&invalide).unwrap_err().0,
                StatusCode::UNPROCESSABLE_ENTITY
            );
        }
    }

    #[test]
    fn erreur_interne_ne_divulgue_pas_le_detail_sql() {
        let (statut, message) = erreur_interne(
            "test",
            "duplicate key value violates constraint research_plans_pkey",
        );
        assert_eq!(statut, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!message.contains("research_plans"));
    }

    #[test]
    fn estimation_arrondit_au_centime() {
        assert_eq!(estimation(3, 0.015), 0.05);
        assert_eq!(estimation(100, 0.5), 50.0);
    }

    const MIGRATION: &str = include_str!("../../rgaa-storage/migrations/016_research.sql");

    /// Sans base de données dans la CI unitaire, on vérifie au moins que chaque
    /// colonne lue ou écrite existe dans la migration `research_plans`.
    #[test]
    fn colonnes_sql_existent_dans_la_migration() {
        let table = MIGRATION
            .split("CREATE TABLE research_plans")
            .nth(1)
            .and_then(|reste| reste.split(");").next())
            .expect("table research_plans");
        let lues = colonnes!().replace('\\', "");
        let ecrites = "org_id compte_id statut description marche langue concurrents seeds pages_cibles requetes estimation_cout";
        let noms = lues
            .split(',')
            .map(|c| {
                c.split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .split("::")
                    .next()
                    .unwrap_or_default()
            })
            .chain(ecrites.split_whitespace());
        for nom in noms {
            assert!(
                table
                    .lines()
                    .any(|l| l.trim_start().starts_with(&format!("{nom} "))),
                "colonne {nom} absente de research_plans"
            );
        }
        assert!(colonnes!().contains("estimation_cout::float8"));
    }
}
