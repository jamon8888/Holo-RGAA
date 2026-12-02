# Connecteurs sous mandat : API officielles et serveurs MCP existants

- Label: `wayfinder:research` (AFK)
- Status: closed · Assignee: research agent
- Blocks: F-DIST-5 (J2)
- Blocked by: (none — frontier, non urgent)

## Question

Pour Search Console, Google Analytics, un CRM courant en agence, et la bibliothèque publicitaire de Meta : existe-t-il des serveurs MCP officiels ? Sinon, quelles API officielles, quelle authentification (OAuth délégué par le compte client), quelles conditions d'usage commercial et quelles limites ?

## Context

Aucune donnée de projet dans les requêtes. Documentation officielle des éditeurs. Écrire dans `research/hc-05-connecteurs.md`.

## Answer (to record on resolution)

Resolution comment + context pointer in the map's Decisions-so-far.

## Resolution (closed)

- Note : `research/hc-05-connecteurs.md` (2026-12-02, sources primaires).
- MCP officiels : GA4 (`googleanalytics/google-analytics-mcp`, local), HubSpot (`mcp.hubspot.com`, GA depuis le 2026-04-13), Pipedrive (annoncé le 2026-06-30) ; aucun pour Search Console ni pour l'Ad Library de Meta.
- Recommandation F-DIST-5 : appeler les API officielles en direct avec des scopes en lecture seule (`webmasters.readonly`, `analytics.readonly`, `*.read`), un OAuth par compte client ; les MCP officiels supposent un utilisateur connecté et ne servent pas à la veille sans surveillance.
- F-CPT-6 : jetons de rafraîchissement chiffrés hors base, révocables chez nous et chez le client (retrait de l'app ou de l'utilisateur).
- Risques : vérification de l'app OAuth Google (délai, audit possible), usage limité des données Google, interdiction d'entraîner des modèles dans les conditions HubSpot du 2026-05-04, conditions de l'Ad Library API non lues (403).
- Meta : l'API couvre toutes les pubs diffusées dans l'UE (archivées 1 an) et seulement les pubs politiques hors UE ; plus aucune pub politique diffusée dans l'UE depuis le 2025-10-06 (TTPA) ; ce n'est pas un connecteur sous mandat.
