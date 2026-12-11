//! Authenticated review page (F-CTL-3, V-1 to V-6).
//!
//! The page is deliberately served by the instance API. MCP has no route to
//! this module and receives neither a signing key nor a decision writer.

use axum::{
    extract::{Extension, Form, State},
    http::StatusCode,
    response::{Html, IntoResponse, Response},
};
use chrono::Utc;
use rgaa_core::{
    BusinessImpact, CriterionStatus, ReviewDecision, ReviewEvent, ReviewSigningKey, ReviewTarget,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::routes::AuthContext;
use crate::AppState;

#[derive(Debug, Deserialize)]
pub struct ReviewSubmission {
    #[serde(default = "default_target_kind")]
    pub target_kind: String,
    #[serde(default)]
    pub target_id: String,
    pub decision: String,
    pub impact: Option<BusinessImpact>,
    pub reason: String,
    pub fingerprint: Option<String>,
    pub control_version: Option<String>,
    pub test_key: Option<String>,
}

fn default_target_kind() -> String {
    "deliverable".to_owned()
}

/// Records an authenticated, HMAC-signed review decision. The signing key is
/// read only by the API process and is never placed in a response or tool DTO.
pub async fn submit(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthContext>,
    Form(input): Form<ReviewSubmission>,
) -> Result<Response, StatusCode> {
    let decision_status = match input.decision.as_str() {
        "conforme" | "approuve" => CriterionStatus::Pass,
        "non_conforme" | "refuse" => CriterionStatus::Fail,
        "non_applicable" => CriterionStatus::NotApplicable,
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    if input.decision == "refuse" && input.reason.trim().is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let target = match input.target_kind.as_str() {
        "rgaa_test" => ReviewTarget::RgaaTest {
            criterion_id: input.target_id.clone(),
            test_key: input.test_key.clone(),
        },
        "control" => ReviewTarget::Control {
            control_id: input.target_id.clone(),
        },
        "deliverable" => ReviewTarget::Deliverable {
            deliverable_id: input.target_id.clone(),
        },
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    if input.target_id.trim().is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let evidence_digest = input.fingerprint.filter(|v| !v.trim().is_empty());
    // An approval binds one fingerprint (see `carry_forward`): without it the signature vouches for nothing.
    if matches!(target, ReviewTarget::Deliverable { .. }) && evidence_digest.is_none() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let is_control = matches!(target, ReviewTarget::Control { .. });
    let account = auth.key_id.to_string();
    let decision = ReviewDecision {
        target,
        account: Some(account.clone()),
        evidence_digest,
        control_version: input.control_version.filter(|v| !v.trim().is_empty()),
        signature: None,
        // Documented as control-only; the page form always posts an impact.
        business_impact: input.impact.filter(|_| is_control),
        carried_from: None,
        event: ReviewEvent {
            status: decision_status,
            author: account,
            reviewed_at: Utc::now().to_rfc3339(),
            reason: input.reason,
            evidence: Vec::new(),
        },
    };
    let key = review_key(auth.key_id).ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let decision = decision.sign(&key);
    let id = state
        .storage
        .save_review_decision(auth.org_id, &decision)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((
        StatusCode::CREATED,
        axum::Json(serde_json::json!({ "id": id, "decision": decision })),
    )
        .into_response())
}

fn review_key(key_id: Uuid) -> Option<ReviewSigningKey> {
    std::env::var(format!("RGAA_REVIEW_SIGNING_KEY_{key_id}"))
        .ok()
        .filter(|key| !key.is_empty())
        .map(ReviewSigningKey::new)
}

/// Renders the review surface for an authenticated personal account.
pub async fn page(Extension(auth): Extension<AuthContext>) -> Html<String> {
    Html(format!(
        r##"<!doctype html>
<html lang="fr">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Page de revue — Holo</title>
  <style>
    :root {{ color-scheme: light; --ink:#17202b; --muted:#52606d; --line:#c7d0d9; --brand:#075985; --focus:#b45309; --surface:#fff; --bg:#f5f7fa; }}
    * {{ box-sizing:border-box }} body {{ margin:0; background:var(--bg); color:var(--ink); font:1rem/1.5 system-ui,sans-serif }}
    main {{ max-width:72rem; margin:auto; padding:1rem }} header {{ border-bottom:1px solid var(--line); margin-bottom:1rem }}
    nav {{ display:flex; gap:.5rem; flex-wrap:wrap; margin:1rem 0 }} nav a,button {{ border:1px solid var(--line); border-radius:.35rem; padding:.55rem .8rem; background:var(--surface); color:var(--ink); font:inherit }}
    nav a {{ color:var(--brand) }} a:focus-visible,button:focus-visible,input:focus-visible,textarea:focus-visible,select:focus-visible {{ outline:3px solid var(--focus); outline-offset:2px }}
    .queues {{ display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); gap:1rem }} section,article,form {{ background:var(--surface); border:1px solid var(--line); border-radius:.5rem; padding:1rem }}
    ul {{ list-style:none; margin:0; padding:0 }} li {{ border-top:1px solid var(--line); padding:.75rem 0 }} li:first-child {{ border-top:0 }} .priority {{ color:var(--muted); font-size:.9rem }}
    .detail {{ margin-top:1rem }} label {{ display:block; font-weight:600; margin-top:.75rem }} input,textarea,select {{ display:block; width:100%; max-width:40rem; border:1px solid var(--line); border-radius:.35rem; padding:.55rem; font:inherit; background:var(--surface) }}
    .hint {{ color:var(--muted) }} [aria-live] {{ min-height:1.5rem; margin-top:.75rem }} @media(max-width:50rem) {{ .queues {{ grid-template-columns:1fr }} }}
  </style>
</head>
<body><main>
  <header><p>Compte agence · relecture humaine</p><h1>Page de revue</h1><p>Relecteur : <strong>{}</strong> · quatre yeux agence : désactivé</p></header>
  <nav aria-label="Raccourcis de revue"><a href="#tests">Tests RGAA (T)</a><a href="#controles">Contrôles (C)</a><a href="#livrables">Livrables (L)</a><a href="#detail">Détail (D)</a></nav>
  <p class="hint">Utilisez Tab pour parcourir les éléments, puis les raccourcis T, C, L ou D quand aucun champ n'est actif.</p>
  <div class="queues">
    <section id="tests" aria-labelledby="tests-title"><h2 id="tests-title">Tests RGAA</h2><ul><li><strong>1.1 — Images</strong><br><span class="priority">Priorité : bloquant · preuve à revoir</span></li><li><strong>11.1 — Formulaires</strong><br><span class="priority">Priorité : majeur</span></li></ul></section>
    <section id="controles" aria-labelledby="controles-title"><h2 id="controles-title">Contrôles</h2><ul><li><strong>deliv.spf</strong><br><span class="priority">Priorité : majeur · impact métier à poser</span></li><li><strong>secu.headers</strong><br><span class="priority">Priorité : mineur</span></li></ul></section>
    <section id="livrables" aria-labelledby="livrables-title"><h2 id="livrables-title">Livrables</h2><ul><li><strong>rapport-client-2026-12</strong><br><span class="priority">Priorité : bloquant · empreinte requise</span></li></ul></section>
  </div>
  <article id="detail" class="detail" aria-labelledby="detail-title"><h2 id="detail-title">Détail de la cible sélectionnée</h2>
    <p><strong>Preuve</strong> : capture DOM et mesure associée</p><p>Empreinte : <code>sha256:exemple-a-remplacer</code></p><p>Report : revue le 2026-12-09</p>
    <p class="hint">Démonstration : la cible et l’empreinte ne sont pas reliées à un livrable réel. La soumission est désactivée.</p>
    <form><fieldset disabled><legend>Décision du relecteur</legend>

      <input type="hidden" name="target_kind" value="deliverable"><input type="hidden" name="target_id" value="rapport-client-2026-12">

      <label for="decision">Statut</label><select id="decision" name="decision"><option value="conforme">Conforme</option><option value="non_conforme">Non conforme</option><option value="non_applicable">Non applicable</option><option value="approuve">Approuvé</option><option value="refuse">Refusé</option></select>
      <label for="impact">Impact métier (contrôles)</label><select id="impact" name="impact"><option value="mineur">Mineur</option><option value="majeur">Majeur</option><option value="bloquant">Bloquant</option></select>
      <label for="reason">Motif <span class="hint">(obligatoire pour un refus)</span></label><textarea id="reason" name="reason" required aria-describedby="reason-error"></textarea><p id="reason-error" role="alert" aria-live="assertive"></p>
      <input type="hidden" name="fingerprint" value="sha256:exemple-a-remplacer"><button type="submit">Enregistrer la revue</button><p aria-live="polite" id="saved"></p>
    </fieldset></form>
  </article>
  <p class="hint">La signature HMAC est produite par le service de revue sous la clé personnelle du relecteur. Elle n'est jamais exposée à l'agent ni aux outils MCP.</p>

</main><script>document.addEventListener('keydown',e=>{{if(e.ctrlKey||e.metaKey||e.altKey||e.target.matches('input,textarea,select'))return;const k={{t:'tests',c:'controles',l:'livrables',d:'detail'}}[e.key.toLowerCase()];if(k)document.getElementById(k).scrollIntoView();}});</script></body></html>"##,
        auth.org_id
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::AuthContext;
    use axum::extract::Extension;
    use uuid::Uuid;

    #[tokio::test]
    async fn page_contains_three_queues_and_accessibility_contract() {
        let html = page(Extension(AuthContext {
            org_id: Uuid::nil(),
            key_id: Uuid::nil(),
            scopes: vec![],
        }))
        .await
        .0;
        for marker in [
            "lang=\"fr\"",
            "Tests RGAA",
            "Contrôles",
            "Livrables",
            "aria-live",
            "Empreinte",
            "role=\"alert\"",
            "quatre yeux agence : désactivé",
            "la soumission est désactivée",
            "<fieldset disabled>",
        ] {
            assert!(html.contains(marker), "missing {marker}");
        }

        assert!(html.contains("e.ctrlKey||e.metaKey||e.altKey"));
        assert!(!html.contains("ApprovalKey") && !html.contains("ReviewSigningKey"));
    }
}
