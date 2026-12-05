# Rapport de bug — rgaa-mcp 0.1.0 / obscura 0.2.4

**Date** : 2026-12-04
**Dépôt** : `jamon8888/Holo-RGAA`, `master` @ `333514b` (2026-12-04 13:54)
**Binaire testé** : `~/.local/bin/rgaa-mcp` (compilé le 2026-12-04 à 14:59, après `333514b`)
**Lancé par** : le plugin Claude Code `rgaa-accessibility` (stdio, `rgaa-mcp` sans argument)
**Environnement** : Linux 7.0.0-44, 12 CPU, `OBSCURA_WORKERS` non défini, pas de `license.toml` (niveau free)

---

## Résumé

| # | Gravité | Composant | Symptôme |
|---|---|---|---|
| 1 | 🔴 Bloquant | `rgaa-obscura` + `rgaa-mcp` | Après le premier `analyze`, tout `audit_url` échoue : `obscura worker budget exhausted (12 workers)` |
| 2 | 🔴 Majeur | `rgaa-mcp` (`LazyObscuraBridge`) | Si le pool obscura meurt, aucun outil navigateur ne remarche avant un redémarrage du serveur (`cdp_transport`) |
| 3 | 🟠 Majeur | `rgaa-mcp` (`main.rs`) | `audit_url` renvoie un `audit_id` que `get_audit_result` ne retrouve jamais (`null`) |
| 4 | 🟠 Majeur | `rgaa-obscura` (IGT clavier) | « No interactive elements found » après 50 Tab sur une page pleine de liens (ameli.fr) : le focus ne bouge pas sous Obscura (#29), et le résultat l'affirme à tort |
| 5 | 🟡 Mineur | `rgaa-mcp` (licence) | `source_map` refusé avec le message « `remediation` requires the professional tier » |
| 6 | 🟡 Mineur | `rgaa-mcp` (`tools/compte.rs`) | Configuration absente signalée comme `INVALID_INPUT` |

**Suivi produit** : ces constats forment le jalon **J-1 Assainissement** du [PRD Holo plateforme](../strategy/PRD-holo-plateforme.md) §7-8 :

| Ici | PRD | Exigence |
|---|---|---|
| Bug 1 | B1 | F-ASN-1 |
| Bug 2 | B2 | F-ASN-2 |
| Bug 3 | B3 | F-ASN-3 |
| Bug 4 | B4 | F-ASN-4 |
| Bugs 5 et 6 | B5, B6 | F-ASN-5 |
| Annexe B (clé Mistral) | B7 | F-ASN-6 |
| Double moteur (hors périmètre) | B8 | F-ASN-7 |
| prd-04 (`/audit`) | prd-04 | F-ASN-8 |
| — (issue #613, `compte_brief` et R9) | B9 | F-ASN-9 |
| — (issues #560, #557, #558, Mistral Large 4) | B10 | F-ASN-10 |
| — (issue #244 A3, pas de délai sur `audit_url`) | B11 | F-ASN-1 |

Fonctionnent correctement : `get_test_methodology`, `lint_static`, `list_analysis_plugins`, `run_analysis_plugin` (`contrast`, 221 preuves sur ameli.fr), `analyze` sur un serveur sain.

---

## Bug 1 — `audit_url` bloqué par le budget de workers après un `analyze`

### Reproduction
1. Démarrer un `rgaa-mcp` neuf (stdio).
2. `analyze { "url": "https://www.ameli.fr/" }` → OK (1,6 s).
3. `audit_url { "url": "https://www.ameli.fr/", "audit_type": "rapide", "config": { "max_pages": 2, "max_depth": 1 } }`

**Attendu** : un audit rapide de 2 pages.
**Obtenu** : `EXECUTION_FAILED: obscura worker budget exhausted (12 workers); retry after a running server stops`. Échec reproductible (3/3). Un `audit_url` lancé **avant** tout `analyze` démarre normalement.

### Cause racine
`rgaa-rs/crates/rgaa-obscura/src/lib.rs`

- **l. 298-308, `WorkerLease::acquire`** : le premier serveur reçoit **tout le reste du budget** (`budget.saturating_sub(*count)`), donc 12/12 sur une machine à 12 CPU. Le commentaire des l. 1187-1191 dit pourtant : « A server started while others run gets what is left of it ». Avec cette formule, il ne reste jamais rien.
- **l. 1192-1198** : le budget est global au processus (`static WORKERS_IN_USE`, l. 287). La saturation est refusée immédiatement (`StartFailure::Fatal`), sans attente.

`rgaa-rs/crates/rgaa-mcp/src/main.rs` l. 40-42 et `server.rs` l. 739-765
- `analyze`, `igt` et `run_analysis_plugin` partagent un `LazyObscuraBridge` démarré une fois et **jamais arrêté** tant que le serveur MCP vit. Son bail garde donc les 12 workers en permanence.

`rgaa-rs/crates/rgaa-orchestrator/src/pipeline.rs` l. 1032-1035 et 1153-1156
- `audit_url` (via `Orchestrator::run_crawl_and_audit`) crée **son propre** `ObscuraBridge::from_env()` et appelle `start_server()`. Il entre en concurrence pour le même budget, qui est déjà à 0.

Le test `worker_budget_rejects_startup_until_capacity_is_released` (l. 4087) valide ce refus, mais pas le cas d'un MCP qui tourne longtemps.

### Correctifs possibles (du plus simple au plus propre)
1. **Partager le pont** : faire passer le `LazyObscuraBridge` du MCP à l'orchestrateur (via `BrowserSession` / `ObscuraBridge::handle`, déjà évoqués dans `pipeline.rs` l. 951-958) au lieu d'en démarrer un second.
2. **Bail partiel** : `acquire` accorde `min(demande, restant)`, avec une demande par défaut de `budget / N` ou une valeur `OBSCURA_WORKERS_PER_SERVER`, au lieu de tout le reste.
3. **Attendre plutôt que refuser** : remplacer le `Mutex<usize>` par un `tokio::sync::Semaphore` avec délai d'attente, pour que `audit_url` patiente jusqu'à la libération des workers.
4. **Libérer après inactivité** : `LazyObscuraBridge` appelle `stop_server()` après X secondes sans requête.

### Contournement immédiat
- Lancer `audit_url` **avant** tout `analyze` dans une session MCP neuve, ou
- démarrer le serveur avec `OBSCURA_WORKERS=24` (le premier pont prendra alors les 24 : le contournement ne marche pas tant que le correctif 2 n'est pas appliqué), ou
- redémarrer le serveur MCP entre deux audits.

---

## Bug 2 — Pool obscura mort jamais redémarré

### Reproduction
1. Serveur rgaa-mcp sain, après un `analyze` (pool `obscura serve --port P --workers 12` actif).
2. Le processus `obscura serve` principal meurt (crash, OOM, ou `kill <pid>` pour reproduire).
3. `analyze { "url": "https://example.com/" }`

**Obtenu** : `CDP transport failed: Failed to get CDP version: error sending request for url (http://127.0.0.1:P/json/version)`, à chaque appel. Et `audit_url` renvoie toujours « budget exhausted ».

Observations complémentaires :
- Les 12 workers (`obscura serve --port …`) deviennent **orphelins** et sont rattachés à `systemd --user`. C'est attendu quand on tue le parent seul (`process_group(0)`, l. 1245-1246), mais rien ne les nettoie ensuite.
- Le processus `obscura` mort reste **zombie** (`[obscura] <defunct>`) : rgaa-mcp ne l'a jamais récupéré via `wait`.

### Cause racine
`rgaa-mcp/src/server.rs` l. 752-765, `LazyObscuraBridge::ensure_started`
- Le drapeau `started` passe à `true` une fois et n'est **jamais remis à `false`**. Aucun contrôle de vie n'est fait (`child_exit_status()` / sonde `/json/version`) avant de réutiliser le pont.
- Le bail (`worker_lease`) n'est rendu que par `stop_server()`, qui n'est jamais appelé dans ce cas. Le compteur reste donc à 12 indéfiniment, ce qui fige aussi le bug 1.

### Correctif proposé
Dans `ensure_started` (ou sur une erreur `ObscuraError` de transport) :
```rust
if self.started.load(Ordering::Acquire) {
    let mut guard = self.bridge.lock().await;
    if guard.child_exited()? {           // try_wait() sur server_process
        guard.stop_server().await;       // tue le groupe, rend le bail, récupère le zombie
        self.started.store(false, Ordering::Release);
    } else {
        return Ok(());
    }
}
```
Puis redémarrer une fois et réessayer la capture.

---

## Bug 3 — `get_audit_result` renvoie toujours `null`

### Reproduction
1. `audit_url { "url": "https://www.service-public.gouv.fr/" }` → `{"audit_id": "11297d62-14d4-4ba9-8729-25e4d63cff9d", …}`
2. `get_audit_result { "audit_id": "11297d62-…" }` → `null`

> **Limite déjà connue** : `docs/rgaa-plugin-install.md` (« Known limit (measured 2026-11-30) ») la documente et renvoie vers `rgaa-cli audit analyze --urls-file pages.txt --format json` pour obtenir la grille complète. Ce rapport demande qu'elle soit **corrigée**, pas seulement documentée : l'outil renvoie un identifiant inutilisable et sa description promet le contraire.

**Historique** : `NoOpStorageService` a été introduit dès l'arrivée de `audit_url` / `get_audit_result` (`9b0b400`, 2026-08-30). Le stockage local SQLite et le trousseau sont arrivés plus tard, avec le TUI seulement (`016c37b`, #20, 2026-09-02 ; droits durcis dans `93b2f45`). Aucune ADR ne justifie que le MCP, le CLI et le TUI ne partagent pas ce stockage.

### Cause racine
`rgaa-mcp/src/main.rs` l. 48 : le binaire stdio branche `Arc::new(NoOpStorageService)`. Aucun audit n'est enregistré, mais `audit_url` renvoie un identifiant et la description de `get_audit_result` promet de le retrouver. `~/.rgaa/audits.db` existe, avec une table `audits`, mais reste vide.

### Correctif proposé
- Brancher un stockage local (SQLite `~/.rgaa/audits.db`, dont le schéma existe déjà), ou au minimum un stockage en mémoire pour la durée du processus.
- À défaut, faire renvoyer à `get_audit_result` une erreur explicite (« storage disabled in stdio server ») plutôt que `null`, qu'on lit comme « audit introuvable ».

Conséquence : `verify_fix`, qui attend un `reference_audit` « exactly as `audit_url` / `get_audit_result` emit one », n'a pas de source utilisable depuis le MCP stdio.

---

## Bug 4 — IGT clavier : « No interactive elements found » (faux négatif probable)

### Reproduction
`analyze { "url": "https://www.ameli.fr/", "config": { "igt_tools": ["keyboard"] } }`

**Obtenu** :
```json
"igt": {"keyboard": {"status": "incomplete", "terminated_reason": "timeout", "igt_elements": [],
  "issues": [{"rule": "keyboard-observation-budget-reached"}, {"rule": "no-interactive-elements"}]}}
```
La page contient pourtant un lien d'évitement, la navigation, le bandeau cookies, etc.

### Cause (corrigée le 2026-12-04 après lecture de l'issue #29) — `rgaa-obscura/src/lib.rs` l. 3469-3604
1. ~~Le Tab sans `windowsVirtualKeyCode` ne déplace pas le focus.~~ **Hypothèse réfutée par #29** : sous Obscura 0.2.0 et 0.2.2 en headless, **ni le Tab nu, ni le Tab avec `code` et `vkey`** ne déplacent `document.activeElement`. Ajouter le code de touche ne corrigera donc rien. C'est une **limite d'Obscura**, déjà connue.
2. **Le moteur lit `null` comme une valeur, et conclut à tort.** Quand `activeElement` vaut `body`, le script renvoie `null`. CDP répond `{"result":{"type":"object","subtype":"null","value":null}}`, et `result_val.get("value")?` (l. 3492-3494) donne `Some(Value::Null)`, pas `None`. Conséquences :
   - `focused.is_none()` (l. 3518) reste faux, donc la fin de cycle n'est jamais détectée ;
   - `tag` est vide, donc rien n'est enregistré ;
   - la boucle fait 50 tours puis émet `keyboard-observation-budget-reached` et `no-interactive-elements`.

   **Le vrai défaut est donc de présentation** : le résultat affirme qu'il n'y a « aucun élément interactif », alors que le test n'a pas pu s'exécuter.

### Correctif proposé
- Si le focus n'a pas bougé après le premier Tab (ou après N Tabs), renvoyer `status: "not_executable"`, avec la raison `focus did not move under Obscura (see #29)`. Ne jamais renvoyer `no-interactive-elements` dans ce cas.
- Traiter `Value::Null` comme `None` : `.filter(|v| !v.is_null())`.
- Pour un vrai test clavier : le harnais de #29, ou un Chrome admis par la règle du registre (preuve d'échec sous Obscura).
- Test : page fixe à 3 liens. On attend 3 éléments si le focus bouge, `not_executable` sinon.

---

## Bug 5 — Message de licence trompeur pour `source_map`

`source_map` (une simple recherche de chaînes en lecture seule) répond : `` `remediation` requires the professional tier (current tier: free) ``.
- Si le blocage est voulu, le message devrait nommer `source_map`, ou la documentation dire que `source_map` fait partie de la fonctionnalité « remediation ».
- La description de l'outil ne mentionne aucune restriction de niveau.

## Bug 6 — Comptes : erreur de configuration présentée comme une erreur de saisie

`compte_list { "limit": 5 }` → `INVALID_INPUT: Compte instance is not configured`
(`rgaa-mcp/src/tools/compte.rs` l. 134-137, 230-232 : `RGAA_COMPTE_BASE_URL` / `RGAA_COMPTE_API_KEY` absents).
- Le code d'erreur devrait être `unsupported` / configuration, pas `INVALID_INPUT`, car l'appel est valide.
- Le message devrait nommer les deux variables attendues.

---

## Hors périmètre rgaa-mcp (constaté pendant le diagnostic)

- `www.service-public.gouv.fr` et `www.service-public.fr` coupent la connexion TCP depuis cette machine (`curl: (56) Recv failure: Connection reset by peer`). Plusieurs autres sites `.gouv.fr` répondent 403. C'est un filtrage côté serveur, pas un bug rgaa-mcp. En revanche, l'erreur renvoyée par `analyze` (`Network error … error sending request`) pourrait le signaler plus clairement.
- **Double moteur entre plugins** : `rgaa-rs/plugins/rgaa-compte/.mcp.json` déclare lui aussi un serveur `rgaa-mcp`, comme `rgaa-consultant/.mcp.json`. Avec les deux plugins installés, Claude Code lance deux processus `rgaa-mcp`, chacun avec son propre budget de 12 navigateurs. C'est contraire à l'ADR 0005 (« un seul moteur MCP »).
- 9 processus `rgaa-mcp` tournaient en même temps, chacun rattaché à une session Codex, Claude ou Claude Desktop encore active. Comme le budget de workers est **par processus**, plusieurs serveurs peuvent lancer chacun 12 workers sur une machine à 12 CPU (au total N × 12 navigateurs). À garder en tête pour la mémoire.
- ⚠️ Un constat d'un premier diagnostic était **faux** : je pensais que le serveur du plugin tournait sans LLM parce que `/proc/<pid>/environ` ne contenait pas les variables `RGAA_LLM_*`. En réalité, `main.rs` l. 19-21 charge `~/.config/rgaa/.env` (un lien vers `llm.env`) via `dotenvy`, qui accepte le préfixe `export`. Ces variables, chargées en cours d'exécution, n'apparaissent pas dans `/proc/environ`.

---

## Boîte à outils de débogage

### 1. Voir ce que fait obscura
```bash
OBSCURA_VERBOSE=1 RUST_LOG=rgaa_obscura=debug,rgaa_mcp=debug rgaa-mcp 2> /tmp/rgaa-mcp.log
```
`OBSCURA_VERBOSE=1` retire `--quiet` et affiche stdout/stderr d'obscura (l. 1201-1239). Les journaux `tracing` vont sur stderr.

Dans Claude Code, la même chose s'obtient avec des variables `env` dans la déclaration du serveur MCP. Le plus simple est un petit script qui exporte ces variables puis lance `exec rgaa-mcp "$@" 2>>~/.cache/rgaa-mcp.log`.

### 2. Piloter le serveur MCP sans Claude
```bash
npx @modelcontextprotocol/inspector rgaa-mcp
```
Cela permet de rejouer exactement les séquences ci-dessus (`analyze`, puis `audit_url`) et de lire les erreurs brutes.

Ou en JSON-RPC direct (**vérifié le 2026-12-04**, reproduit le bug 1 en une commande) :
```bash
( printf '%s\n' \
 '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"dbg","version":"0"}}}' \
 '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
 '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"analyze","arguments":{"url":"https://example.com/"}}}'; \
  sleep 8; printf '%s\n' \
 '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"audit_url","arguments":{"url":"https://example.com/","audit_type":"rapide","config":{"max_pages":1}}}}'; \
  sleep 15 ) | timeout 40 rgaa-mcp 2>/dev/null
```
Résultat obtenu : `id:2` renvoie des findings, et `id:3` renvoie `{"code":-32603,"message":"EXECUTION_FAILED: obscura worker budget exhausted (12 workers); retry after a running server stops"}`.
Les `sleep` sont nécessaires : sans eux, les deux appels partent en même temps et l'ordre n'est plus garanti. À la sortie de `rgaa-mcp`, tous les processus obscura sont bien arrêtés : le nettoyage en fin de processus fonctionne.

### 3. Observer les processus et le budget
```bash
pgrep -a -f 'obscura serve'
```
```bash
ps -o pid,ppid,etime,stat,args -p $(pgrep -d, -f 'obscura serve')
```
- `stat` = `Z` : zombie non récupéré (bug 2).
- `ppid` = PID de `systemd --user` : workers orphelins.
- Le nombre de workers vu dans `--workers N` correspond au bail accordé.

### 4. Tests ciblés
```bash
cd rgaa-rs && cargo test -p rgaa-obscura worker_budget -- --nocapture
```
À ajouter :
- **Bug 1** : deux `ObscuraBridge` avec le même budget de 12. Le second doit démarrer (bail partiel) ou attendre, et non être refusé.
- **Bug 2** : démarrer le pont, tuer le processus enfant, appeler `ensure_started`. Le pont doit redémarrer et rendre l'ancien bail.
- **Bug 4** : page HTML locale avec 3 `<a href>`. L'IGT clavier doit relever 3 éléments et `completed_cycle == true`.

### 5. Isoler le CDP d'obscura
```bash
obscura serve --port 9333 --workers 1
```
```bash
curl -s http://127.0.0.1:9333/json/version
```
Puis, avec `websocat` ou un petit script, envoyer `Input.dispatchKeyEvent` et comparer `document.activeElement`. D'après #29, le focus ne bouge pas sous Obscura 0.2.x : refaire ce test sur chaque nouvelle version d'Obscura, pour savoir quand la limite est levée.

### 6. Variables utiles
| Variable | Effet |
|---|---|
| `OBSCURA_WORKERS` | Budget de workers du processus (par défaut : nombre de CPU) |
| `OBSCURA_VERBOSE=1` | Affiche les sorties d'obscura |
| `OBSCURA_V8_FLAGS` | Options V8, par exemple `--max-old-space-size=4096` |
| `RGAA_OBSCURA_BIN` | Chemin du binaire obscura (doit afficher exactement `obscura 0.2.4`) |
| `RGAA_LICENSE_KEY` | Remplace `license.toml` (niveau pro) |
| `RGAA_COMPTE_BASE_URL`, `RGAA_COMPTE_API_KEY` | Active les outils `compte_*` |
| `RUST_LOG` | Niveau de journalisation `tracing` |
| `RGAA_MCP_TOKEN`, `RGAA_CORS_ORIGINS` | Jeton d'accès et origines CORS autorisées de `rgaa-mcp-http` |
| `DATABASE_URL`, `LISTEN_ADDR`, `RGAA_BOOTSTRAP_SECRET` | Base Postgres, adresse d'écoute et secret d'amorçage de `rgaa-api` |

---

## Annexe A — Banc de test local complet : MCP HTTP + rgaa-api + PostgreSQL

### A.1 Ce qui tourne déjà sur cette machine (constaté le 2026-12-04)

| Élément | État | Détail |
|---|---|---|
| `rgaa-mcp-http` | ✅ actif | Service systemd utilisateur `rgaa-mcp-http.service` → `~/.local/bin/rgaa-mcp-http-ext` → `127.0.0.1:3917`. `/health` répond `{"status":"ok","version":"0.1.0"}`. `tools/list` donne 18 outils avec le jeton, **401** sans. |
| Proxy HTTPS | ✅ actif | `rgaa-mcp-https.service` : `https://localhost:3918` → `:3917`, certificat signé par l'AC locale `~/.config/rgaa/tls/ca.crt`. `/health` répond OK. |
| `rgaa-api` | ❌ arrêté | Le binaire existe (`~/.local/bin/rgaa-api`), mais aucun processus. Le port 3000 (port par défaut) est **pris par une autre application**. |
| PostgreSQL rgaa | ❌ absent | Le `5432` de la machine appartient au conteneur `ia-starter_postgres_1` (autre projet). Le `docker-compose.yml` du dépôt (`127.0.0.1:5432`) **entrerait en conflit**. |

Architecture actuelle : les deux serveurs MCP (stdio et HTTP) sont branchés sur `NoOpStorageService` (`rgaa-mcp/src/main.rs:48`, `rgaa-mcp-http/src/lib.rs:740`). **Aucun audit lancé via MCP n'arrive en base.** Le seul lien entre le MCP et l'API passe par les outils `compte_*` (`RGAA_COMPTE_BASE_URL`, en-tête `Authorization: Bearer`).

### A.2 Procédure (ports choisis pour éviter les conflits : Postgres 55440, API 3100)

> Procédure tirée de la lecture du code (`rgaa-api/src/main.rs`, `routes.rs`, `lib.rs`) ; elle n'a pas encore été exécutée de bout en bout.

**1. PostgreSQL dédié**
```bash
docker run -d --name rgaa-postgres -e POSTGRES_DB=rgaa -e POSTGRES_USER=postgres -e POSTGRES_PASSWORD=postgres -p 127.0.0.1:55440:5432 -v rgaa_pg:/var/lib/postgresql/data postgres:16-alpine
```
Le schéma (13 migrations `rgaa-storage/migrations`) est appliqué par `rgaa-api` à son démarrage : aucun script d'initialisation n'est nécessaire.

**2. rgaa-api**
```bash
umask 077; openssl rand -hex 24 > ~/.config/rgaa/bootstrap.secret
```
```bash
set -a; . ~/.config/rgaa/llm.env; set +a; DATABASE_URL=postgres://postgres:postgres@127.0.0.1:55440/rgaa LISTEN_ADDR=127.0.0.1:3100 RGAA_BOOTSTRAP_SECRET="$(cat ~/.config/rgaa/bootstrap.secret)" RUST_LOG=rgaa_api=debug ~/.local/bin/rgaa-api
```
Contrôle : `curl -s http://127.0.0.1:3100/health`

**3. Amorçage : organisation et clés API**

Le secret d'amorçage n'est accepté (portée `admin:*`) **que tant qu'aucune clé admin n'a été émise** (`bootstrap_allowed`, `routes.rs`). La première clé émise doit donc être une clé admin.
```bash
B=$(cat ~/.config/rgaa/bootstrap.secret); ORG=$(curl -s -X POST http://127.0.0.1:3100/v1/admin/organizations -H "Authorization: Bearer $B" -H 'content-type: application/json' -d '{"name":"Agence test","plan":"free"}' | jq -r .id); echo "$ORG"
```
```bash
umask 077; curl -s -X POST "http://127.0.0.1:3100/v1/admin/organizations/$ORG/keys" -H "Authorization: Bearer $B" -H 'content-type: application/json' -d '{"name":"admin-local","scopes":["admin:*"]}' | jq -r .key > ~/.config/rgaa/admin.key
```
```bash
A=$(cat ~/.config/rgaa/admin.key); umask 077; curl -s -X POST "http://127.0.0.1:3100/v1/admin/organizations/$ORG/keys" -H "Authorization: Bearer $A" -H 'content-type: application/json' -d '{"name":"mcp-local","scopes":["compte:write","audit:write"]}' | jq -r .key > ~/.config/rgaa/mcp-api.key
```
La clé en clair n'est renvoyée **qu'une fois** (`IssuedKeyResponse.key`). La base ne stocke que son empreinte.

**4. Brancher le MCP sur l'API** (dans un fichier séparé, droits 600)
```bash
umask 077; printf 'RGAA_COMPTE_BASE_URL=http://127.0.0.1:3100\nRGAA_COMPTE_API_KEY=%s\n' "$(cat ~/.config/rgaa/mcp-api.key)" > ~/.config/rgaa/compte.env
```
- **MCP HTTP** (systemd) : ajouter `[ -r "$HOME/.config/rgaa/compte.env" ] && set -a && . "$HOME/.config/rgaa/compte.env" && set +a` dans `~/.local/bin/rgaa-mcp-http-ext`, puis `systemctl --user restart rgaa-mcp-http`.
- **MCP stdio (plugin)** : `rgaa-mcp` ne charge **qu'un seul** fichier, `~/.config/rgaa/.env` (`main.rs` l. 19-21), aujourd'hui un lien vers `llm.env`. Il faut soit ajouter les deux lignes à `llm.env`, soit faire de `.env` un vrai fichier qui regroupe les deux. ⚠️ `dotenvy` ne suit pas les inclusions.

**5. Tests de fumée**
```bash
T=$(cat ~/.config/rgaa/mcp-http.token); curl -s -X POST http://127.0.0.1:3917/mcp -H "Authorization: Bearer $T" -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"compte_list","arguments":{"limit":5}}}'
```
Attendu : une liste vide, et non plus « Compte instance is not configured ».
```bash
K=$(cat ~/.config/rgaa/mcp-api.key); curl -s -X POST http://127.0.0.1:3100/audit -H "Authorization: Bearer $K" -H 'content-type: application/json' -d '{"url":"https://www.ameli.fr/","audit_type":"rapide"}'
```
Cet appel **passe par l'API**, donc l'audit est enregistré dans Postgres (`audits`, `findings`, `checkpoints`). Note : `/audit` est une route historique ; les nouveaux appelants doivent utiliser `POST /v1/audit-bundles` ou `POST /v1/batches`.
```bash
docker exec rgaa-postgres psql -U postgres -d rgaa -c "select id, url, taux_global, etat_conformite from audits order by created_at desc limit 5;"
```

### A.3 Ce que ce banc permet de vérifier
- Bugs 1 et 2 : l'API utilise le même orchestrateur, donc les mêmes ponts obscura. Lancer `/audit` puis `/v1/batches` en parallèle montre si le budget de workers bloque aussi côté API (`RGAA_API_MAX_CONCURRENT_AUDITS`, `RGAA_BATCH_MAX_CONCURRENT_BATCHES`).
- Bug 3 : il est confirmé, puisque seul le chemin API remplit `audits`. Le MCP n'y écrit jamais.
- Bug 6 : la configuration `compte.env` fait fonctionner les outils `compte_*`.

---

## Annexe B — Stockage de la clé API Mistral (constat du 2026-12-04, aucune valeur reproduite ici)

### B.1 Configuration
| Variable | Valeur |
|---|---|
| `RGAA_LLM_PROVIDER` | `mistral` (URL de base résolue : `https://api.mistral.ai/v1`, `rgaa-core/src/provider.rs`) |
| `RGAA_LLM_MODEL` / `RGAA_LLM_MODEL_REASONING` | `mistral-large-4` |
| `RGAA_LLM_MODEL_TACTICAL` | `zai-glm-5-3-flash` |
| `RGAA_STT_MODEL` | `voxtral-mini-transcribe-3` |
| `RGAA_LLM_TIMEOUT_SECS` / `RGAA_LLM_MAX_TOKENS` / `RGAA_LLM_REASONING_EFFORT` | `240` / `8192` / `medium` |

✅ Vérifié via `GET https://api.mistral.ai/v1/models` : la clé est valide et les **trois modèles sont disponibles** sur le compte (63 modèles au total).

### B.2 Où vit la clé
| Emplacement | Format | Protection | Lu par |
|---|---|---|---|
| `~/.config/rgaa/llm.env` | Texte clair, `export RGAA_LLM_API_KEY=…` | Fichier `600`, dossier `700` | Source principale |
| `~/.config/rgaa/.env` → `llm.env` | Lien symbolique | Celle de la cible | `rgaa-mcp` (stdio, donc le plugin) via `dotenvy`, au démarrage |
| `~/.local/bin/rgaa-mcp-http-ext`, `rgaa-mcp-mistral` | `. llm.env` (sourcé) | — | `rgaa-mcp-http` (service systemd), ancien serveur `rgaa-mcp-mistral` |
| Environnement des processus | Variable d'environnement | Lisible dans `/proc/<pid>/environ` par le même utilisateur | `rgaa-mcp-http` (constaté : `RGAA_LLM_API_KEY` présent) |
| `~/.config/rgaa/llm.env.bak`, `llm.env.bak-large4` | **Copies identiques** en clair | `600` | Personne : restes de sauvegarde |

Le TUI (`rgaa-tui/src/keyring.rs`) sait ranger **sa** clé dans le trousseau système (`keyring::Entry`), mais **ni `rgaa-mcp` ni `rgaa-mcp-http` ne lisent le trousseau**.

### B.3 ⚠️ Copies non prévues de la clé (même valeur, détectée par comparaison exacte)
- `~/.config/orca/ai-vault/session-parse-cache.v10.sqlite` : cache d'analyse des sessions d'Orca.
- `~/.claude/file-history/…` : instantané d'un fichier modifié pendant une session Claude Code.
- Un transcript de session Claude Code sous `~/.claude/projects/`.

Ces copies sont en clair, hors du dossier `700`, et sortent du cycle de vie du fichier de configuration.

### B.4 Recommandations
1. **Faire tourner la clé** dans la console Mistral (elle existe en clair dans des caches d'outils), puis mettre à jour `llm.env` seulement.
2. Supprimer `llm.env.bak` et `llm.env.bak-large4`, et purger ou faire tourner les caches cités en B.3.
3. Côté produit :
   - charger la clé depuis le trousseau, comme le TUI, ou par `systemd LoadCredential=` pour le service HTTP, plutôt qu'en variable d'environnement ;
   - permettre à `rgaa-mcp` de charger **plusieurs** fichiers (`llm.env`, `compte.env`), au lieu d'un seul `.env` ;
   - documenter dans `installation.md` où la clé est lue par chaque binaire.
