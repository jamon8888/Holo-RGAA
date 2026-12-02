# Paquet d'installation pour client agent desktop : serveur MCP local et plugin

Recherche du 2026-12-02. Ticket : `tickets/hc-03-research-paquet-client-desktop.md`. Exigence servie : F-DIST-3 du PRD `docs/strategy/PRD-holo-compte-agences-esn.md` (« installation < 10 min sur poste vierge ; format choisi en hc-03 »).

## Limite de méthode

- Sources : documentation officielle d'Anthropic (code.claude.com, claude.com/docs, support.claude.com), spécification et dépôt MCPB (github.com/modelcontextprotocol), modelcontextprotocol.io, documentation OpenAI (developers.openai.com, learn.chatgpt.com) et dépôt github.com/openai/codex. Aucun blog. Toutes les pages ont été lues le **2026-12-02**. Sauf mention contraire, « (doc lue le 2026-12-02) » vaut pour chaque fait externe ; quand la page porte sa propre date, elle est indiquée.
- Lecture faite par un outil qui résume les pages : les citations sont fidèles au résumé, pas toujours au mot près. Les points marqués **[à vérifier]** n'ont pas été confirmés par une seconde lecture.
- Rien n'a été installé ni chronométré : le critère « < 10 min » n'est **pas mesuré**.
- Tailles d'artefacts relevées le 2026-12-02 via `gh api` sur les releases publiques (obscura v0.2.4 et `latest` de ce dépôt).

## 1. Ce que le dépôt fait déjà (état au 2026-12-02, après PR #556 fusionnée le 2026-12-01)

| Élément | Contenu | Fichier |
|---|---|---|
| Installeur unique | `curl … install.sh \| bash` : télécharge `rgaa-rs-<tag>-<cible>.tar.gz` (Linux x86_64, macOS x86_64/arm64), installe Obscura 0.2.4 avec **empreinte SHA-256 épinglée** et contrôle de version, puis configure Claude Code, Claude Desktop et Codex ; `--build` compile depuis les sources ; `--uninstall` défait tout | `install.sh` |
| Claude Code | `claude plugin marketplace add jamon8888/Holo-RGAA` puis `claude plugin install rgaa-accessibility@holo-rgaa --scope user` ; repli `claude mcp add --scope user` avec `RGAA_OBSCURA_BIN` | `install.sh`, `.claude-plugin/marketplace.json` |
| Plugins Claude | `rgaa-accessibility` (dossier `rgaa-consultant` : skills, agents, commandes, hooks ; `.mcp.json` lance `rgaa-mcp` depuis le PATH, **sans `env` ni `userConfig`**) et `acces-accessibility` (`userConfig` `llm_api_key` et `license_key` marqués `sensitive`, `obscura_bin`, transmis en `env` via `${user_config.*}`) | `rgaa-rs/plugins/*/.claude-plugin/plugin.json`, `.mcp.json` |
| Claude Desktop | fusionne une entrée `rgaa-mcp` (chemin absolu + `RGAA_OBSCURA_BIN`) dans `claude_desktop_config.json`, copie `.bak-rgaa` avant | `install.sh` (`install_claude_desktop`) |
| Clé BYOK | `~/.config/rgaa/.env` (0600) créé depuis `.env.example`, lu par `rgaa-mcp` sans écraser l'environnement ; la licence va dans `~/.config/rgaa/license.toml` ou `RGAA_LICENSE_KEY` | `install.sh`, `docs/rgaa-plugin-install.md` |
| Codex | marketplace locale copiée dans `~/.local/share/holo-rgaa-codex`, `.mcp.json` réécrit avec chemin absolu et `RGAA_OBSCURA_BIN`, enregistrement dans `~/.codex/config.toml` | `install.sh`, `.agents/plugins/marketplace.json`, `rgaa-rs/plugins/rgaa-codex/` |
| Release | archives par cible + fichiers `.sha256` ; cible Windows `x86_64-pc-windows-msvc` construite (zip) ; **aucune signature de code** (pas de `codesign`, notarisation, `signtool` ni signature MCPB) ; seul le paquet npm de types est publié avec `--provenance` | `.github/workflows/release.yml` |

