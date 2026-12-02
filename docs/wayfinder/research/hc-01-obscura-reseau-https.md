# Obscura 0.2.4 : capture réseau CDP des ressources tierces en HTTPS

Mesure du 2026-12-02. Ticket : `tickets/hc-01-research-obscura-reseau-https-tiers.md`.

## Méthode

- **Obscura** : binaire `obscura` 0.2.4 installé localement, lancé comme `rgaa-obscura` le fait (`lib.rs` : `serve --port <port> --quiet`), un port libre par lancement, sans `--stealth`. `--allow-private-network` seulement pour la page d'erreurs locale (voir plus bas).
- **Référence** : Chrome headless shell 159.0.8154.6 (« Google Chrome for Testing », installé par Playwright dans `~/.cache/ms-playwright/chromium_headless_shell-1255`), lancé avec `--headless --remote-debugging-port`, avec un profil temporaire qui a été supprimé ensuite.
- **Client** : un même script Node CDP pour les deux navigateurs (dans le scratchpad, hors dépôt) : `Target.createTarget` + `attachToTarget` (flatten), `Network.enable`, `Page.enable`, `Page.navigate`, attente de 15 s, puis enregistrement de tous les événements. L'analyse déduplique par `requestId`.
- **Sites** (pages d'accueil publiques, sans compte) : un site gouvernemental `https://www.service-public.fr/` (redirigé vers `service-public.gouv.fr`), un e-commerce `https://www.ikea.com/fr/fr/` et un média `https://www.lemonde.fr/`. Decathlon, info.gouv.fr et Boulanger ont aussi été essayés, puis écartés : ils bloquent les robots, sous Obscura **comme** sous Chrome headless (Cloudflare challenge, HTTP 403 ; Boulanger, HTTP 400).
- **Erreurs** : navigation vers un hôte inexistant (`nonexistent-host.invalid`), vers `expired.badssl.com`, vers `self-signed.badssl.com` et vers une URL 404 de lemonde.fr. Une page locale charge en sous-ressources un hôte inexistant, un certificat expiré, une image 404 et une URL `http://` que le serveur redirige vers `https://`.
- **Limites** : une seule exécution par site et par navigateur. L'IP de sortie de la machine semble hors de France : les en-têtes CDN de lemonde.fr citent IAD, et `/` y redirige vers `/en/`. Un tiers, ici, est un hôte dont les deux derniers labels du nom diffèrent de ceux du site final. Cette approximation compte `jcmm.service-public.fr` et `img.lemde.fr` comme tiers. Tous les processus lancés ont été tués.

## 1. Comptages par site (requêtes uniques après dédup par `requestId`)

| | lemonde.fr Obscura | lemonde.fr Chrome | service-public Obscura | service-public Chrome | ikea.com/fr Obscura | ikea.com/fr Chrome |
|---|---|---|---|---|---|---|
| Événements `requestWillBeSent` bruts | 142 | 56 | 588 | 97 | 576 | 433 |
| Requêtes uniques | 71 | 54 | 294 | 96 | 288 | 433 |
| … dont tierces | 31 | 23 | 7 | 8 | 8 | 9 |
| Hôtes tiers distincts | 4 | 4 | 2 | 3 | 3 | 3 |
| Avec `responseReceived` / `loadingFinished` | 71 / 71 | 54 / 54 | 294 / 294 | 96 / 96 | 288 / 288 | 433 / 433 |
| `loadingFailed` | 0 | 1 (`ERR_ABORTED`) | 0 | 0 | 0 | 0 |
| Redirections visibles (`redirectResponse`) | 0 | 2 (307) | 0 | 1 (301) | 0 | 0 |
| `securityDetails` présents | 0 | 52 | 0 | 94 | 0 | 430 |
| `requestWillBeSent` avec en-têtes de requête non vides | 0/142 | 56/56 | 0/588 | 97/97 | 0/576 | 433/433 |
| Somme de `encodedDataLength` | 3 679 kio | 1 291 kio | 4 024 kio | 966 kio | 12 902 kio | 3 031 kio |
| Scripts / images / polices | 13 / 28 / 18 | 13 / 20 / 6 | 32 / 236 / 20 | 47 / 29 / 4 | 48 / 100 / 8 | 270 / 51 / 2 |

Hôtes tiers vus :
- lemonde.fr : `campaign.services.forecast.sirius.press`, `cdn.amplitude.com`, `eus.rubiconproject.com`, `img.lemde.fr`. Même ensemble dans les deux navigateurs.
- service-public : `jcmm.service-public.fr` et `try.abtasty.com` dans les deux navigateurs. `dcinfos-cache.abtasty.com` (appels `geoip` et `ua-parser`) n'apparaît que sous Chrome.
- ikea : `cdn.cookielaw.org`, `geolocation.onetrust.com`, `prod.cart.caas.selling.ingka.com`. Même ensemble dans les deux navigateurs.

## 2. Taux de couverture par rapport à Chrome headless

URL comparées sur origine + chemin (requête ignorée), sans `data:` ni `blob:`.

| Site | URL Chrome | URL Obscura | Communes | Part des URL Chrome vues par Obscura | Hôtes tiers Chrome vus par Obscura |
|---|---|---|---|---|---|
| lemonde.fr | 51 | 71 | 32 | 63 % | 4/4 |
| service-public | 86 | 293 | 40 | 47 % | 2/3 |
| ikea.com/fr | 424 | 231 | 176 | 42 % | 3/3 |
| **Total** | 561 | 595 | 248 | **44 %** | **9/10** |

Les écarts ne viennent pas d'un défaut de remontée des événements. Les deux navigateurs **chargent un ensemble différent de ressources** :
- **Obscura charge en trop** : des polices en `woff` **et** en `woff2` (Chrome n'en prend qu'une), 235 icônes SVG du DSFR sur service-public (Chrome en charge 23 autres, celles qui servent), des images que Chrome ne charge pas (chargement différé), et le script `nomodule` (`dsfr.nomodule.min.js`) qu'un navigateur moderne ignore.
- **Obscura ne remonte pas** `dsfr.module.min.js` (`<script type="module">`), ni 245 fichiers JS d'ikea (morceaux chargés par d'autres scripts), ni les appels `fetch` de `dcinfos-cache.abtasty.com`. Ces scripts ont-ils été chargés sans être signalés, ou pas chargés du tout ? **Non mesuré.**

