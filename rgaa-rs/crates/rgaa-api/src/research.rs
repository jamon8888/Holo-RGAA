//! Routes `/v1/research` (#749, F-AR-1) : plans Auto Research en Mode
//! Instance.
//!
//! Un plan est un livrable (R10/D7) : l'API crée et lit, elle n'approuve
//! jamais. Les prix viennent de la configuration de l'instance
//! (`RGAA_RESEARCH_COUT_PAR_PAGE`), jamais du corps de la requête (R9,
//! DC-5) ; la création part en `pending_approval` comme dans
//! `rgaa-research::EtatPlan`.

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Extension, Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{routes::AuthContext, AppState};
use rgaa_core::{AuditDomain, DomainObservation};

const MAX_GSC_IMPORT_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct ImportGscResponse {
    pub source: rgaa_research::SourceGsc,
    pub empreinte_sha256: String,
    pub nombre_lignes: usize,
    pub complet: bool,
    /// Lignes sérialisées sans la requête brute; seul son hash est exposé.
    pub lignes: Vec<rgaa_research::LigneGsc>,
    /// Absent pour un export tronqué: aucune conclusion partielle n'est publiée.
    pub constats: Option<Vec<ConstatGscResponse>>,
}

#[derive(Debug, Serialize)]
pub struct ConstatGscResponse {
    pub controle_rgaa: Option<String>,
    pub mecanisme: Option<String>,
    pub actif: String,
    pub empreinte_preuve: String,
}

#[derive(Debug, Serialize)]
pub struct CrossCheckGscResponse {
    pub audit_id: String,
    pub source: rgaa_research::SourceGsc,
    pub empreinte_sha256: String,
    pub export_complet: bool,
    pub preuves_completes: bool,
    /// `None` means the export is incomplete.
    pub gaps_confirmes: Option<Vec<rgaa_research::GapConfirme>>,
    pub constats: Option<Vec<ConstatGscResponse>>,
    pub lignes_a_revoir: usize,
}

/// Importe un JSON GSC versionné sans conserver son contenu ni ses requêtes.
pub async fn import_gsc(
    Extension(_auth): Extension<AuthContext>,
    body: Bytes,
) -> Result<Json<ImportGscResponse>, (StatusCode, String)> {
    let export = rgaa_research::importer_json(&body).map_err(|_| {
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            "export Search Console invalide".into(),
        )
    })?;
    Ok(Json(import_gsc_response(export)))
}

/// Croise un export GSC brut avec les observations SEO persistées de cet audit.
pub async fn cross_check_gsc(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Path(audit_id): Path<String>,
    body: Bytes,
) -> Result<Json<CrossCheckGscResponse>, (StatusCode, String)> {
    let export = rgaa_research::importer_json(&body).map_err(|_| {
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            "export Search Console invalide".into(),
        )
    })?;
    let audit = state
        .storage
        .get_audit_for_org(auth.org_id, &audit_id)
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "lecture de l'audit impossible".into(),
            )
        })?
        .ok_or((StatusCode::NOT_FOUND, "audit inconnu".into()))?;

    let source = export.source();
    let empreinte_sha256 = export.empreinte_sha256().to_owned();
    if !export.complet() {
        return Ok(Json(CrossCheckGscResponse {
            audit_id,
            source,
            empreinte_sha256,
            export_complet: false,
            preuves_completes: false,
            gaps_confirmes: None,
            constats: None,
            lignes_a_revoir: export.nombre_lignes(),
        }));
    }

    let (candidats, lignes_a_revoir) = candidats_seo(&export, &audit.domain_observations);
    let gaps_confirmes =
        rgaa_research::confirmer_gaps(&export, &candidats, &rgaa_research::Seuils::default());
    let constats = gaps_confirmes.as_ref().map(|gaps| {
        gaps.iter()
            .map(|gap| {
                let constat = gap.constat();
                ConstatGscResponse {
                    controle_rgaa: constat.controle_rgaa,
                    mecanisme: constat.mecanisme,
                    actif: constat.actif,
                    empreinte_preuve: constat.empreinte_preuve,
                }
            })
            .collect()
    });
    Ok(Json(CrossCheckGscResponse {
        audit_id,
        source,
        empreinte_sha256,
        export_complet: true,
        preuves_completes: lignes_a_revoir == 0,
        gaps_confirmes,
        constats,
        lignes_a_revoir,
    }))
}

