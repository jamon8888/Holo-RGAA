# État réel de la route /audit de rgaa-api à HEAD

- Label: `wayfinder:research` (AFK)
- Status: closed · Assignee: research agent
- Blocks: Capacité d'exécution (lot A2)
- Blocked by: (none — frontier)

## Question

À HEAD, la route `/audit` de `rgaa-api` est-elle authentifiée, ouverte au réseau (écoute par défaut), et protégée contre les adresses privées (SSRF) ? Lire le code et les tests existants, écrire le test minimal qui le prouve sans l'exécuter contre un tiers.

## Context

Le CORS est maintenant fermé par défaut ; l'écoute par défaut est toujours 0.0.0.0:3000 et `/audit` semble hors des couches d'auth (`lib.rs`). Écrire dans `research/prd-04-audit-route.md` ; ne modifier aucun code.

## Answer (to record on resolution)

Resolution comment + context pointer in the map's Decisions-so-far.

## Resolution (closed)

- Écoute par défaut : 0.0.0.0:3000 (`rgaa-api/src/main.rs:98`).
- POST /audit et GET /audit/:id : NON authentifiés, NON soumis à la licence (`lib.rs:269-277`).
- SSRF : aucun filtre IP privée/loopback/lien-local/métadonnées dans api, orchestrator ni core (0 occurrence).
- `POST /v1/batches` : auth présente mais pas de validation d'hôte (`batch.rs:572`).
- Tests : aucun test /audit côté rgaa-api ; aucun test SSRF dans le workspace.
- Test minimal CA-14 (auth 401 + cibles internes refusées) proposé, non écrit.
- Détail : `docs/wayfinder/research/prd-04-audit-route.md`.