Lacunes constatées dans le code :

1. **Windows** : `install.sh` meurt hors Linux/Darwin (`detect_platform`), alors que la release produit un zip Windows et qu'Obscura publie `obscura-x86_64-windows.zip`. Aucun chemin d'installation Windows n'existe.
2. **Linux arm64** : pas de binaire `rgaa-mcp` précompilé (commentaire de `platform_to_target`), donc `--build` obligatoire (Rust + compilation LTO : incompatible avec « < 10 min »).
3. **Intégrité** : l'archive `rgaa-rs` téléchargée n'est **pas** comparée à son `.sha256` (seul Obscura l'est).
4. **Clé dans Desktop** : l'entrée `claude_desktop_config.json` ne porte pas la clé ; elle dépend du `.env` en clair (0600) que l'utilisateur doit éditer à la main.
5. **Plugin principal sans configuration** : `rgaa-accessibility` (celui qu'installe `install.sh`) n'a pas de `userConfig` ; seul `acces-accessibility` en a.
6. La PR #556 déclare elle-même non vérifiés « a real Claude Desktop restart picking up the server; Windows paths ».

## 2. Formats disponibles fin 2026, par client

### 2.1 Claude Code (CLI, extensions IDE, onglet Code de l'app desktop)

- **Format** : plugin (dossier avec `.claude-plugin/plugin.json`) distribué par une **marketplace** (`.claude-plugin/marketplace.json`). Une commande : `claude plugin marketplace add <owner/repo>` puis `claude plugin install <plugin>@<marketplace>`. Sources de plugin : chemin relatif, `github`, `url`, `git-subdir`, `npm`, `archive` (zip HTTPS), `command`.
- **Serveur MCP** : `.mcp.json` du plugin (stdio, `${CLAUDE_PLUGIN_ROOT}` et `${CLAUDE_PLUGIN_DATA}` substitués dans `command`, `args` et `env`). Depuis **v2.1.324**, `mcpServers` accepte aussi un **bundle `.mcpb`/`.dxt`**, en chemin interne ou en URL `https://` ; il est extrait dans `~/.claude/plugins/mcpb/`. Un plugin de portée projet (dépôt) **ignore** les bundles `.mcpb`.
- **Signature** : aucune signature de plugin ni de marketplace documentée. Intégrité possible par épinglage : `sha` (commit de 40 caractères) sur les sources git, `sha256` sur une source `archive` (« Claude Code refuses a download that doesn't match »), `ref` à SHA complet sur la marketplace (v2.1.324+). Le binaire Claude Code lui-même est signé (manifeste GPG, signature Apple notarisée, Authenticode).
- **Mise à jour** : la version calculée vient d'abord de `version` dans `plugin.json` (« keeps every user on the cached copy until its author changes the string »), sinon de la marketplace, sinon du SHA de commit. Auto-update **désactivé par défaut pour les marketplaces tierces** (« off for every other marketplace ») ; activable par l'utilisateur (`/plugin` → Marketplaces) ou par `autoUpdate` dans `extraKnownMarketplaces`. Sinon `claude plugin update`.
- **Clé BYOK** : `userConfig` avec `"sensitive": true` → saisie masquée, stockée dans « the platform's secure credential store », injectée par `${user_config.KEY}` dans l'`env` du serveur MCP. `claude plugin install` en ligne de commande **ne demande rien** : passer `--config KEY=VALUE` ou `claude plugin configure --values-stdin`, ou laisser la boîte de dialogue `/plugin` le faire en session.
- **Binaire externe (Obscura)** : trois voies documentées. (a) Binaire déjà sur le PATH ou chemin absolu (l'existant). (b) Dossier `bin/` du plugin : mis sur le PATH **de l'outil Bash seulement**, et un plugin avec `bin/` est **refusé** par claude.ai et Cowork. (c) Hook `SessionStart` qui installe dans `${CLAUDE_PLUGIN_DATA}` (modèle documenté pour `node_modules`). Le cas d'un bundle `.mcpb` qui embarque Obscura (§2.2) s'applique aussi via `mcpServers`.
- **Plateformes** : macOS 13+, Windows 10 1809+ (natif ou WSL), Ubuntu 20.04+, Debian 10+, Alpine 3.19+ (doc setup). Sur Windows, les chemins substitués utilisent des `/`.

Sources : manifest reference, marketplace reference, loading reference, components, setup (code.claude.com, lues le 2026-12-02).

### 2.2 Claude Desktop : extension de bureau `.mcpb` (ex-DXT)

- **Format** : `.mcpb` = zip contenant un serveur MCP stdio + `manifest.json` (spécification `modelcontextprotocol/mcpb`, « Current version: 0.3 », la même page montre `0.4` pour le type `uv` ; MANIFEST.md « Last updated: 2025-12-02 »). Types de serveur : `node`, `python`, `uv`, **`binary`** (« Pre-compiled executable with all dependencies included »). Installation : double-clic, glisser-déposer, ou Réglages → Extensions → Advanced settings → « Install Extension… ». Outillage : `npm install -g @anthropic-ai/mcpb`, `mcpb init`, `mcpb pack`.
- **Signature** : `mcpb sign` (certificat X.509 PEM, usage « Code Signing », `--self-signed` pour le développement), signature PKCS#7 détachée ajoutée en fin de zip ; `mcpb verify`, `mcpb info`, `mcpb unsign`. Côté Desktop, la clé d'appareil `isDesktopExtensionSignatureRequired=true` (ou le réglage « Require signed extensions ») bloque toute extension non signée : « This extension isn't signed. Ask your administrator… ». Sans cette clé, sur un poste connecté à claude.ai, « unsigned extensions are allowed ».
- **Mise à jour** : extension privée = **réinstallation manuelle** du nouveau `.mcpb` (« Privately distributed extensions require users to install updated .mcpb files manually », support.claude.com, article daté du 2026-10-23). Pour les offres Team/Enterprise : l'administrateur téléverse le `.mcpb` (Organization settings → Connectors) puis « Upload new version » ; Desktop propose la mise à jour au membre à l'ouverture suivante. Les listes publiques d'extensions dans l'annuaire sont **dépréciées** : « the directory no longer accepts MCPB submissions », il faut passer par un plugin.
- **Clé BYOK** : `user_config` dans `manifest.json` → formulaire généré par Desktop ; `sensitive: true` = chiffré dans le stockage sécurisé de l'OS : « Keychain on macOS, Credential Manager on Windows », trousseau de la distribution sous Linux (support.claude.com, 2026-10-23). Transmis par `${user_config.KEY}` dans `mcp_config.env`.
- **Binaire externe (Obscura)** : se met dans `server/` du bundle et se référence par `${__dirname}` (« replaced with the absolute path to the extension's directory ») dans `env`, par ex. `RGAA_OBSCURA_BIN=${__dirname}/server/obscura`. `platform_overrides` (`win32`, `darwin`, `linux`) permet de changer `command`, `args`, `env` par OS dans un seul bundle. Aucune limite de taille de bundle n'est documentée pour l'installation directe **[à vérifier]**.
- **Plateformes** : la page « Build a desktop extension with MCPB » dit « Claude Desktop runs on macOS (`darwin`) and Windows (`win32`) » ; mais une version **Linux bêta** de Claude Desktop existe (Ubuntu 22.04+ / Debian 12+, x86_64 et arm64, paquet apt signé, avec Chat, Cowork et Claude Code), et modelcontextprotocol.io donne le chemin `~/.config/Claude/claude_desktop_config.json`. Le support des `.mcpb` sous Linux n'est **pas documenté explicitement [à vérifier]**.
- **Alternative sans paquet** : `claude_desktop_config.json` (chemins macOS / Windows / Linux sur modelcontextprotocol.io), `command` absolu + `env`, redémarrage obligatoire. Pas de signature, pas de mise à jour, clé en clair dans le fichier ou dans un `.env`. C'est ce que fait `install.sh` aujourd'hui.

Sources : claude.com/docs/connectors/building/mcpb, claude.com/docs/connectors/custom/desktop-extensions-admin, support.claude.com article 10949351 (2026-10-23), github.com/modelcontextprotocol/mcpb (README, MANIFEST.md, CLI.md), modelcontextprotocol.io/docs/develop/connect-local-servers, code.claude.com/docs/en/desktop-linux.

### 2.3 Claude Desktop : plugins dans Chat et Cowork

Tableau « Compare component support by app » (claude.com/docs/plugins/platform-support, lu le 2026-12-02) :

| Composant | Chat (web/desktop) | Cowork (desktop) | Claude Code |
|---|---|---|---|
| Skills, commandes | chargés | chargés | chargés |
| Agents, hooks | ignorés (sauf « unified Claude experience ») | chargés | chargés |
| Serveur MCP **local** (y compris `.mcpb`) | **ignoré** | chargé si la session Cowork tourne sur l'ordinateur | chargé |
| MCP utilisant `${user_config.*}` | ignoré si l'URL le contient | **ignoré si l'option n'a pas de `default`** (Cowork ne demande pas) | chargé, demande la valeur |
| `bin/` à la racine | **installation refusée** | **installation refusée** | chargé |

Installation côté Chat/Cowork : Customize → Plugins (marketplace GitHub/GitLab/Bitbucket, ou « Upload plugin » d'un zip, **200 Mo et 5 000 fichiers max** par plugin). Un plugin installé sur le compte arrive aussi dans Claude Code en `@synced`. Pas de signature documentée.

Conséquence : dans la conversation Chat de Claude Desktop, **seule une extension `.mcpb` (ou `claude_desktop_config.json`) donne accès à `rgaa-mcp`** ; un plugin n'y apporte que les skills et commandes.

### 2.4 Codex (plugin `rgaa-codex`)

- **Format** : plugin (manifeste portable `plugin.json` à la racine, ou `.codex-plugin/plugin.json` en compatibilité, qui est la forme du dépôt) + marketplace `.agents/plugins/marketplace.json` (Codex lit aussi `.claude-plugin/marketplace.json` en « legacy-compatible »). Commandes : `codex plugin marketplace add <owner/repo | URL git | dossier>` (`--ref`, `--sparse`), `list`, `upgrade`, `remove` ; installation par `/plugins` dans le CLI ou le Plugin Directory de l'app. Cache : `~/.codex/plugins/cache/<marketplace>/<plugin>/<version>/`.
- **Serveur MCP** : un plugin peut embarquer des serveurs stdio (doc MCP) ; l'utilisateur ne règle que on/off et la politique d'outils sous `plugins.<plugin>.mcp_servers.<server>`, **pas la commande**. D'où la réécriture du chemin absolu par `install.sh`.
- **Signature** : non documentée.
- **Mise à jour** : `codex plugin marketplace upgrade` ; pour une marketplace locale, mettre à jour le dossier pointé et redémarrer l'app. Aucune mise à jour automatique documentée **[à vérifier]**.
- **Clé BYOK** : pas d'équivalent documenté de `userConfig`/`sensitive` pour un serveur stdio de plugin. Voies documentées : `env` (valeurs littérales) et `env_vars` (liste blanche de variables relayées depuis l'environnement de Codex) dans `[mcp_servers.<nom>]` de `config.toml` ; `codex mcp add <nom> --env K=V -- <commande>`. L'authentification `api_key` / `oauth` de `extensions["com.openai"].auth` concerne les serveurs HTTP distants. Le `.env` utilisateur de `rgaa-mcp` reste la voie la plus simple.
- **Binaire externe** : aucun mécanisme documenté ; chemin absolu en `env`, comme aujourd'hui.
- **Plateformes** : Codex CLI macOS, Linux, Windows (script PowerShell) ; binaires de release macOS et Linux ; plugins pris en charge dans le CLI et dans Codex de l'app ChatGPT desktop, **pas dans l'extension IDE**. Hooks de plugin : seulement pour les plugins installés à la main dans l'app desktop, et chaque hook doit être approuvé.

Sources : developers.openai.com/plugins/build/plugins, learn.chatgpt.com/docs/plugins, learn.chatgpt.com/docs/extend/mcp?surface=cli, github.com/openai/codex (lus le 2026-12-02 ; aucune date de page affichée).

## 3. Tableau comparatif

| Format | Une commande / une action | Signature | Mise à jour | Clé BYOK | Obscura | macOS | Windows | Linux |
|---|---|---|---|---|---|---|---|---|
| Plugin Claude Code via marketplace (existant) | `claude plugin marketplace add` + `install` (2 commandes, ou `install.sh`) | non ; épinglage `sha` / `sha256` | auto-update à activer (tierce partie : off) ; sinon `claude plugin update` ; `version` doit changer | `userConfig` sensible → coffre de l'OS ; `--config` au CLI | à installer à côté (PATH / chemin absolu) ou via `.mcpb` | oui | oui | oui |
| Plugin Claude Code + `.mcpb` dans `mcpServers` (v2.1.324+) | idem | signature MCPB possible, non exigée par Claude Code **[à vérifier]** | idem | `user_config` du bundle (`/plugin` → Configure, `--config server.key=val` si bundle interne) | **embarqué** | oui | oui | oui |
| Extension `.mcpb` Claude Desktop | double-clic | **oui** (`mcpb sign`, exigible par clé d'appareil) | manuelle (privé) ; « Upload new version » en Team/Enterprise | `user_config` sensible → Keychain / Credential Manager / trousseau | **embarqué** (`${__dirname}`) | oui | oui | bêta, non documenté |
| `claude_desktop_config.json` (existant) | via `install.sh` | non | aucune | `env` en clair ou `.env` | chemin absolu | oui | non (pas d'installeur) | oui |
| Plugin Chat / Cowork (claude.ai) | Customize → Plugins | non | synchro du compte | Cowork : pas de saisie, `default` requis | serveur local ignoré en Chat ; `bin/` refusé | — | — | — |
| Plugin Codex (existant) | `install.sh` ou `codex plugin marketplace add` | non | `marketplace upgrade` | `env` / `env_vars` / `.env` | chemin absolu | oui | CLI oui, pas d'installeur ici | oui |

Tailles relevées le 2026-12-02 : `obscura-x86_64-macos.tar.gz` ≈ 69 Mo, `obscura-x86_64-windows.zip` ≈ 69 Mo, `obscura-x86_64-linux.tar.gz` ≈ 71 Mo ; archive `rgaa-rs-latest` par cible ≈ 34 à 38 Mo (tous binaires confondus). Un bundle **par plateforme** fait donc environ 100 Mo compressé ; un bundle **universel** à 3 ou 4 plateformes dépasserait 300 Mo, au-delà de la limite de 200 Mo d'un plugin téléversé sur claude.ai.

## 4. Recommandation pour F-DIST-3

**Deux livrables, pas un seul**, parce qu'aucun format ne couvre à la fois Chat dans Claude Desktop (serveur local seulement via `.mcpb`) et Claude Code / Codex (skills, agents, hooks seulement via plugin) :

1. **Claude Desktop : un `.mcpb` signé par plateforme** (`darwin-arm64`, `darwin-x64`, `win32-x64` ; `linux-x64` seulement après vérification du support Linux), `server.type = "binary"`, contenant `rgaa-mcp` et Obscura 0.2.4 dans `server/`, `env` : `RGAA_OBSCURA_BIN=${__dirname}/server/obscura`, `RGAA_LLM_API_KEY=${user_config.llm_api_key}` (sensible), `RGAA_LICENSE_KEY=${user_config.license_key}` (sensible), fournisseur en option non sensible. Construit et signé (`mcpb pack` puis `mcpb sign` avec un certificat de signature de code émis par une AC) dans `release.yml`. C'est le seul chemin qui donne en **une action** : binaire, dépendance Obscura, clé dans le trousseau, Windows inclus. Coût connu : mises à jour manuelles hors Team/Enterprise.
2. **Claude Code et Codex : garder la marketplace et `install.sh`**, en corrigeant les lacunes du §1 : vérifier le `.sha256` de l'archive `rgaa-rs`, ajouter au plugin `rgaa-accessibility` le `userConfig` sensible d'`acces-accessibility` (avec `default` vide pour ne pas être ignoré par Cowork), passer les clés par `--config` dans `install.sh` au lieu du `.env` en clair, documenter l'activation de l'auto-update de la marketplace `holo-rgaa`. Ne **pas** utiliser `bin/` (refusé par claude.ai et Cowork). Le passage du plugin à un `.mcpb` dans `mcpServers` est possible mais pas prioritaire : une URL unique ne peut pas choisir le bundle de la bonne plateforme, et un bundle universel dépasse 200 Mo.

Pour tenir « < 10 min sur poste vierge » : le chemin `.mcpb` demande seulement d'installer Claude Desktop, de double-cliquer et de coller la clé ; le chemin `install.sh` demande `claude` ou `codex` déjà installés, et un poste macOS/Linux x86_64 (arm64 Linux et Windows en sont exclus). **Les deux durées restent à mesurer** sur un poste vierge, macOS et Windows au moins.

## 5. Incertitudes

- Support des `.mcpb` par Claude Desktop **Linux bêta** : contradiction entre la page MCPB (macOS et Windows) et l'existence de l'app Linux. À tester.
- Comportement de Claude Code face à un `.mcpb` **signé ou non** : non documenté.
- Notarisation macOS / Authenticode des binaires **à l'intérieur** d'un `.mcpb` : non documentée ; Gatekeeper peut bloquer un binaire non notarisé (avertissements macOS mentionnés par support.claude.com sans précision). À tester avant de choisir le certificat.
- Limite de taille d'un `.mcpb` installé directement dans Desktop : non trouvée.
- Codex : absence de mise à jour automatique des plugins et de stockage sécurisé des secrets stdio déduite du silence de la doc, non affirmée par elle.
- Variante d'Obscura : la variante `no-render` (≈ 40 Mo) réduirait le bundle, mais `install.sh` épingle la variante par défaut ; compatibilité avec `rgaa-mcp` non étudiée.

## Sources

- Claude Code, plugin manifest reference : https://code.claude.com/docs/en/plugins-reference
- Claude Code, marketplaces : https://code.claude.com/docs/en/plugin-marketplaces
- Claude Code, marketplace reference : https://code.claude.com/docs/en/plugins/marketplace-reference
- Claude Code, plugin loading (versions, auto-update, cache) : https://code.claude.com/docs/en/plugins/loading
- Claude Code, plugin components (`.mcpb`, `bin/`, `userConfig`) : https://code.claude.com/docs/en/plugins/components
- Claude Code, setup et signature des binaires : https://code.claude.com/docs/en/setup
- Claude Desktop sur Linux (bêta) : https://code.claude.com/docs/en/desktop-linux
- Plugins, support par application : https://claude.com/docs/plugins/platform-support
- Construire une extension MCPB : https://claude.com/docs/connectors/building/mcpb
- Gérer les extensions de bureau (signature, allowlist, mise à jour) : https://claude.com/docs/connectors/custom/desktop-extensions-admin
- Serveurs MCP locaux sur Claude Desktop (2026-10-23) : https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop
- Spécification MCPB : https://github.com/modelcontextprotocol/mcpb, https://raw.githubusercontent.com/modelcontextprotocol/mcpb/main/MANIFEST.md, https://raw.githubusercontent.com/modelcontextprotocol/mcpb/main/CLI.md
- MCP, connexion à des serveurs locaux (`claude_desktop_config.json`) : https://modelcontextprotocol.io/docs/develop/connect-local-servers
- OpenAI, construire des plugins : https://developers.openai.com/plugins/build/plugins
- OpenAI, plugins Codex : https://learn.chatgpt.com/docs/plugins
- OpenAI, MCP dans Codex : https://learn.chatgpt.com/docs/extend/mcp?surface=cli
- Codex CLI : https://github.com/openai/codex
- Dépôt : `install.sh`, `docs/rgaa-plugin-install.md`, `.claude-plugin/marketplace.json`, `.agents/plugins/marketplace.json`, `rgaa-rs/plugins/`, `.github/workflows/release.yml`, PR #556.
