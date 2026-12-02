# Comment livrer serveur MCP et plugin en une commande dans un client agent desktop ?

- Label: `wayfinder:research` (AFK)
- Status: closed · Assignee: research agent
- Blocks: F-DIST-3
- Blocked by: (none — frontier)

## Question

Quels formats d'installation existent aujourd'hui pour livrer un serveur MCP local (binaire Rust) et un plugin (skills, agents, commandes) dans les clients agents desktop visés (Claude Desktop, Claude Code ; Codex pour `rgaa-codex`) ? Signature, mise à jour, variables d'environnement (clé BYOK), dépendance à Obscura.

## Context

Partir de l'existant : `install.sh`, `docs/rgaa-plugin-install.md`, #556 (installation Claude Code / Desktop). Documentation officielle des éditeurs uniquement. Écrire dans `research/hc-03-paquet-client-desktop.md`.

## Answer (to record on resolution)

Resolution comment + context pointer in the map's Decisions-so-far.

## Resolution (closed)

- Note : `research/hc-03-paquet-client-desktop.md` (docs officielles lues le 2026-12-02).
- Aucun format unique ne couvre tout : dans Claude Desktop, Chat ignore les serveurs MCP locaux des plugins ; seule une extension `.mcpb` (ou `claude_desktop_config.json`) y apporte `rgaa-mcp`. Skills, agents et hooks passent par un plugin (Claude Code, Cowork, Codex).
- Recommandation F-DIST-3 : un `.mcpb` signé par plateforme (`rgaa-mcp` + Obscura 0.2.4 embarqués via `${__dirname}`, clés en `user_config` sensible stockées dans Keychain / Credential Manager) pour Desktop ; marketplace + `install.sh` conservés pour Claude Code et Codex.
- Signature : seul MCPB en a une (`mcpb sign`, exigible par clé d'appareil) ; plugins Claude Code et Codex : épinglage `sha`/`sha256` seulement. Mises à jour : `.mcpb` privé manuel (sauf « Upload new version » Team/Enterprise) ; marketplace tierce sans auto-update par défaut.
- Lacunes du dépôt à corriger : pas de chemin Windows, archive `rgaa-rs` non vérifiée par son `.sha256`, aucune signature de code, plugin `rgaa-accessibility` sans `userConfig`, clé BYOK en clair dans `~/.config/rgaa/.env`.
- Non vérifié : support `.mcpb` sur Desktop Linux bêta, notarisation requise des binaires dans un `.mcpb`, durée réelle d'installation (< 10 min non mesuré).
