//! Allers-retours des plans, observations et clusters Auto Research sur le
//! schéma réel (`016_research.sql`). Requiert `DATABASE_URL` vers une base
//! **jetable** : `cargo test -p rgaa-storage --test research_storage -- --ignored`.

use rgaa_storage::{
    PostgresStorage, ResearchClusterRow, ResearchObservationRow, ResearchPlanRow, Storage,
};
use uuid::Uuid;

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing to a disposable PostgreSQL database"]
async fn plan_observations_et_clusters_font_l_aller_retour() {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL to a disposable database");
    let storage = PostgresStorage::new(&url).await.expect("connect");
    let (org, autre_org) = (Uuid::new_v4(), Uuid::new_v4());
    for (id, nom) in [(org, "rs-a"), (autre_org, "rs-b")] {
        sqlx::query("INSERT INTO organizations (id, name, plan) VALUES ($1, $2, 'professional')")
            .bind(id)
            .bind(nom)
            .execute(storage.pool())
            .await
            .expect("organization");
    }
    let compte_id: Uuid = sqlx::query_scalar(
        "INSERT INTO comptes_clients (org_id, nom) VALUES ($1, 'client') RETURNING id",
    )
    .bind(org)
    .fetch_one(storage.pool())
    .await
    .expect("compte");

    let plan = ResearchPlanRow {
        id: Uuid::new_v4(),
        org_id: org,
        compte_id,
        statut: "pending_approval".into(),
        description: "site vitrine".into(),
        marche: "FR".into(),
        langue: "fr".into(),
        concurrents: vec![],
        seeds: vec!["seed".into()],
        pages_cibles: 10,
        requetes_ciblees: 100,
        estimation_cout: 1.3,
        cout_reel: 0.0,
        created_at: chrono::Utc::now(),
        completed_at: None,
    };
    storage
        .save_research_plan(org, &plan)
        .await
        .expect("save plan");
    // Sauvegarder deux fois met à jour sans erreur.
    storage
        .save_research_plan(org, &plan)
        .await
        .expect("resave plan");
    let lu = storage
        .get_research_plan(org, plan.id)
        .await
        .expect("get plan")
        .expect("plan");
    assert_eq!(lu.estimation_cout, 1.3);
    assert!(storage
        .get_research_plan(autre_org, plan.id)
        .await
        .expect("get plan")
        .is_none());
    assert_eq!(
        storage
            .list_research_plans(org, Some(compte_id), 10, 0)
            .await
            .expect("list")
            .len(),
        1
    );
    storage
        .update_research_plan_status(org, plan.id, "approved")
        .await
        .expect("status");

    let obs = ResearchObservationRow {
        id: Uuid::new_v4(),
        plan_id: plan.id,
        requete: "q".into(),
        page_url: Some("https://example.test/".into()),
        impressions: 120,
        clics: 3,
        position_moyenne: Some(7.5),
        preuve_sha256: "a".repeat(64),
        tronque: false,
        collecte_le: chrono::Utc::now(),
    };
    storage
        .save_research_observations(org, plan.id, &[obs])
        .await
        .expect("save observations");
    assert_eq!(
        storage
            .get_research_observations(org, plan.id)
            .await
            .expect("get observations")
            .len(),
        1
    );
    assert!(storage
        .get_research_observations(autre_org, plan.id)
        .await
        .expect("get observations")
        .is_empty());

    let cluster = ResearchClusterRow {
        id: Uuid::new_v4(),
        plan_id: plan.id,
        requete_principale: "q".into(),
        requetes: vec!["q".into()],
        pages_communes: vec![],
        impressions: 120,
        cible: "maj_page".into(),
    };
    storage
        .save_research_clusters(org, plan.id, &[cluster])
        .await
        .expect("save clusters");
    assert_eq!(
        storage
            .get_research_clusters(org, plan.id)
            .await
            .expect("get clusters")
            .len(),
        1
    );
    assert!(storage
        .get_research_clusters(autre_org, plan.id)
        .await
        .expect("get clusters")
        .is_empty());
}