fn candidats_seo(
    export: &rgaa_research::ExportGsc,
    observations: &[DomainObservation],
) -> (Vec<rgaa_research::CandidatSeo>, usize) {
    let mut candidats = Vec::new();
    let mut lignes_a_revoir = 0;
    for ligne in export.lignes() {
        if ligne.impressions < rgaa_research::Seuils::default().impressions_min {
            continue;
        }
        let Some(url) = ligne.page.as_deref().filter(|url| !url.is_empty()) else {
            lignes_a_revoir += 1;
            continue;
        };
        let statut = observations.iter().find(|observation| {
            observation.domain == AuditDomain::Seo
                && observation.subject_url == url
                && matches!(
                    observation.source.as_str(),
                    "spider HTTP response" | "sitemap link HEAD"
                )
        });
        let Some(statut) = statut.filter(|observation| observation.complete) else {
            lignes_a_revoir += 1;
            continue;
        };
        if statut
            .detail
            .get("start_url")
            .and_then(serde_json::Value::as_str)
            != Some(statut.subject_url.as_str())
        {
            lignes_a_revoir += 1;
            continue;
        }
        let Some(statut_sha256) = statut
            .evidence_sha256
            .as_deref()
            .filter(|hash| est_sha256(hash))
            .filter(|hash| *hash == empreinte_detail(&statut.detail))
        else {
            lignes_a_revoir += 1;
            continue;
        };
        let Some(statut_http) = statut
            .detail
            .get("http_status")
            .and_then(serde_json::Value::as_u64)
            .and_then(|status| u16::try_from(status).ok())
        else {
            lignes_a_revoir += 1;
            continue;
        };
        let robots: Vec<_> = observations
            .iter()
            .filter(|observation| {
                observation.domain == AuditDomain::Seo
                    && observation.subject_url == url
                    && observation.source.starts_with("robots.txt / ")
            })
            .collect();
        if robots.is_empty() {
            lignes_a_revoir += 1;
            continue;
        }
        let mut candidat_trouve = false;
        for robot in &robots {
            if !robot.complete
                || robot
                    .detail
                    .get("page_url")
                    .and_then(serde_json::Value::as_str)
                    != Some(robot.subject_url.as_str())
                || robot
                    .detail
                    .get("access")
                    .and_then(serde_json::Value::as_str)
                    != Some("autorise")
            {
                continue;
            }
            let Some(robot_cible) = robot.source.strip_prefix("robots.txt / ") else {
                continue;
            };
            if robot
                .detail
                .get("robot")
                .and_then(serde_json::Value::as_str)
                != Some(robot_cible)
                || !rgaa_audit_lisibilite_ia::LisibiliteIaAuditor::controles().is_ok_and(
                    |controles| {
                        controles
                            .iter()
                            .any(|controle| controle.robot == robot_cible)
                    },
                )
            {
                continue;
            }
            let Some(robot_sha256) = robot
                .evidence_sha256
                .as_deref()
                .filter(|hash| est_sha256(hash))
                .filter(|hash| *hash == empreinte_detail(&robot.detail))
            else {
                continue;
            };
            let mut preuve = Sha256::new();
            preuve.update(statut_sha256.as_bytes());
            preuve.update(robot_sha256.as_bytes());
            let preuve_sha256 = format!("{:x}", preuve.finalize());
            candidats.push(rgaa_research::CandidatSeo {
                requete_sha256: ligne.requete_sha256().to_owned(),
                url: url.to_owned(),
                source_preuve: statut.source.clone(),
                etat_page: rgaa_research::EtatPageCandidate::Http {
                    statut: statut_http,
                    url_finale: statut
                        .detail
                        .get("final_url")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned),
                },
                robot_cible: robot_cible.to_owned(),
                robot_autorise: Some(true),
                complet: true,
                preuve_sha256,
            });
            candidat_trouve = true;
        }
        if !candidat_trouve {
            lignes_a_revoir += 1;
        }
    }
    (candidats, lignes_a_revoir)
}

fn est_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn empreinte_detail(detail: &serde_json::Value) -> String {
    format!("{:x}", Sha256::digest(detail.to_string().as_bytes()))
}

