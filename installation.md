# Installation d'un serveur Holo-RGAA de bout en bout

Ce guide sert à refaire, sur un nouveau serveur, l'installation qui fonctionne
aujourd'hui : accès SSH, paquets système, toolchain Rust, CLIs d'agents,
clone du dépôt, navigateur Obscura, build, tests et installation du produit
(`rgaa-cli`, `rgaa-mcp` et les plugins Claude Code et Codex).

Il s'appuie sur l'état réel du serveur de référence, relevé le 2026-11-19, et sur
ce que la CI exécute (`.github/workflows/ci.yml`). Quand la documentation existante
(`CLAUDE.md`) décrit quelque chose qui n'est **pas** présent sur ce serveur, la
section [Écarts constatés](#12-écarts-constatés-sur-le-serveur-de-référence) le dit.

## Réglages recommandés pour Mistral Large 4

Pour les audits RGAA avec `mistral-large-4`, ajouter ces valeurs au fichier
`~/.config/rgaa/.env` utilisé par le CLI et les services :

```dotenv
RGAA_LLM_PROVIDER=mistral
RGAA_LLM_MODEL=mistral-large-4
RGAA_LLM_REASONING_EFFORT=medium
RGAA_LLM_MAX_TOKENS=8192
RGAA_LLM_TIMEOUT_SECS=240
```

`medium` est accepté par Mistral Large 4 (`low`, `medium` ou `high`); `none`
n'est pas valide. Ne pas définir `RGAA_LLM_ENABLE_THINKING` (ou le laisser à
`auto`) : avec le fournisseur `mistral`, `true` et `false` sont refusés au
démarrage, car l'API rejette ces clés. Le raisonnement compte dans le budget
de sortie et augmente la durée des lots. Ces réglages préservent une marge pour le verdict et sa
justification; ils ne garantissent pas le résultat d'un audit sur un autre
site ou avec un autre débit fournisseur. La variable de clé API n'est pas
incluse ici : la fournir localement, sans la commiter.

---

## 0. Serveur de référence

| Élément | Valeur |
|---|---|
| OS | Ubuntu 24.04.5 LTS |
| Architecture | x86_64 (**obligatoire** pour les binaires précompilés ; en aarch64, compiler avec `install.sh --build`) |
| CPU / RAM | 8 vCPU / 31 Go |
| Disque | 387 Go (dont environ 127 Go utilisés ; le dossier `target/` du workspace Rust prend facilement **30 à 60 Go**) |
| Utilisateur sur la référence | `root` (à ne pas reproduire pour les agents et les builds) |
| Pare-feu | `ufw` inactif |

**Minimum recommandé** : 4 vCPU, **16 Go de RAM** (l'édition de liens LTO de la pile
lancedb/arrow/datafusion fait tomber les machines plus petites en OOM), 100 Go de disque.

Sur un nouveau serveur, gardez `root` pour l'administration et créez un compte
non privilégié (par exemple `holo-rgaa`) pour le clone, Orca, les agents, les builds
et les tests. Les scripts de ce guide qui installent des paquets ou configurent
systemd sont à lancer avec `sudo` depuis ce compte. Le serveur de référence décrit
ci-dessus tourne en root ; ce détail d'inventaire ne doit pas être repris.

---

## 1. Accès SSH

### 1.1 Sur votre poste : créer une clé et la poser sur le serveur

```bash
# Poste local
ssh-keygen -t ed25519 -C "holo-rgaa-<nom-du-poste>" -f ~/.ssh/holo_rgaa
ssh-copy-id -i ~/.ssh/holo_rgaa.pub <compte-admin>@<IP_DU_SERVEUR>
```

Sur le VPS, depuis ce compte d'administration, créer le compte des agents :

```bash
sudo adduser holo-rgaa
sudo adduser holo-rgaa sudo
```

Puis sur le poste local, installer la clé pour le compte des agents :

```bash
ssh-copy-id -i ~/.ssh/holo_rgaa.pub holo-rgaa@<IP_DU_SERVEUR>
```

