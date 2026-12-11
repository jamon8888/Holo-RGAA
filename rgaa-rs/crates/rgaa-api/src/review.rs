//! Authenticated review page (F-CTL-3, V-1 to V-6).
//!
//! The page is deliberately served by the instance API. MCP has no route to
//! this module and receives neither a signing key nor a decision writer.

use axum::{extract::Extension, response::Html};

use crate::routes::AuthContext;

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
    <form method="post" action="/review/decisions"><fieldset><legend>Décision du relecteur</legend>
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
        ] {
            assert!(html.contains(marker), "missing {marker}");
        }
        // Ctrl/Cmd+C, Ctrl+D... must keep their browser meaning, not jump to a queue.
        assert!(html.contains("e.ctrlKey||e.metaKey||e.altKey"));
        assert!(!html.contains("ApprovalKey") && !html.contains("ReviewSigningKey"));
    }
}