## 3. Champs de `responseReceived` sous Obscura

- Clés présentes : `url`, `status`, `statusText` (toujours vide), `headers`, `mimeType`. Les en-têtes de réponse sont complets, tiers compris (31/31, 7/7, 8/8 réponses tierces avec en-têtes) : `strict-transport-security`, `content-security-policy`, `x-frame-options`, `set-cookie`, `server`, etc.
- **Absents** : `securityDetails` (ni protocole TLS, ni émetteur, ni validité), `securityState`, `protocol` (h2/h3), `remoteIPAddress`, `timing`. Les horodatages de `requestWillBeSent`, de `responseReceived` et de `loadingFinished` sont identiques pour 100 % des requêtes. Sous Chrome, par exemple : `TLS 1.3`, émetteur `GlobalSign Atlas R46 DV TLS CA 2026 Q4`, `validTo`, `subjectName`.
- **Octets** : sous Obscura, `encodedDataLength` vaut la taille **décompressée**, et l'en-tête `content-encoding` n'apparaît pas. HTML de lemonde.fr : 381 590 o sous Obscura, contre 67 598 o en gzip sous Chrome. CSS d'ikea : 228 659 o, contre 33 906 o en br. Pour les polices, non compressées, Obscura donne exactement `content-length`, Chrome environ 300 à 400 o de plus (les en-têtes). Obscura demande-t-il la compression sur le réseau ? **Non mesuré.**
- `initiator.type` vaut presque toujours `other` (294/294 sur service-public). Chrome distingue `parser`, `script` et `preflight`.
- Doublons : chaque événement arrive deux fois, avec le même `encodedDataLength`. Cela confirme la mémoire `finding/obscura-network-events`.

## 4. Redirections et erreurs