Sur le nouveau serveur, ajoutez la clé d'administration puis la clé d'Orca
(`orca-vps-jp`) au compte non privilégié qui exécutera les agents (voir §5.4).
La référence conserve ces clés dans `/root/.ssh/authorized_keys` ; ne reproduisez
pas cette configuration pour les agents.

### 1.2 Alias côté poste (`~/.ssh/config`)

```sshconfig
Host holo-rgaa
    HostName <IP_DU_SERVEUR>
    User holo-rgaa
    IdentityFile ~/.ssh/holo_rgaa
    ServerAliveInterval 30
```

Ensuite : `ssh holo-rgaa`.

### 1.3 Durcissement sshd (identique au serveur de référence)

Une fois la connexion par clé **vérifiée dans un second terminal**, interdire les
mots de passe :

```bash
sudo tee /etc/ssh/sshd_config.d/00-key-only.conf <<'EOF'
PasswordAuthentication no
PermitRootLogin prohibit-password
EOF
sudo sshd -t && sudo systemctl reload ssh
```

Le préfixe `00-` compte. Sur les images cloud, `50-cloud-init.conf` contient
`PasswordAuthentication yes`, et sshd retient la **première** valeur lue. Le
fichier `00-` est lu avant et l'emporte. Vérifier :

```bash
sudo sshd -T | grep -Ei 'passwordauthentication|permitrootlogin'
# attendu : passwordauthentication no / permitrootlogin without-password
```

---

## 2. Paquets système

Ce sont les paquets qu'installe la CI, plus quelques outils utilisés par les scripts
et les hooks :

```bash
apt-get update
apt-get install -y \
  build-essential pkg-config libssl-dev binutils \
  protobuf-compiler cmake clang lld mold \
  git curl ca-certificates jq python3 shellcheck gh
```

| Paquet | Pourquoi |
|---|---|
| `protobuf-compiler`, `cmake`, `clang` | indispensables à la compilation de lancedb, de lance et d'ort (sans eux, le build échoue) |
| `libssl-dev`, `pkg-config` | `openssl-sys` |
| `mold`, `lld` | éditeur de liens rapide (mold 2.30.0 sur Ubuntu 24.04) |
| `jq` | `install.sh` (configuration MCP) et hooks `.claude/settings.json` |
| `shellcheck` | lint de `install.sh` (job CI `Installer lint`) |
| `gh` | authentification Git HTTPS et gestion des PR |

Versions relevées sur le serveur de référence : protoc 3.21.12, cmake 3.28.3,
clang 18.1.3, git 2.43.0, gh 2.45.0, Python 3.12.3.

---

## 3. Rust

### 3.1 rustup

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
source "$HOME/.cargo/env"
```

Rien d'autre à choisir. `rgaa-rs/rust-toolchain.toml` épingle **1.98.1** (avec
clippy, rustfmt et rust-analyzer), et rustup l'installe tout seul au premier `cargo`
lancé dans `rgaa-rs/`. Hors du dépôt, `stable` reste la toolchain par défaut (1.100.0
sur le serveur de référence) ; c'est normal.

> Ne pas descendre sous 1.85. Une dépendance transitive (via lancedb) exige la
> fonctionnalité Cargo `edition2024`.

### 3.2 Outils cargo

Outils présents sur le serveur de référence :

```bash
cargo install --locked cargo-nextest   # 0.9.152 sur la référence ; lanceur de tests
cargo install --locked cargo-audit     # 0.23.0 ; audit de sécurité (job CI)
```

Outils facultatifs, cités dans `CLAUDE.md` mais **absents** de la référence :

```bash
curl -L --proto '=https' --tlsv1.2 -sSf \
  https://raw.githubusercontent.com/cargo-bins/cargo-binstall/main/install-from-binstall-release.sh | bash
cargo binstall -y sccache cargo-watch cargo-hack cargo-outdated cargo-edit
```

### 3.3 Accélération du build (facultatif)

La référence fonctionne **sans** `~/.cargo/config.toml` et sans sccache. Pour les
activer sur la nouvelle machine (c'est ce que fait la CI) :

```toml
# ~/.cargo/config.toml — global à la machine, jamais commité
[build]
rustc-wrapper = "sccache"          # seulement si sccache est installé

