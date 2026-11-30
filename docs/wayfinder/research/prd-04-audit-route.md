# prd-04 — État réel de la route /audit de rgaa-api à HEAD

Lecture du code seule (aucune exécution). Chemins relatifs à `rgaa-rs/crates/`. basemind indisponible : grep/read.

## Conclusion (3 réponses)

| Question | Réponse à HEAD | Preuve |
|---|---|---|
| Écoute par défaut | `0.0.0.0:3000` (toutes interfaces), surchargeable par `LISTEN_ADDR` | `rgaa-api/src/main.rs:98` ; aide `main.rs:22` |
| `POST /audit` et `GET /audit/:id` authentifiés ? | **Non.** Ni clé API, ni licence | `rgaa-api/src/lib.rs:274-277` (routes dans `legacy_routes`, seulement `apply_resilience`) ; commentaire explicite `lib.rs:269-272` ("unauthenticated", "NOT licence-checked", #87) ; `routes.rs:69` et `routes.rs:98` ("deprecated, unauthenticated") |
| Filtrage SSRF (privé, loopback, lien-local, métadonnées cloud) | **Aucun**, ni dans l'API, ni dans l'orchestrateur, ni dans le core | voir ci-dessous |

## Détail

- Auth : `auth_middleware` (Bearer, `routes.rs:318-336`) n'est posé via `route_layer` que sur `protected_routes` (`lib.rs:244-262`) et `batch_routes` (`lib.rs:291-297`). `legacy_routes` est mergé sans cette couche (`lib.rs:299-302`). Le CORS fermé par défaut (`lib.rs:211-227`) ne protège pas : il ne concerne que les navigateurs, pas curl/serveur-à-serveur.
- Seuls garde-fous sur `/audit` : timeout 600 s (`lib.rs:41-47`) et 8 audits concurrents avec load-shed 503 (`lib.rs:52-58`, `97-107`). C'est de la résilience, pas du contrôle d'accès : n'importe quel appelant réseau peut occuper les 8 slots.
- Handler : `run_audit` (`routes.rs:71-96`) passe `payload.url` tel quel (`String`, `AuditRequest.url` `routes.rs:17`) à `Orchestrator::run_crawl_and_audit` (`routes.rs:81`, `rgaa-orchestrator/src/pipeline.rs:649-654, 868+`). Aucune validation de schéma/hôte/IP. `GET /audit/:id` (`routes.rs:98-111`) lit le stockage par id sans contrôle de propriété : lecture ouverte des résultats de tout le monde.
- SSRF : grep `is_private|is_loopback|is_link_local|169.254|is_unspecified|IpAddr|ssrf|blocklist` dans `rgaa-api/src`, `rgaa-orchestrator/src`, `rgaa-core/src`, `rgaa-spider/src`, `rgaa-obscura/src`, `rgaa-agent/src` : **0 occurrence**. Les seuls `Url::parse` de l'orchestrateur servent à filtrer `http|https` et même hôte pour les liens de sitemap (`sitemap_links.rs:140-149`, `site_comparison.rs:79-100`) : cohérence de site, pas défense SSRF. Le point d'entrée n'est donc pas protégé, et le crawl (spider + navigateur Obscura) suit l'URL fournie, redirections incluses (non vérifié en exécution).
- Même défaut sur les routes authentifiées : `POST /v1/batches` borne seulement le nombre d'URL (`batch.rs:572-573`), sans validation d'hôte. L'auth réduit l'exposition mais ne supprime pas le SSRF pour un porteur de clé (SSRF authentifié).
- Risque combiné (écoute 0.0.0.0 + sans auth + sans filtre) : un tiers atteignant le port 3000 peut faire fetcher/rendre `http://169.254.169.254/...`, `http://127.0.0.1:<port>` ou un service interne par le serveur, avec le contenu éventuellement renvoyé via les résultats (`GET /audit/:id`).

## Tests existants (aucun ne couvre /audit côté API)

- `rgaa-api/tests/license_wiring.rs` : monte la vraie app via `build_app_with_api_keys` avec `StubStorage` + lazy pool (`:155-174`) ; vérifie 401 sans clé sur `/v1/*` (`:238-252`) et que `/health`, `/criteria` restent ouverts (`:220-224`). Aucune requête sur `/audit` ni `/audit/:id`.
- `rgaa-api/tests/route_captures.rs` : motifs de capture axum 0.7 (`/v1/audit-bundles/:id`), pas la route legacy.
- `rgaa-api/tests/resilience_test.rs` : timeout/concurrence sur un routeur minimal.
- `rgaa-api/tests/batch_endpoints.rs` : machine d'état des batches.
- `rgaa-license/tests/license_test.rs:345-443` : utilise `/audit` et `/audit/:id` sur un routeur jouet, pas sur `rgaa-api`.
- `rgaa-api/src/lib.rs:313-367` : tests CORS uniquement.
- Aucun test SSRF dans le workspace.

## Test d'intégration minimal proposé pour CA-14 (non écrit)

CA-14 n'est pas défini dans le ticket ; hypothèse de travail : « la route d'audit n'est pas appelable sans authentification et refuse les cibles internes ». Fichier proposé : `rgaa-api/tests/audit_route_exposure.rs`, qui réutilise tel quel `StubStorage`, `Keys`, `app()` de `license_wiring.rs` (à copier ou à extraire en module `tests/common`). Sans réseau tiers : cible `127.0.0.1:1` (port fermé, local) ; un `RecordingRunner`/orchestrateur espion n'est pas nécessaire pour le volet auth car le rejet doit précéder le handler.

```rust
// 1. Auth (rouge à HEAD : 500 ou réponse du handler au lieu de 401)
#[tokio::test]
async fn legacy_audit_routes_require_a_bearer_key() {
    let app = app(gate(Licence::None));
    for (m, p, body) in [
        (Method::POST, "/audit", Some(json!({"url":"http://127.0.0.1:1/"}))),
        (Method::GET,  "/audit/some-id", None),
    ] {
        let r = send(&app, m, p, None, body).await;          // aucune clé
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED, "{p}");
    }
}

// 2. SSRF (rouge à HEAD : le handler tente le crawl au lieu de refuser)
#[tokio::test]
async fn audit_rejects_internal_targets_before_any_fetch() {
    let app = app(gate(Licence::None));
    for url in ["http://127.0.0.1:1/", "http://169.254.169.254/latest/meta-data/",
                "http://10.0.0.1/", "http://[::1]/", "http://localhost/",
                "file:///etc/passwd"] {
        let r = send(&app, Method::POST, "/audit", Some(KEY), Some(json!({"url": url}))).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{url}"); // ou 403, à trancher
    }
}
```

Le test 1 prouve l'auth ; le test 2 prouve le filtrage côté serveur (avec clé valide, pour isoler la cause du refus). Pour prouver « aucune requête sortante », ajouter un `TcpListener` local sur port éphémère et vérifier qu'il n'a reçu aucune connexion (même motif que la règle `with_ephemeral_port` du CLAUDE.md). Corrections attendues côté code (hors périmètre) : mettre `/audit` derrière `auth_middleware` ou le retirer ; valider l'URL (schéma http/https, résolution DNS puis rejet des IP privées/loopback/lien-local/métadonnées, re-vérification après redirection) dans un point unique appelé par `run_audit` et `create_batch`; `LISTEN_ADDR` par défaut `127.0.0.1:3000`.

## Non vérifié

Comportement réel du crawl face à une redirection vers une IP interne ; valeur exacte de CA-14 ; handlers `/v1/audit-bundles` (non concernés par la question).