| Cas | Obscura | Chrome headless |
|---|---|---|
| Redirection de document (301 `service-public.fr` → `.gouv.fr`, 307 `lemonde.fr/` → `/en/`, `http://` → `https://`) | Invisible : un seul `requestWillBeSent`, avec l'URL **finale** et sans `redirectResponse` | Visible : `redirectResponse` avec le statut et l'URL d'origine |
| Redirection de sous-ressource (`http://www.lemonde.fr/robots.txt`) | Invisible : `responseReceived` 200 avec l'URL `http://` d'origine | Non testé sur cette page |
| 404 (document ou image) | Visible : `responseReceived` avec `status` 404 | Visible |
| 403 ou 400 anti-robot | Visible (403, 400) | Visible (mêmes statuts) |
| Document : DNS inexistant, certificat expiré, certificat auto-signé | Aucun événement `Network` ; `Page.navigate` répond une erreur CDP -32000 « error sending request », la même pour les trois causes | `loadingFailed` avec `ERR_NAME_NOT_RESOLVED` ou `ERR_CERT_DATE_INVALID` |
| Sous-ressource : DNS inexistant ou certificat expiré | **Aucun événement** : la requête disparaît | Non testé sur cette page |

Obscura refuse donc les certificats invalides, mais ne dit pas pourquoi. `http://service-public.gouv.fr/` (sans `www`) échoue aussi sous Obscura avec cette erreur. Le même essai n'a pas été fait sous Chrome : cause non établie.

## 5. Ce qui n'est pas mesuré

- La variance d'une exécution à l'autre (un seul passage par site), et l'effet de `--stealth`.
- La raison des scripts absents (modules, morceaux chargés par d'autres scripts) : chargés sans être signalés, ou pas chargés.
- La compression sur le réseau, et le nombre réel d'octets transférés sous Obscura.
- Les redirections et les échecs de sous-ressources sous Chrome sur la page locale.
- Une source TLS autre que le navigateur, par exemple une poignée de main TLS directe depuis Rust.

## 6. Conclusion pour le PRD (`docs/strategy/PRD-holo-compte-agences-esn.md`)

- **F-MES-1 (capture réseau)** : faisable sous Obscura pour l'URL, le type, le statut et les en-têtes de réponse, avec dédup par `requestId` (indispensable, tout arrive en double). Trois réserves : 1) les octets sont **décompressés** : il faut les étiqueter ainsi, ou les mesurer autrement si l'on veut le poids transféré ; 2) l'ensemble des ressources diffère de celui d'un vrai navigateur (42 à 63 % des URL Chrome vues ; somme des octets 2,8 à 4,3 fois celle de Chrome), donc pas de « poids de page » comparable à Lighthouse ; 3) les redirections et les échecs réseau sont invisibles. Le critère d'acceptation sur une fixture locale reste atteignable.
- **F-CAR-3 (détection de stack)** : les en-têtes de réponse (`server`, `x-powered-by`, CSP…) et les URL de premier niveau sont disponibles. Risque : les scripts chargés en module ou par d'autres scripts manquent (245 JS sur ikea), ce qui peut faire manquer des bibliothèques ou leurs versions. À compléter par les marqueurs HTML et DOM.
- **F-AUD-3 (sécurité passive)** : les **en-têtes** (HSTS, CSP, X-Frame-Options, X-Content-Type-Options, cookies `Secure` et `HttpOnly`) sont mesurables sous Obscura. Le **certificat** (protocole, émetteur, validité) **ne l'est pas** : `securityDetails` est absent dans 100 % des réponses, et un certificat invalide ne produit qu'une erreur de navigation sans cause. La règle du registre a sa preuve d'échec. Le contrôle du certificat demande une autre source : Chrome, ou une poignée de main TLS directe vers l'hôte principal, cette seconde voie n'étant pas mesurée ici. La compression (`content-encoding`) n'est pas contrôlable sous Obscura.
- **F-AUD-7 (traceurs avant consentement)** : les hôtes tiers sont vus dans 9 cas sur 10 par rapport à Chrome (amplitude, rubiconproject, abtasty, onetrust/cookielaw, sirius), avec `set-cookie` dans les réponses. Les en-têtes de requête étant vides, les cookies **envoyés** ne sont pas visibles. Des appels lancés par des scripts manquent (`dcinfos-cache.abtasty.com`). Sous Chrome, une requête de type `Ping` apparaît sur lemonde.fr, sans équivalent sous Obscura ; son domaine n’a pas été vérifié. Une sous-ressource en échec (DNS ou TLS) disparaît. L'inventaire Obscura est donc un **minimum**, pas un inventaire exhaustif, et doit être présenté comme tel.