[target.x86_64-unknown-linux-gnu]
linker = "clang"
rustflags = ["-C", "link-arg=-fuse-ld=mold"]
```

Variables utiles (voir `scripts/setup-sccache.sh`) : `SCCACHE_CACHE_SIZE=10G`,
`SCCACHE_IDLE_TIMEOUT=3600`. Taux de succès du cache : `sccache --show-stats`.

**Limiter le parallélisme si la RAM est juste.** La CI fixe `CARGO_BUILD_JOBS=2`,
parce que plusieurs liens LTO simultanés tuaient le runner. Sous 16 Go, faites de même :

```bash
echo 'export CARGO_BUILD_JOBS=2' >> ~/.bashrc
```

---

## 4. Node.js et CLIs d'agents

### 4.1 Node 22

```bash
curl -fsSL https://deb.nodesource.com/setup_22.x | bash -
apt-get install -y nodejs
node --version   # v22.x (v22.23.5 sur la référence)
```

Node 20 ou plus suffit pour le harnais des sondes JS. La CI utilise 20 et 22.

### 4.2 CLIs globales (versions de la référence)

```bash
npm install -g @anthropic-ai/claude-code   # 2.1.328 — Claude Code (+ `claude plugin validate`)
npm install -g @openai/codex               # 0.170.0 — Codex CLI
npm install -g @opencode/cli               # 2.3.2   — facultatif (opencode.json à la racine)
npm install -g @earendil-works/pi-coding-agent  # 1.5.2 — facultatif
```

Ouvrir une session pour chacune : lancer `claude`, puis `codex login`, et suivre le
lien d'authentification.

### 4.3 GitHub (HTTPS via gh)

Le dépôt est cloné en **HTTPS** et les identifiants passent par `gh`. Aucune clé SSH
de déploiement n'est nécessaire :

```bash
gh auth login            # GitHub.com → HTTPS → navigateur ou token
gh auth setup-git        # pose le credential helper ci-dessous
git config --global user.name  "<Votre nom>"
git config --global user.email "<votre-email>"
```

Configuration résultante (identique à la référence) :

```
credential.https://github.com.helper=!/usr/bin/gh auth git-credential
credential.https://gist.github.com.helper=!/usr/bin/gh auth git-credential
```

### 4.4 Orca (si les agents sont pilotés depuis Orca)

Procédure complète (mode cible SSH ou serveur headless `orca serve`, appairage
depuis l'Orca local) : voir [`orca-serveur.md`](orca-serveur.md).

Sur la référence, **Orca a été installé par Codex** (Codex CLI, §4.2) le
2026-11-19 vers 08:23 UTC. La commande exacte n'est pas récupérable : la plus
ancienne session Codex conservée sur le serveur date de 09:06, après l'installation.
Pour refaire l'installation, il faut donc d'abord installer et connecter Codex
(§4.2), puis lui demander d'installer Orca sur l'hôte. Il faut aussi que la clé
`orca-vps-jp` soit dans `authorized_keys` (§1.1).

Ce que l'installation laisse, et qu'on peut contrôler sur le nouveau serveur :

| Chemin | Contenu |
|---|---|
| `~/.orca-remote/orcad-0.1.0+<hash>/` | démon `orcad` (le fichier `.install-complete` marque une installation terminée) |
| `~/.orca-remote/runtimes/node-<hash>/` | runtime Node embarqué, indépendant du Node système |
| `~/.orca/cli/bin/orca` (et `orca-ide`) | wrappers shell vers ce Node ; CLI en version 1.4.263 sur la référence |
| `~/.orca/` | données du runtime (bases SQLite, profils, jetons) |

Le runtime écoute uniquement en local : un socket Unix et `ws://127.0.0.1:6800`,
jamais exposés publiquement. Vérification : `~/.orca/cli/bin/orca status`. Les
worktrees des agents se créent sous `/root/orca/workspaces/Holo-RGAA/<nom>`.

Ne copiez **pas** `~/.orca/` d'un serveur à l'autre : il contient des jetons et des
clés propres à l'hôte.

---

## 5. Le dépôt

```bash
git clone https://github.com/jamon8888/Holo-RGAA.git
cd Holo-RGAA
```

