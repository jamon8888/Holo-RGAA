# Obscura 0.2.4 remonte-t-il le réseau des ressources tierces en HTTPS, et les détails TLS ?

- Label: `wayfinder:research` (AFK)
- Status: closed · Assignee: research agent
- Blocks: F-MES-1 (capture réseau), F-AUD-3 (sécurité passive), F-AUD-7 (traceurs)
- Blocked by: (none — frontier)

## Question

La capture réseau CDP a été mesurée sur une page locale en HTTP (mémoire basemind `finding/obscura-network-events`) : `requestWillBeSent`, `responseReceived` et `loadingFinished` sont émis, en double. Sur un site public en HTTPS qui charge des ressources tierces (CDN, analytics, CMP) : toutes les requêtes tierces sont-elles remontées ? `responseReceived` porte-t-il `securityDetails` (protocole, émetteur, validité) ? Les redirections et les réponses en erreur sont-elles visibles ? Les en-têtes de requête restent-ils vides ?

## Context

Mesurer avec `obscura serve` et un petit client CDP (script dans le scratchpad, pas dans le dépôt), sur 3 sites publics sans données personnelles. Comparer avec la liste des requêtes d'un Chrome headless sur les mêmes pages. Règle du registre : Chrome n'est admis que sur preuve d'échec sous Obscura. Écrire dans `research/hc-01-obscura-reseau-https.md`.

## Answer (to record on resolution)

Resolution comment + context pointer in the map's Decisions-so-far.

## Resolution (closed)

- Requêtes tierces : remontées en HTTPS (`requestWillBeSent`, `responseReceived` et `loadingFinished`, en double, à dédupliquer par `requestId`) ; 9 hôtes tiers sur les 10 vus par Chrome headless sur lemonde.fr, service-public et ikea.com/fr. Mais l'ensemble des ressources diffère : seulement 44 % des URL vues par Chrome le sont aussi par Obscura (42 à 63 % selon le site). Obscura charge des polices et des SVG en trop, et il manque des scripts en module ou chargés par d'autres scripts.
- `securityDetails` est absent de 100 % des réponses, tout comme `protocol`, `securityState`, `remoteIPAddress` et `timing`. Un certificat invalide ne produit qu'une erreur CDP sans cause. Le certificat de F-AUD-3 demande une autre source : Chrome, ou une poignée de main TLS (non mesurée).
- Redirections invisibles (seule l'URL finale est remontée). Les 4xx sont visibles. Un échec DNS ou TLS ne produit aucun événement `Network`, ni pour le document ni pour une sous-ressource.
- En-têtes de requête vides dans 100 % des cas ; en-têtes de réponse complets, tiers compris. `encodedDataLength` donne la taille décompressée, et `content-encoding` est absent.
- F-MES-1 faisable, avec ces réserves ; F-AUD-7 n'est qu'un minimum, pas un inventaire exhaustif.
- Détails : `docs/wayfinder/research/hc-01-obscura-reseau-https.md`.
