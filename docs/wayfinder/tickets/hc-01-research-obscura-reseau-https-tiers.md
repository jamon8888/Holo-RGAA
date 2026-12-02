# Obscura 0.2.4 remonte-t-il le réseau des ressources tierces en HTTPS, et les détails TLS ?

- Label: `wayfinder:research` (AFK)
- Status: open · Assignee: (unclaimed)
- Blocks: F-MES-1 (capture réseau), F-AUD-3 (sécurité passive), F-AUD-7 (traceurs)
- Blocked by: (none — frontier)

## Question

La capture réseau CDP a été mesurée sur une page locale en HTTP (mémoire basemind `finding/obscura-network-events`) : `requestWillBeSent`, `responseReceived` et `loadingFinished` sont émis, en double. Sur un site public en HTTPS qui charge des ressources tierces (CDN, analytics, CMP) : toutes les requêtes tierces sont-elles remontées ? `responseReceived` porte-t-il `securityDetails` (protocole, émetteur, validité) ? Les redirections et les réponses en erreur sont-elles visibles ? Les en-têtes de requête restent-ils vides ?

## Context

Mesurer avec `obscura serve` et un petit client CDP (script dans le scratchpad, pas dans le dépôt), sur 3 sites publics sans données personnelles. Comparer avec la liste des requêtes d'un Chrome headless sur les mêmes pages. Règle du registre : Chrome n'est admis que sur preuve d'échec sous Obscura. Écrire dans `research/hc-01-obscura-reseau-https.md`.

## Answer (to record on resolution)

Resolution comment + context pointer in the map's Decisions-so-far.