### 5.1 Configuration `.env`

```bash
cp .env.example .env
chmod 600 .env
$EDITOR .env
```

Seules les variables du LLM sont nécessaires pour un audit complet :

```dotenv
RGAA_LLM_PROVIDER=myia
RGAA_LLM_MODEL=swift-1.5-27b
MYIA_API_KEY=<clé MyIA>          # ou RGAA_LLM_API_KEY
RGAA_TACTICAL_RPM=10
RGAA_REASONING_RPM=20
```

Les autres fournisseurs (openai, openrouter, groq, ollama, vllm, etc.) sont documentés
dans `.env.example`. Ne **jamais** commiter `.env`. Une variable déjà présente dans
l'environnement (systemd, CI) l'emporte sur `.env`.

### 5.2 Configuration des secrets

`rgaa-mcp` (stdio, lancé par Claude Code ou Claude Desktop) charge le premier
`.env` trouvé dans le répertoire courant ou ses parents, puis, dans
`$XDG_CONFIG_HOME/rgaa` (par défaut `~/.config/rgaa`), `llm.env`, `compte.env`
et enfin `.env` pour compatibilité, puis l'ancien `~/.rgaa/env` du TUI. **La
première valeur rencontrée gagne** :
l'environnement du processus prime sur le `.env` du projet, qui prime sur
`llm.env`, puis `compte.env`, puis l'ancien `.env` utilisateur. Un fichier
utilisateur absent est ignoré; un fichier lisible par le groupe ou les autres
utilisateurs sous Unix fait échouer le démarrage (`chmod 600`).
Une valeur vide est ignorée et ne masque pas une valeur non vide d'un fichier
moins prioritaire. Pour la clé LLM, les sources ont cette priorité : variable du
processus, identifiant systemd (HTTP seulement), trousseau système, puis fichiers.
Les fichiers gardent entre eux l'ordre `.env` du projet, `llm.env`, `compte.env`,
puis l'ancien `.env` utilisateur et, pour `MYIA_API_KEY`, le repli historique
`~/.rgaa/env` du TUI, également lu par les serveurs MCP.

Créez les fichiers privés avec :

```bash
install -d -m 700 "${XDG_CONFIG_HOME:-$HOME/.config}/rgaa"
umask 077
$EDITOR "${XDG_CONFIG_HOME:-$HOME/.config}/rgaa/llm.env"
$EDITOR "${XDG_CONFIG_HOME:-$HOME/.config}/rgaa/compte.env"
chmod 600 "${XDG_CONFIG_HOME:-$HOME/.config}/rgaa/llm.env" \
  "${XDG_CONFIG_HOME:-$HOME/.config}/rgaa/compte.env"
```

`llm.env` contient la route et la clé du fournisseur (`MYIA_API_KEY`, la
variable native du fournisseur ou `RGAA_LLM_API_KEY`). `compte.env` peut
contenir `RGAA_LICENSE_KEY`. Les serveurs MCP stdio et HTTP lisent ces fichiers
après les sources plus prioritaires; les autres binaires reçoivent leurs
variables selon le tableau ci-dessous.

Pour enregistrer la clé avec `rgaa config set api-key`, le TUI utilise l'entrée
du trousseau système `rgaa` / `myia_api_key`. Les serveurs MCP lisent cette même
entrée. Une entrée absente ou un trousseau verrouillé n'arrête pas le serveur :
il signale la source tentée puis poursuit avec les fichiers.
Cette entrée ne sert qu'au fournisseur MyIA. Pour qu'une nouvelle clé dans
`llm.env` soit utilisée avant celle du trousseau, remplacez l'entrée via
`rgaa config set api-key` ou supprimez-la depuis le gestionnaire de trousseau
du système.

Pour `rgaa-mcp-http`, une unité systemd peut fournir un identifiant nommé
`llm_api_key` :

```ini
LoadCredential=llm_api_key:%h/.config/rgaa/llm-api-key
```

systemd expose le fichier à `$CREDENTIALS_DIRECTORY/llm_api_key`. Le serveur le
refuse s'il est lisible par le groupe ou les autres utilisateurs sous Unix.
Sans identifiant, il essaie le trousseau puis les fichiers.