fn import_gsc_response(export: rgaa_research::ExportGsc) -> ImportGscResponse {
    let source = export.source();
    let empreinte_sha256 = export.empreinte_sha256().to_owned();
    let nombre_lignes = export.nombre_lignes();
    let complet = export.complet();
    let constats = export
        .constats(&rgaa_research::Seuils::default())
        .map(|constats| {
            constats
                .into_iter()
                .map(|constat| ConstatGscResponse {
                    controle_rgaa: constat.controle_rgaa,
                    mecanisme: constat.mecanisme,
                    actif: constat.actif,
                    empreinte_preuve: constat.empreinte_preuve,
                })
                .collect()
        });
    let lignes = export.into_lignes();
    ImportGscResponse {
        source,
        empreinte_sha256,
        nombre_lignes,
        complet,
        lignes,
        constats,
    }
}

/// Colonnes lues, alignées sur `016_research.sql` : `requetes` est exposée
/// sous `requetes_ciblees` et `estimation_cout` (NUMERIC) en `float8`, que
/// sqlx décode en `f64` (un NUMERIC brut est refusé).
macro_rules! colonnes {
    () => {
        "id, compte_id, statut, description, marche, langue, concurrents, seeds, \
         pages_cibles, requetes AS requetes_ciblees, \
         estimation_cout::float8 AS estimation_cout, created_at"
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

/// Le contrat U-3 : tout identifiant renvoyé est relisible. Ces routes ne
/// touchent jamais la route historique `/audit`.
pub fn research_router() -> Router<AppState> {
    Router::new()
        .route("/v1/research/plans", post(create_plan).get(list_plans))
        .route("/v1/research/plans/:id", get(get_plan))
        .route(
            "/v1/research/search-console/import",
            post(import_gsc).layer(DefaultBodyLimit::max(MAX_GSC_IMPORT_BYTES)),
        )
        .route(
            "/v1/research/search-console/audits/:audit_id/cross-check",
            post(cross_check_gsc).layer(DefaultBodyLimit::max(MAX_GSC_IMPORT_BYTES)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rgaa_core::DomainObservationState;
    use sha2::Digest;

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

    fn export_gsc_json(tronque: bool) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "dimensions": ["query"],
            "rapport": {
                "lignes": [{
                    "cles": ["requete privee"],
                    "clicks": 0.0,
                    "impressions": 120.0,
                    "ctr": 0.0,
                    "position": 2.0
                }],
                "preuve_sha256": "source-fingerprint",
                "nombre_lignes": 1,
                "nombre_appels": 1,
                "tronque": tronque
            }
        }))
        .expect("fixture JSON sérialisable")
    }

    fn export_gsc_page_json() -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "dimensions": ["query", "page"],
            "rapport": {
                "lignes": [{
                    "cles": ["requete privee", "https://example.test/page"],
                    "clicks": 0.0,
                    "impressions": 120.0,
                    "ctr": 0.0,
                    "position": 2.0
                }],
                "preuve_sha256": "source-fingerprint",
                "nombre_lignes": 1,
                "nombre_appels": 1,
                "tronque": false
            }
        }))
        .expect("fixture JSON sérialisable")
    }

    #[test]
    fn import_gsc_response_pseudonymise_et_hash_le_fichier() {
        let bytes = export_gsc_json(false);
        let export = rgaa_research::importer_json(&bytes).expect("export valide");
        let response = serde_json::to_value(import_gsc_response(export)).expect("réponse JSON");
        let serialized = response.to_string();

        assert!(!serialized.contains("requete privee"));
        assert_eq!(
            response["empreinte_sha256"],
            format!("{:x}", sha2::Sha256::digest(&bytes))
        );
        assert_eq!(
            response["lignes"][0]["requete_sha256"]
                .as_str()
                .unwrap()
                .len(),
            64
        );
        assert_eq!(response["complet"], true);
        assert!(response["constats"].is_array());
    }

    #[test]
    fn import_gsc_tronque_ne_publie_aucun_constat() {
        let export = rgaa_research::importer_json(&export_gsc_json(true)).expect("export valide");
        let response = serde_json::to_value(import_gsc_response(export)).expect("réponse JSON");

        assert_eq!(response["complet"], false);
        assert!(response["constats"].is_null());
    }

    #[test]
    fn cross_check_requires_matching_page_status_and_allowed_robot_proof() {
        let export = rgaa_research::importer_json(&export_gsc_page_json()).unwrap();
        let url = "https://example.test/page";
        let observations = vec![
            DomainObservation {
                domain: AuditDomain::Seo,
                subject_url: url.into(),
                source: "spider HTTP response".into(),
                state: DomainObservationState::Issue,
                detail: serde_json::json!({"start_url": url, "http_status": 404, "final_url": null}),
                observed_at: "2026-12-12T00:00:00Z".into(),
                complete: true,
                evidence_sha256: Some(empreinte_detail(
                    &serde_json::json!({"start_url": url, "http_status": 404, "final_url": null}),
                )),
            },
            DomainObservation {
                domain: AuditDomain::Seo,
                subject_url: url.into(),
                source: "robots.txt / GPTBot".into(),
                state: DomainObservationState::Observed,
                detail: serde_json::json!({"page_url": url, "robot": "GPTBot", "access": "autorise", "collection_sha256": "a".repeat(64)}),
                observed_at: "2026-12-12T00:00:00Z".into(),
                complete: true,
                evidence_sha256: Some(empreinte_detail(
                    &serde_json::json!({"page_url": url, "robot": "GPTBot", "access": "autorise", "collection_sha256": "a".repeat(64)}),
                )),
            },
        ];
        let (candidats, review) = candidats_seo(&export, &observations);
        let gaps =
            rgaa_research::confirmer_gaps(&export, &candidats, &rgaa_research::Seuils::default())
                .unwrap();

        assert_eq!(review, 0);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].url, url);
        assert_eq!(gaps[0].robot_cible, "GPTBot");
        assert_eq!(gaps[0].source_seo, "spider HTTP response");

        let mut changed_robot_detail = observations.clone();
        changed_robot_detail[1].detail["rule"] = serde_json::json!("Disallow: /");
        let (candidats, _) = candidats_seo(&export, &changed_robot_detail);
        assert!(rgaa_research::confirmer_gaps(
            &export,
            &candidats,
            &rgaa_research::Seuils::default(),
        )
        .unwrap()
        .is_empty());

        let mut relabeled_robot = observations.clone();
        relabeled_robot[1].source = "robots.txt / ClaudeBot".into();
        let (candidats, review) = candidats_seo(&export, &relabeled_robot);
        assert!(candidats.is_empty());
        assert_eq!(review, 1);

        let mut transplanted_robot_page = observations.clone();
        transplanted_robot_page[1].detail["page_url"] =
            serde_json::json!("https://other.test/page");
        let (candidats, review) = candidats_seo(&export, &transplanted_robot_page);
        assert!(candidats.is_empty());
        assert_eq!(review, 1);

        let mut transplanted_status_url = observations.clone();
        transplanted_status_url[0].detail["start_url"] =
            serde_json::json!("https://other.test/page");
        let transplanted_status_detail = serde_json::json!({"start_url": "https://other.test/page", "http_status": 404, "final_url": null});
        transplanted_status_url[0].evidence_sha256 =
            Some(empreinte_detail(&transplanted_status_detail));
        let (candidats, review) = candidats_seo(&export, &transplanted_status_url);
        assert!(candidats.is_empty());
        assert_eq!(review, 1);

        let blocked_robot = DomainObservation {
            state: DomainObservationState::Issue,
            detail: serde_json::json!({"access": "bloque"}),
            ..observations[1].clone()
        };
        let (candidats, _) = candidats_seo(&export, &[observations[0].clone(), blocked_robot]);
        assert!(rgaa_research::confirmer_gaps(
            &export,
            &candidats,
            &rgaa_research::Seuils::default(),
        )
        .unwrap()
        .is_empty());

        let mut without_status_hash = observations.clone();
        without_status_hash[0].evidence_sha256 = None;
        let (candidats, review) = candidats_seo(&export, &without_status_hash);
        assert!(candidats.is_empty());
        assert_eq!(review, 1);

        let mut unknown_robot = observations.clone();
        unknown_robot[1].source = "robots.txt / UncataloguedBot".into();
        let (candidats, review) = candidats_seo(&export, &unknown_robot);
        assert!(candidats.is_empty());
        assert_eq!(review, 1);
    }

    #[test]
    fn query_only_gsc_rows_require_review_without_a_page_association() {
        let export = rgaa_research::importer_json(&export_gsc_json(false)).unwrap();
        let (candidats, review) = candidats_seo(&export, &[]);
        assert!(candidats.is_empty());
        assert_eq!(review, 1);
        assert!(rgaa_research::confirmer_gaps(
            &export,
            &candidats,
            &rgaa_research::Seuils::default(),
        )
        .unwrap()
        .is_empty());
    }
}