| Binaire | Source de la clé / configuration vérifiée dans le code |
|---|---|
| `rgaa` (TUI/audit) et `rgaa-cli` (hors serveur MCP) | Variables du processus, puis `.env` du projet (répertoire courant ou parent), puis `~/.config/rgaa/.env`; l’environnement déjà défini garde la priorité. Le TUI n'utilise pas l'entrée de trousseau pour les audits. |
| `rgaa-mcp` (stdio) | Clé : variable du processus (générique ou native du fournisseur actif), trousseau `rgaa/myia_api_key` pour MyIA seulement, puis fichiers : `.env` du projet, `llm.env`, `compte.env`, `.env` sous `$XDG_CONFIG_HOME/rgaa`, puis `~/.rgaa/env` historique pour `MYIA_API_KEY`. |
| `rgaa-api` | Variables du processus et `.env` du répertoire courant ou d’un parent; licence via `RGAA_LICENSE_KEY` ou `~/.config/rgaa/license.toml`. |
| `rgaa-mcp-http` (inclut `rgaa mcp-server`) | Clé : variable du processus (générique ou native du fournisseur actif), `LoadCredential=llm_api_key`, trousseau `rgaa/myia_api_key` pour MyIA seulement, puis fichiers dans le même ordre que `rgaa-mcp`, avec `~/.rgaa/env` en dernier pour `MYIA_API_KEY`. Les autres réglages lisent aussi `.env` du projet et les fichiers utilisateur listés ci-dessus. |

**Rotation** : créez une nouvelle clé chez le fournisseur, remplacez la valeur
dans `llm.env` (ou dans la source d’environnement du service), redémarrez le
processus concerné et vérifiez une requête, puis révoquez l’ancienne clé. Les
clés `RGAA_LICENSE_KEY` se renouvellent auprès de l’émetteur de licence et se
remplacent dans `compte.env` ou la source d’environnement concernée.

Ne versionnez jamais `.env`, `llm.env`, `compte.env`, les fichiers de licence,
les clés d’approbation ni les exports ou journaux contenant des valeurs
secrètes. Le dépôt ignore `.env`; les autres noms doivent rester sous le
répertoire de configuration utilisateur. Le dépôt ignore aussi `llm.env`,
`compte.env`, `license.toml` et `approval.key`.

---

## 6. Navigateur Obscura 0.2.4 (substrat épinglé)

Les tests E2E et les audits réels exigent **exactement** `obscura 0.2.4`, avec le même
contrôle que la CI :

```bash
mkdir -p ~/.local/bin
(
cd "$(mktemp -d)"
curl -fSL -o obscura.tar.gz \
  https://github.com/h4ckf0r0day/obscura/releases/download/v0.2.4/obscura-x86_64-linux.tar.gz
echo "757e7b597ba5cdd53af9fc701e0a9b80f0a8d788f545d4f82ec9ad32db77f000  obscura.tar.gz" | sha256sum -c -
tar -xzf obscura.tar.gz
chmod +x obscura obscura-worker
install -m 755 obscura obscura-worker ~/.local/bin/
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc && export PATH="$HOME/.local/bin:$PATH"
obscura --version   # doit afficher : obscura 0.2.4
)
```

`obscura-worker` doit se trouver **à côté** d'`obscura`. Les tests de couverture
cherchent le binaire uniquement dans le `PATH` (`ObscuraBridge::new()`), et
`RGAA_OBSCURA_BIN` ne les redirige pas. Si un autre `obscura` (une 0.1.x par exemple)
apparaît plus tôt dans le `PATH`, il est utilisé sans avertissement.

`install.sh` (§9) télécharge et vérifie aussi Obscura dans `~/.local/bin`. Cette étape
manuelle sert surtout à lancer les tests depuis les sources.

---

## 7. Build et tests

Toutes les commandes se lancent depuis `rgaa-rs/`.

```bash
cd rgaa-rs
make build            # cargo build --workspace
make build-release    # premier build à froid : compter de 20 à 40 min
make check            # fmt-check + clippy -D warnings + nextest (sous-ensemble Rust de la CI)
make ci               # check + build-release
cargo test --workspace --doc   # doctests (nextest ne les lance pas)
```

En cas de débordement de pile dans les tests, faire comme la CI :
`export RUST_MIN_STACK=8388608`.

### 7.1 Couches de test (détail dans `docs/testing-layers.md`)

```bash
# Harnais DOM des sondes JS (Node, sans navigateur, quelques secondes)
(cd crates/rgaa-rules/tests/js && npm ci && ./run-harnesses.sh)

# E2E navigateur (exige obscura 0.2.4 dans le PATH)
RUN_E2E=1 RGAA_E2E_REQUIRED=1 OBSCURA_WORKERS=1 \
  cargo nextest run -p rgaa-obscura --no-tests=fail --test-threads 2 \
  -E 'binary(/^criterion_.+_coverage$/) + binary(=alt_carriers)'

# E2E spider (serveur HTTP local, sans réseau sortant)
RUN_E2E=1 RGAA_E2E_REQUIRED=1 \
  cargo nextest run -p rgaa-spider --no-tests=fail --test spider_tool_test

# E2E pipeline complet (exige MYIA_API_KEY, jamais vérifié en CI)
RUN_E2E=1 RGAA_E2E_REQUIRED=1 \
  cargo test --workspace --test full_audit --test obscura_audit --test fixture_classification -- --nocapture
```

Sans `RUN_E2E=1`, les tests E2E se terminent immédiatement sans rien vérifier.
`RGAA_E2E_REQUIRED=1` transforme cette sortie en échec.

---

## 8. PostgreSQL (facultatif)

Postgres n'est nécessaire que pour `rgaa-api` en stockage distant et pour le test
d'intégration `rgaa-api` (sauté si `DATABASE_URL` n'est pas défini). Ni Docker ni
Postgres ne sont présents sur la référence.

```bash
sudo apt-get install -y docker.io docker-compose-v2
sudo docker compose up -d postgres          # postgres:16-alpine sur 127.0.0.1:5432
sudo docker compose exec -T postgres createdb -U postgres rgaa_test
export DATABASE_URL=postgres://postgres:postgres@127.0.0.1:5432/rgaa_test
```

Le compose lie le port à `127.0.0.1` et utilise des identifiants de développement.
Ne publiez jamais ce service sur un réseau ; pour un déploiement distant, configurez
des secrets propres à l'environnement et un accès réseau restreint.

Le test `batch_state_survives_a_round_trip_through_postgres` purge toutes les lignes
expirées à une date future pour vérifier le nettoyage. Ne lancez pas `make check` avec
une base contenant des données à conserver : créez une base jetable dédiée aux tests
et pointez `DATABASE_URL` dessus.

Le schéma est créé par `rgaa-api` à son démarrage (migrations sqlx dans
`crates/rgaa-storage/migrations`).

---

## 9. Installation du produit (binaires et plugins)

### 9.1 Avec l'installeur (recommandé)

Depuis la racine du dépôt :

```bash
./install.sh            # binaires précompilés (release « latest ») vers ~/.local/bin
./install.sh --build    # ou : compile depuis les sources (obligatoire en aarch64)
```

L'installeur effectue les étapes suivantes :

- il installe `rgaa` (TUI), `rgaa-cli`, `rgaa-api` et `rgaa-mcp` dans `~/.local/bin` ;
- il télécharge et vérifie `obscura 0.2.4` ;
- il installe le plugin Claude Code `rgaa-accessibility` (depuis
  `rgaa-rs/plugins/rgaa-consultant`) et supprime l'ancien `~/.claude/plugins/rgaa-audit` ;
- il déclare `rgaa-mcp` dans `~/.claude/mcp.json`, avec `RGAA_OBSCURA_BIN` ;
- il prépare le plugin Codex `rgaa-accessibility-codex` dans une marketplace locale
  et l'enregistre dans `~/.codex/config.toml`.

Variables d'environnement prises en compte : `RGAA_VERSION` (tag de release) et
`RGAA_INSTALL_DIR`. Pour désinstaller : `./install.sh --uninstall`.

### 9.2 À la main

```bash
# Installer le serveur MCP avant le plugin Claude (qui lance `rgaa-mcp` par son nom)
cargo install --path rgaa-rs/crates/rgaa-mcp

# Plugin Claude Code via la marketplace du dépôt
claude plugin marketplace add ./
claude plugin install rgaa-accessibility@holo-rgaa
claude plugin details rgaa-accessibility

# Plugin Codex
codex plugin marketplace add .
codex plugin marketplace list
```

Dans Codex desktop, ouvrez **Plugin Directory**, sélectionnez la marketplace
`Holo RGAA`, puis installez `rgaa-accessibility-codex`.

Le guide détaillé des plugins se trouve dans `docs/rgaa-plugin-install.md`.

---

## 10. Facultatif : Obscura en service systemd

Ce mode sert à faire tourner Obscura comme service partagé, au lieu de laisser
`ObscuraBridge` lancer son propre processus. Le gabarit est `deploy/obscura.service` :

```bash
sudo useradd --system --no-create-home obscura
sudo mkdir -p /opt/holo-rgaa && sudo install -m 755 ~/.local/bin/obscura ~/.local/bin/obscura-worker /opt/holo-rgaa/
sudo cp deploy/obscura.service /etc/systemd/system/
# conserver 4 au départ ; augmenter après mesure et relever MemoryHigh/MemoryMax
sudo systemctl daemon-reload && sudo systemctl enable --now obscura
```

`MemoryMax=4G` est un plafond pour l'ensemble du service. N'alignez pas le nombre
de workers sur `nproc` sans mesurer la mémoire de charge ; si vous augmentez les
workers, ajustez aussi les limites du fichier systemd.

Le port CDP 9222 écoute uniquement en loopback. Ne **jamais** l'exposer sur `0.0.0.0`
sans authentification devant, car il n'en a aucune.

## 11. Facultatif : basemind (index de contexte des agents)

`CLAUDE.md` le présente comme l'outil de recherche par défaut, mais il n'est **pas**
installé sur la référence. Les hooks de `.claude/settings.json` ne font alors rien,
sans erreur. Pour l'installer :

```bash
npm install -g basemind@latest     # au moins 0.29 (routage des documents markdown, JSON et YAML)
basemind --version; npm view basemind version
cd <racine du dépôt> && basemind init && basemind scan
basemind hook install              # hook pre-commit, non commité : à refaire à chaque clone
```

`basemind.toml` (commité) fixe `embedding_preset = "balanced"`. Ne passez pas à
`quality` (beaucoup trop lent sur CPU) ni à `fast` (bug de dimension sur les anciennes
versions).

---

## 12. Écarts constatés sur le serveur de référence

| `CLAUDE.md` affirme | Réalité au 2026-11-19 |
|---|---|
| sccache câblé dans `~/.cargo/config.toml` | pas de `~/.cargo/config.toml`, sccache absent |
| mold câblé via `rustflags` dans `~/.cargo/config.toml` | pas de config Cargo globale ; le `.cargo/config.toml` commité du workspace active mold si `mold` est dans le `PATH` |
| `cargo-binstall`, `cargo-watch`, `cargo-hack`, `cargo-outdated` installés | absents (seuls `cargo-nextest` et `cargo-audit` sont présents) |
| basemind disponible | absent |
| Obscura 0.2.4 disponible pour l'E2E | absent du `PATH` (une copie temporaire traîne seulement dans `/tmp/pr388-browser/`) |
| — | `jq`, `shellcheck`, Docker et `psql` absents |

Le build et les tests unitaires fonctionnent malgré ces écarts. L'E2E navigateur exige
l'étape 6, et `install.sh` donne un meilleur résultat avec `jq`.

---

## 13. Vérification finale

```bash
rustc --version                       # dans rgaa-rs/ : rustc 1.98.1
cargo nextest --version
node --version && claude --version && codex --version
gh auth status
obscura --version                     # obscura 0.2.4
cd rgaa-rs && make check              # vert = installation de dev complète
~/.local/bin/rgaa-cli --version && ~/.local/bin/rgaa-mcp --help | head -3
claude plugin details rgaa-accessibility
```
