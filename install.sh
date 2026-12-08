#!/usr/bin/env bash
# install.sh — One-command installer for rgaa-rs
#
# Usage:
#   curl -sSL https://raw.githubusercontent.com/jamon8888/Holo-RGAA/master/install.sh | bash
#   curl -sSL .../install.sh | bash -s -- --build    # build from source
#   curl -sSL .../install.sh | bash -s -- --uninstall    # uninstall
#
# Installs: rgaa-mcp, rgaa-cli, obscura browser binary, Claude Code and Codex plugins

set -euo pipefail

# ── Configuration ──────────────────────────────────────────────────────────────

REPO="jamon8888/Holo-RGAA"
RELEASE_TAG="${RGAA_VERSION:-latest}"
PLUGIN_REF="${RGAA_VERSION:-latest}"
if [[ "$PLUGIN_REF" == "latest" ]]; then PLUGIN_REF="master"; fi
INSTALL_DIR="${RGAA_INSTALL_DIR:-$HOME/.local/bin}"
PLUGIN_DIR="${HOME}/.claude/plugins/rgaa-accessibility"
# Installs before the plugin trees were deduplicated put the old `rgaa-audit`
# copy here. Both would then load, with two manifests for the same tools.
LEGACY_PLUGIN_DIR="${HOME}/.claude/plugins/rgaa-audit"
CONFIG_DIR=".rgaa"
# Pre-2026-12 installs wrote this file; Claude Code never read it. Kept so
# uninstall can clean it up.
MCP_CONFIG="${HOME}/.claude/mcp.json"
CLAUDE_MARKETPLACE="holo-rgaa"
CLAUDE_PLUGIN_ID="rgaa-accessibility@${CLAUDE_MARKETPLACE}"
CODEX_HOME_DIR="${CODEX_HOME:-${HOME}/.codex}"
CODEX_MARKETPLACE_DIR="${HOME}/.local/share/holo-rgaa-codex"
CODEX_MARKETPLACE_NAME="holo-rgaa-codex"
CODEX_PLUGIN_NAME="rgaa-accessibility-codex"

# Pinned browser substrate: default-render variant. Keep in sync with the
# version gate in .github/workflows/ci.yml (e2e Prepare step).
OBSCURA_VERSION="0.2.4"
OBSCURA_REPO="h4ckf0r0day/obscura"

# ── Colors ─────────────────────────────────────────────────────────────────────

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
BOLD='\033[1m'
NC='\033[0m'

info()  { echo -e "${BLUE}[rgaa]${NC} $*"; }
ok()    { echo -e "${GREEN}[rgaa]${NC} $*"; }
warn()  { echo -e "${YELLOW}[rgaa]${NC} $*"; }
err()   { echo -e "${RED}[rgaa]${NC} $*" >&2; }
die()   { err "$*"; exit 1; }

# ── Platform detection ─────────────────────────────────────────────────────────

detect_platform() {
    local os arch

    case "$(uname -s)" in
        Linux*)  os="linux" ;;
        Darwin*) os="darwin" ;;
        *)       die "Unsupported OS: $(uname -s). Use --build to compile from source." ;;
    esac

    case "$(uname -m)" in
        x86_64|amd64)   arch="x86_64" ;;
        arm64|aarch64)   arch="aarch64" ;;
        *)               die "Unsupported arch: $(uname -m). Use --build to compile from source." ;;
    esac

    echo "${os}-${arch}"
}

# ── Dependency checks ─────────────────────────────────────────────────────────

check_dep() {
    if ! command -v "$1" &>/dev/null; then
        return 1
    fi
    return 0
}

ensure_dep() {
    local cmd="$1"
    local install_hint="$2"

    if ! check_dep "$cmd"; then
        err "Missing required dependency: ${cmd}"
        err "  Install: ${install_hint}"
        exit 1
    fi
}

# True when `obscura --version` output starts with exactly "obscura <pinned>".
# Compares the first two tokens, like the Rust gate (`start_server`): a prefix
# match would accept "obscura 0.2.40" as 0.2.4.
obscura_reports_pinned() {
    local name ver
    read -r name ver _ <<<"$1"
    [[ "$name $ver" == "obscura ${OBSCURA_VERSION}" ]]
}

# Fail the install when the installed obscura is not the pinned substrate.
verify_obscura_version() {
    local bin=""
    if [[ -x "${INSTALL_DIR}/obscura" ]]; then
        bin="${INSTALL_DIR}/obscura"
    elif command -v obscura &>/dev/null; then
        bin="obscura"
    else
        warn "obscura binary not found; skipping version check."
        return 0
    fi
    local version
    version="$("$bin" --version 2>/dev/null)" || die "Failed to query obscura version."
    if ! obscura_reports_pinned "$version"; then
        die "obscura version mismatch: got '${version}', want 'obscura ${OBSCURA_VERSION}'. Re-run install or update OBSCURA_VERSION."
    fi
    ok "obscura version: ${version}"
}

# ── GitHub release download ───────────────────────────────────────────────────

# Maps install.sh platform names (os-arch) to Rust target triples used in release assets.
# NOTE: linux-aarch64 has no prebuilt binary (openssl-sys can't cross-compile).
# ARM Linux users must build from source: install.sh --build
platform_to_target() {
    case "$1" in
        linux-x86_64)    echo "x86_64-unknown-linux-gnu" ;;
        linux-aarch64)   die "No prebuilt binary for linux-aarch64. Use: install.sh --build" ;;
        darwin-x86_64)   echo "x86_64-apple-darwin" ;;
        darwin-aarch64)  echo "aarch64-apple-darwin" ;;
        *)               die "Unsupported platform: $1" ;;
    esac
}

get_release_url() {
    local platform="$1"
    local tag="$2"
    local target
    target=$(platform_to_target "$platform")

    if [[ -n "${RGAA_RELEASE_URL_BASE:-}" ]]; then
        echo "WARNING: RGAA_RELEASE_URL_BASE override active (test-only)" >&2
        echo "${RGAA_RELEASE_URL_BASE}/rgaa-rs-${tag}-${target}.tar.gz"
        return
    fi

    if [[ "$tag" == "latest" ]]; then
        # 'latest' is a prerelease tag, so address it explicitly (releases/latest skips prereleases)
        echo "https://github.com/${REPO}/releases/download/latest/rgaa-rs-latest-${target}.tar.gz"
    else
        echo "https://github.com/${REPO}/releases/download/${tag}/rgaa-rs-${tag}-${target}.tar.gz"
    fi
}

download_and_install() {
    local platform="$1"
    local tmpdir

    ensure_dep "curl" "brew install curl (macOS) or apt install curl (Linux)"

    tmpdir=$(mktemp -d)
    trap 'if [ -n "${tmpdir:-}" ]; then rm -rf "$tmpdir"; fi' EXIT

    local url
    url=$(get_release_url "$platform" "$RELEASE_TAG")

    info "Downloading rgaa for ${platform}..."
    info "  URL: ${url}"

    if ! curl -fSL --progress-bar -o "${tmpdir}/rgaa.tar.gz" "$url"; then
        die "Download failed. Check your network and try again.
     URL: ${url}
     If this is a fresh release, binaries may not be uploaded yet.
     Try: install.sh --build"
    fi

    # The release publishes <archive>.sha256 (sha256sum format). Refuse anything that
    # does not match it: this is also what catches a truncated download.
    if ! curl -fsSL -o "${tmpdir}/rgaa.tar.gz.sha256" "${url}.sha256"; then
        die "Could not fetch ${url}.sha256; refusing to install an unverified archive.
     Try: install.sh --build"
    fi
    local want got
    want=$(awk '{print $1}' "${tmpdir}/rgaa.tar.gz.sha256")
    if ! got=$(sha256_of "${tmpdir}/rgaa.tar.gz"); then
        die "Neither sha256sum nor shasum found; cannot verify the download."
    fi
    if [[ -z "$want" || "$want" != "$got" ]]; then
        die "Checksum mismatch for rgaa: want ${want:-<empty>}, got ${got}. Refusing to install."
    fi
    ok "rgaa checksum verified"

    info "Extracting..."
    mkdir -p "$INSTALL_DIR"
    tar -xzf "${tmpdir}/rgaa.tar.gz" -C "$INSTALL_DIR"

    # Make binaries executable
    chmod +x "${INSTALL_DIR}/rgaa" 2>/dev/null || true
    chmod +x "${INSTALL_DIR}/rgaa-mcp" 2>/dev/null || true
    chmod +x "${INSTALL_DIR}/rgaa-mcp-http" 2>/dev/null || true
    chmod +x "${INSTALL_DIR}/rgaa-cli" 2>/dev/null || true
    chmod +x "${INSTALL_DIR}/rgaa-api" 2>/dev/null || true
    chmod +x "${INSTALL_DIR}/obscura" 2>/dev/null || true
    chmod +x "${INSTALL_DIR}/obscura-worker" 2>/dev/null || true

    ok "Binaries installed to ${INSTALL_DIR}"
}

# ── Obscura browser substrate (upstream, per-platform) ──────────────────────
# Upstream ships default-render + stealth + no-render variants for
# linux/macOS (x86_64/aarch64) and Windows. We pin the default-render variant.
# Maps install.sh platform names to upstream asset names.
obscura_asset_for() {
    case "$1" in
        linux-x86_64)   echo "obscura-x86_64-linux.tar.gz" ;;
        linux-aarch64)  echo "obscura-aarch64-linux.tar.gz" ;;
        darwin-x86_64)  echo "obscura-x86_64-macos.tar.gz" ;;
        darwin-aarch64) echo "obscura-aarch64-macos.tar.gz" ;;
        *)              return 1 ;;
    esac
}

# SHA-256 of each pinned upstream asset. Regenerate on every OBSCURA_VERSION
# bump (an asset whose digest is unknown is refused, not installed blindly):
#
#   gh api repos/${OBSCURA_REPO}/releases/tags/v${OBSCURA_VERSION} \
#     --jq '.assets[] | "\(.name)  \(.digest)"'
obscura_sha256_for() {
    case "$1" in
        obscura-x86_64-linux.tar.gz)   echo "757e7b597ba5cdd53af9fc701e0a9b80f0a8d788f545d4f82ec9ad32db77f000" ;;
        obscura-aarch64-linux.tar.gz)  echo "d9ba3719c2442a227567d7664b5505b38ab68236f3f5388884eee2e27f55db28" ;;
        obscura-x86_64-macos.tar.gz)   echo "91b1b5e1f581e7572bdffd289195ad112cd5cf33069019e892b251c099bef015" ;;
        obscura-aarch64-macos.tar.gz)  echo "456210fe48e77324a064477fe450452a58709940a50e71678ae6638a3e5095ec" ;;
        *)                             return 1 ;;
    esac
}

# Portable sha256: coreutils on Linux, BSD `shasum` on macOS.
sha256_of() {
    if command -v sha256sum &>/dev/null; then
        sha256sum "$1" | awk '{print $1}'
    elif command -v shasum &>/dev/null; then
        shasum -a 256 "$1" | awk '{print $1}'
    else
        return 1
    fi
}

install_obscura() {
    local platform="$1"

    local asset
    if ! asset=$(obscura_asset_for "$platform"); then
        warn "obscura has no prebuilt binary for ${platform}; browser automation unavailable."
        return
    fi

    # Skip if pinned version already installed
    if [[ -x "${INSTALL_DIR}/obscura" ]] \
        && obscura_reports_pinned "$("${INSTALL_DIR}/obscura" --version 2>/dev/null)"; then
        ok "obscura ${OBSCURA_VERSION} already installed"
        return
    fi

    local url="https://github.com/${OBSCURA_REPO}/releases/download/v${OBSCURA_VERSION}/${asset}"
    local tmpdir
    tmpdir=$(mktemp -d)
    trap 'if [ -n "${tmpdir:-}" ]; then rm -rf "$tmpdir"; fi' EXIT

    # Refuse to install an asset we have no pinned digest for: a missing entry
    # means the version was bumped without regenerating the table, and silently
    # extracting an unverified browser engine is worse than failing here.
    local want
    if ! want=$(obscura_sha256_for "$asset"); then
        die "No pinned sha256 for '${asset}' (obscura ${OBSCURA_VERSION}). Regenerate obscura_sha256_for."
    fi

    info "Downloading obscura ${OBSCURA_VERSION}..."
    if ! curl -fSL --progress-bar -o "${tmpdir}/obscura.tar.gz" "$url"; then
        warn "obscura download failed (${url}); browser automation unavailable."
        return
    fi

    local got
    if ! got=$(sha256_of "${tmpdir}/obscura.tar.gz"); then
        die "Neither sha256sum nor shasum found; cannot verify the obscura download."
    fi
    if [[ "$got" != "$want" ]]; then
        die "obscura checksum mismatch for ${asset}:
  want ${want}
  got  ${got}
Refusing to install. Either the pinned digest is stale or the download was tampered with."
    fi
    ok "obscura checksum verified (${asset})"

    tar -xzf "${tmpdir}/obscura.tar.gz" -C "$INSTALL_DIR"
    chmod +x "${INSTALL_DIR}/obscura" 2>/dev/null || true
    chmod +x "${INSTALL_DIR}/obscura-worker" 2>/dev/null || true
    ok "obscura installed to ${INSTALL_DIR}"
}

# ── Build from source ─────────────────────────────────────────────────────────

build_from_source() {
    local repo_dir

    ensure_dep "git" "brew install git (macOS) or apt install git (Linux)"

    # Install Rust if missing
    if ! check_dep "cargo"; then
        info "Installing Rust toolchain..."
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
        source "${HOME}/.cargo/env"
        ok "Rust installed: $(rustc --version)"
    fi

    # Clone or use existing repo
    if [[ -d "rgaa-rs" ]] && [[ -f "rgaa-rs/Cargo.toml" ]]; then
        repo_dir="."
        info "Building from local source..."
    else
        repo_dir=$(mktemp -d)
        info "Cloning repository..."
        git clone --depth 1 "https://github.com/${REPO}.git" "${repo_dir}/repo"
        repo_dir="${repo_dir}/repo"
    fi

    # Build only the 4 shipped bins (workspace also carries dev-only crates).
    info "Building rgaa-rs (this may take a few minutes)..."
    # The release profile links with fat LTO; four of those links in parallel
    # were OOM-killed on a 32 GB box. Default to one job per ~8 GB available.
    local jobs="${CARGO_BUILD_JOBS:-}"
    if [[ -z "$jobs" && -r /proc/meminfo ]]; then
        local avail_kb
        avail_kb=$(awk '/MemAvailable/ {print $2}' /proc/meminfo)
        jobs=$(( avail_kb / (8 * 1024 * 1024) ))
        (( jobs < 1 )) && jobs=1
        info "Building with ${jobs} parallel job(s) (set CARGO_BUILD_JOBS to override)"
    fi
    (cd "${repo_dir}/rgaa-rs" && CARGO_BUILD_JOBS="${jobs:-}" cargo build --release -p rgaa-tui -p rgaa-cli -p rgaa-api -p rgaa-mcp)

    # Install binaries
    mkdir -p "$INSTALL_DIR"
    local binaries=("rgaa" "rgaa-mcp" "rgaa-cli" "rgaa-api")
    for bin in "${binaries[@]}"; do
        local src="${repo_dir}/rgaa-rs/target/release/${bin}"
        if [[ -f "$src" ]]; then
            cp "$src" "${INSTALL_DIR}/${bin}"
            chmod +x "${INSTALL_DIR}/${bin}"
            ok "Installed ${bin}"
        else
            warn "Binary not found: ${src}"
        fi
    done

    install_obscura "$(detect_platform)"
    # install_obscura only warns on failure (download error, or no prebuilt
    # asset for this platform), so verify_obscura_version's own missing-binary
    # case would also just warn and let this report success. The obscura
    # substrate is required for browser automation, and start_server now
    # rejects a missing/drifted binary at runtime, so treat it as required
    # here too instead of shipping a build that can't run.
    if [[ -x "${INSTALL_DIR}/obscura" ]]; then
        verify_obscura_version
    else
        die "obscura substrate could not be installed; browser automation would be unavailable.
     Re-run 'install.sh --build' once the download succeeds, or install obscura manually to ${INSTALL_DIR}/obscura."
    fi

    ok "Build complete. Binaries in ${INSTALL_DIR}"
}

# ── Claude Code plugin setup ──────────────────────────────────────────────────

install_plugin() {
    # Installs before this one dropped a symlink or a copy under
    # ~/.claude/plugins/. Claude Code never loaded plugins from there (it loads
    # them from marketplaces), so remove both leftovers.
    local dir
    for dir in "$PLUGIN_DIR" "$LEGACY_PLUGIN_DIR"; do
        if [[ -L "$dir" ]]; then
            rm -f "$dir" && info "Removed unused plugin link: ${dir}"
        elif [[ -d "$dir" ]]; then
            rm -rf "$dir" && info "Removed unused plugin copy: ${dir}"
        fi
    done

    install_claude_code
    install_claude_desktop
}

# Claude Code: register this repository as a plugin marketplace, install the
# plugin at user scope (its .mcp.json brings rgaa-mcp along), and fall back to
# a user-scope MCP registration when the plugin cannot be installed.
install_claude_code() {
    if ! check_dep claude; then
        warn "Claude Code CLI not found; skipping Claude Code setup."
        warn "  After installing it: claude plugin marketplace add ${REPO}"
        warn "                       claude plugin install ${CLAUDE_PLUGIN_ID} --scope user"
        return 0
    fi

    info "Installing Claude Code plugin..."
    local script_dir marketplace_src
    script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    # A checkout installs what it holds; `curl | bash` installs from GitHub.
    if [[ -f "${script_dir}/.claude-plugin/marketplace.json" ]]; then
        marketplace_src="$script_dir"
    else
        marketplace_src="$REPO"
    fi

    if claude plugin marketplace add "$marketplace_src" >/dev/null 2>&1 \
        || claude plugin marketplace update "$CLAUDE_MARKETPLACE" >/dev/null 2>&1; then
        ok "Marketplace ${CLAUDE_MARKETPLACE} registered (${marketplace_src})"
    else
        warn "Could not register the ${CLAUDE_MARKETPLACE} marketplace from ${marketplace_src}."
    fi

    if claude plugin install "$CLAUDE_PLUGIN_ID" --scope user >/dev/null 2>&1 \
        || claude plugin list 2>/dev/null | grep -q "$CLAUDE_PLUGIN_ID"; then
        ok "Claude Code plugin installed: ${CLAUDE_PLUGIN_ID} (user scope)"
        # The plugin declares rgaa-mcp itself; a second user-scope entry would
        # run two copies of the same server.
        claude mcp remove rgaa-mcp --scope user >/dev/null 2>&1 || true
    else
        warn "Plugin install failed; registering rgaa-mcp alone (user scope)."
        claude mcp remove rgaa-mcp --scope user >/dev/null 2>&1 || true
        if claude mcp add rgaa-mcp --scope user \
            -e "RGAA_OBSCURA_BIN=${INSTALL_DIR}/obscura" -- "${INSTALL_DIR}/rgaa-mcp" >/dev/null 2>&1; then
            ok "Claude Code MCP server registered: rgaa-mcp"
        else
            warn "Could not register rgaa-mcp with Claude Code."
        fi
    fi
}

# Where Claude Desktop keeps its MCP servers, per OS. Empty when unknown.
claude_desktop_config_path() {
    case "$(uname -s)" in
        Darwin*) echo "${HOME}/Library/Application Support/Claude/claude_desktop_config.json" ;;
        Linux*)  echo "${XDG_CONFIG_HOME:-${HOME}/.config}/Claude/claude_desktop_config.json" ;;
        MINGW*|MSYS*|CYGWIN*) [[ -n "${APPDATA:-}" ]] && echo "${APPDATA}/Claude/claude_desktop_config.json" ;;
    esac
}

# Claude Desktop: merge an `rgaa-mcp` entry into claude_desktop_config.json.
# Desktop starts servers with no shell PATH and no project directory, hence the
# absolute binary path and the user-wide `.env` configuration the server reads.
install_claude_desktop() {
    local config
    config="$(claude_desktop_config_path)"
    if [[ -z "$config" || ! -d "$(dirname "$config")" ]]; then
        info "Claude Desktop not detected; skipping its MCP setup."
        return 0
    fi
    if ! check_dep python3; then
        warn "python3 is required to update ${config}; skipping Claude Desktop."
        return 0
    fi
    if DESKTOP_CONFIG="$config" RGAA_MCP_BIN="${INSTALL_DIR}/rgaa-mcp" \
        RGAA_OBSCURA_BIN="${INSTALL_DIR}/obscura" DESKTOP_ACTION=add python3 - <<'PY'
import json, os
from pathlib import Path
path = Path(os.environ["DESKTOP_CONFIG"])
data = json.loads(path.read_text() or "{}") if path.exists() else {}
servers = data.setdefault("mcpServers", {})
if os.environ["DESKTOP_ACTION"] == "add":
    servers["rgaa-mcp"] = {
        "command": os.environ["RGAA_MCP_BIN"],
        "env": {"RGAA_OBSCURA_BIN": os.environ["RGAA_OBSCURA_BIN"]},
    }
else:
    servers.pop("rgaa-mcp", None)
tmp = path.with_suffix(".tmp")
tmp.write_text(json.dumps(data, indent=2) + "\n")
tmp.replace(path)
PY
    then
        ok "Claude Desktop MCP server registered in ${config} (restart Claude Desktop)"
    else
        warn "Could not update ${config}; check its JSON syntax and write permissions, then retry."
    fi
}

remove_claude_desktop() {
    local config
    config="$(claude_desktop_config_path)"
    [[ -n "$config" && -f "$config" ]] && check_dep python3 || return 0
    DESKTOP_CONFIG="$config" RGAA_MCP_BIN="" RGAA_OBSCURA_BIN="" DESKTOP_ACTION=remove python3 - <<'PY' \
        && ok "Removed rgaa-mcp from ${config}"
import json, os
from pathlib import Path
path = Path(os.environ["DESKTOP_CONFIG"])
data = json.loads(path.read_text() or "{}")
data.get("mcpServers", {}).pop("rgaa-mcp", None)
path.write_text(json.dumps(data, indent=2) + "\n")
PY
}

# User-wide settings read by rgaa-cli, rgaa (TUI) and rgaa-mcp when the
# working directory has no .env of its own — the case for Claude Desktop.
create_user_env() {
    local dir="${XDG_CONFIG_HOME:-${HOME}/.config}/rgaa"
    local env_file="${dir}/.env"
    if [[ -f "$env_file" ]]; then
        if ! install -d -m 700 "$dir"; then
            warn "Could not enforce mode 700 on ${dir}; the server may reject its existing settings."
            return 0
        fi
        ok "User settings exist: ${env_file}"
        return 0
    fi
    install -d -m 700 "$dir"
    local script_dir
    script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    if [[ -f "${script_dir}/.env.example" ]]; then
        cp "${script_dir}/.env.example" "$env_file"
    elif ! curl -fsSL "https://raw.githubusercontent.com/${REPO}/master/.env.example" -o "$env_file"; then
        warn "Could not fetch .env.example; create ${env_file} yourself."
        return 0
    fi
    chmod 600 "$env_file"
    ok "User settings created: ${env_file} (set your LLM provider and key there)"
}

# ── Codex plugin setup ────────────────────────────────────────────────────────

codex_config() {
    CODEX_CONFIG_ACTION="$1" \
    CODEX_CONFIG_FILE="${CODEX_HOME_DIR}/config.toml" \
    CODEX_MARKETPLACE_PATH="$CODEX_MARKETPLACE_DIR" \
    CODEX_MARKETPLACE_NAME="$CODEX_MARKETPLACE_NAME" \
    CODEX_PLUGIN_NAME="$CODEX_PLUGIN_NAME" \
    python3 - <<'PY'
import json
import os
from pathlib import Path

try:
    import tomllib
except ImportError:
    import tomli as tomllib

config = Path(os.environ["CODEX_CONFIG_FILE"])
text = config.read_text(encoding="utf-8") if config.exists() else ""
data = tomllib.loads(text)
marketplace = os.environ["CODEX_MARKETPLACE_NAME"]
plugin = f'{os.environ["CODEX_PLUGIN_NAME"]}@{marketplace}'
action = os.environ["CODEX_CONFIG_ACTION"]
if action == "remove" and not config.exists():
    raise SystemExit(0)
if action == "verify":
    registered = data.get("plugins", {}).get(plugin, {}).get("enabled") is True
    source = data.get("marketplaces", {}).get(marketplace, {})
    registered = registered and source.get("source_type") == "local"
    registered = registered and source.get("source") == os.environ["CODEX_MARKETPLACE_PATH"]
    raise SystemExit(0 if registered else 1)

kept = []
skip = False
prefix = []
targets = [("marketplaces", marketplace), ("plugins", plugin)]
for line in text.splitlines():
    prefix.append(line)
    if line.lstrip().startswith("["):
        try:
            header = tomllib.loads(line)
            # A header-shaped line inside a multiline value is not a table.
            tomllib.loads("\n".join(prefix))
        except tomllib.TOMLDecodeError:
            pass
        else:
            skip = any(header == {root: {key: {}}} for root, key in targets)
    if not skip:
        kept.append(line)

result = "\n".join(kept).rstrip() + "\n"
if action == "register":
    block = [
        f'[marketplaces.{marketplace}]',
        'source_type = "local"',
        f'source = {json.dumps(os.environ["CODEX_MARKETPLACE_PATH"])}',
        "",
        f'[plugins.{json.dumps(plugin)}]',
        "enabled = true",
    ]
    result += "\n" + "\n".join(block) + "\n"
# Validate before touching the existing configuration.
tomllib.loads(result)
config.parent.mkdir(parents=True, exist_ok=True)
config.write_text(result, encoding="utf-8")
PY
}

codex_config_available() {
    command -v python3 &>/dev/null && \
        python3 -c 'import importlib.util; raise SystemExit(0 if importlib.util.find_spec("tomllib") or importlib.util.find_spec("tomli") else 1)'
}

configure_codex_plugin() {
    codex_config register || return 1
    ok "Codex plugin registered and enabled in ${CODEX_HOME_DIR}/config.toml"
}

install_codex_plugin() {
    if ! codex_config_available; then
        warn "Codex integration incomplete: python3 with tomllib (Python 3.11+) or tomli is required; skipped installation."
        return
    fi

    local script_dir plugin_source fetched_root="" repo_root=""
    script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    plugin_source="${script_dir}/rgaa-rs/plugins/rgaa-codex"

    if [[ ! -d "$plugin_source" ]]; then
        plugin_source="$(pwd)/rgaa-rs/plugins/rgaa-codex"
    fi
    if [[ ! -d "$plugin_source" ]]; then
        info "Fetching Codex plugin from GitHub (${PLUGIN_REF})..."
        local codextmp
        codextmp="$(mktemp -d)"
        if curl -fSL -o "${codextmp}/repo.tar.gz" "https://codeload.github.com/${REPO}/tar.gz/${PLUGIN_REF}"; then
            tar -xzf "${codextmp}/repo.tar.gz" -C "$codextmp"
            repo_root="$(find "$codextmp" -maxdepth 1 -mindepth 1 -type d -name 'Holo-RGAA-*' | head -1)"
            if [[ -n "$repo_root" && -d "${repo_root}/rgaa-rs/plugins/rgaa-codex" ]]; then
                plugin_source="${repo_root}/rgaa-rs/plugins/rgaa-codex"
                fetched_root="$codextmp"
            fi
        fi
        if [[ -z "$fetched_root" ]]; then
            rm -rf "$codextmp"
            warn "Codex plugin package unavailable; continuing without Codex integration."
            return
        fi
    fi

    local package_dir="${CODEX_MARKETPLACE_DIR}/rgaa-rs/plugins/rgaa-codex"
    rm -rf "$CODEX_MARKETPLACE_DIR"
    mkdir -p "$(dirname "$package_dir")" "${CODEX_MARKETPLACE_DIR}/.agents/plugins"
    cp -R "$plugin_source" "$package_dir"

    if command -v python3 &>/dev/null; then
        CODEX_MCP_FILE="${package_dir}/.mcp.json" \
        RGAA_MCP_BIN="${INSTALL_DIR}/rgaa-mcp" \
        RGAA_OBSCURA_BIN="${INSTALL_DIR}/obscura" \
        python3 - <<'PY'
import json
import os
from pathlib import Path

path = Path(os.environ["CODEX_MCP_FILE"])
config = json.loads(path.read_text(encoding="utf-8"))
servers = config.setdefault("mcpServers", {})
server = servers.get("rgaa-mcp", {"type": "stdio"})
server["command"] = os.environ["RGAA_MCP_BIN"]
server.setdefault("type", "stdio")
server["env"] = {**server.get("env", {}), "RGAA_OBSCURA_BIN": os.environ["RGAA_OBSCURA_BIN"]}
servers["rgaa-mcp"] = server
path.write_text(json.dumps(config, indent=2) + "\n", encoding="utf-8")
PY
    fi

    local marketplace_manifest="${script_dir}/.agents/plugins/marketplace.json"
    if [[ ! -f "$marketplace_manifest" && -n "$repo_root" ]]; then
        marketplace_manifest="${repo_root}/.agents/plugins/marketplace.json"
    fi
    if [[ -f "$marketplace_manifest" ]]; then
        cp "$marketplace_manifest" "${CODEX_MARKETPLACE_DIR}/.agents/plugins/marketplace.json"
    else
        cat > "${CODEX_MARKETPLACE_DIR}/.agents/plugins/marketplace.json" <<'JSON_EOF'
{
  "name": "holo-rgaa-codex",
  "interface": { "displayName": "Holo RGAA Codex" },
  "plugins": [{
    "name": "rgaa-accessibility-codex",
    "source": { "source": "local", "path": "./rgaa-rs/plugins/rgaa-codex" },
    "policy": { "installation": "AVAILABLE", "authentication": "ON_INSTALL" },
    "category": "Accessibility"
  }]
}
JSON_EOF
    fi

    if [[ -n "$fetched_root" ]]; then rm -rf "$fetched_root"; fi
    local cache_dir="${CODEX_HOME_DIR}/plugins/cache/${CODEX_MARKETPLACE_NAME}/${CODEX_PLUGIN_NAME}/local"
    mkdir -p "$(dirname "$cache_dir")"
    rm -rf "$cache_dir"
    cp -R "$package_dir" "$cache_dir"
    configure_codex_plugin
    ok "Codex plugin installed: ${package_dir}"
}

# ── Default config ────────────────────────────────────────────────────────────

create_default_config() {
    if [[ -f "${CONFIG_DIR}/config.yaml" ]]; then
        ok "Config exists: ${CONFIG_DIR}/config.yaml"
        return
    fi

    info "Creating default config..."
    mkdir -p "$CONFIG_DIR"
    cat > "${CONFIG_DIR}/config.yaml" <<'CFG_EOF'
url_profiles:
  default:
    url: https://example.test
    viewport: desktop

viewport_profiles:
  desktop:
    width: 1000
    height: 1080
  mobile:
    width: 375
    height: 812

guided_tests: []

standards:
  - wcag
  - rgai

policy:
  min_compliance: 80.0
  required_criteria: []

evidence_dir: .rgaa/evidence
remote_endpoint: null
upload_consent: false
CFG_EOF
    ok "Default config created: ${CONFIG_DIR}/config.yaml"
}

# ── Verification ──────────────────────────────────────────────────────────────

# Portable timeout: python3 first (deterministic stdin forwarding, no bash
# backgrounding quirks), then GNU timeout / Homebrew gtimeout, then a bash
# fallback loop. Contract: child's exit code, or 124 when it had to be
# killed. python3 ships with macOS runners and is present on Linux runners.
probe_with_timeout() {
    local secs="$1"; shift
    if command -v python3 &>/dev/null; then
        PY_SECS="$secs" python3 -c '
import os, subprocess, sys
secs = int(os.environ["PY_SECS"])
data = sys.stdin.buffer.read()
p = subprocess.Popen(sys.argv[1:], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL)
try:
    p.communicate(data, timeout=secs)
    sys.exit(p.returncode if p.returncode is not None else 1)
except subprocess.TimeoutExpired:
    p.kill()
    p.wait()
    sys.exit(124)
' "$@"
        return $?
    fi
    if command -v timeout &>/dev/null; then
        timeout "$secs" "$@"
        return $?
    fi
    if command -v gtimeout &>/dev/null; then
        gtimeout "$secs" "$@"
        return $?
    fi
    "$@" & local pid=$!
    local waited=0
    while kill -0 "$pid" 2>/dev/null && [ "$waited" -lt "$secs" ]; do
        sleep 1
        waited=$((waited + 1))
    done
    if kill -0 "$pid" 2>/dev/null; then
        kill "$pid" 2>/dev/null
        wait "$pid" 2>/dev/null
        return 124
    fi
    wait "$pid" 2>/dev/null
    return $?
}

verify_install() {
    info "Verifying installation..."
    local failures=0

    # Check binaries
    for bin in rgaa rgaa-mcp rgaa-cli rgaa-api; do
        if [[ -x "${INSTALL_DIR}/${bin}" ]] || command -v "$bin" &>/dev/null; then
            ok "  ${bin}: found"
        else
            err "  ${bin}: NOT FOUND"
            failures=$((failures + 1))
        fi
    done

    # Version/help gates: only rgaa and rgaa-cli implement --version today.
    for bin in rgaa rgaa-cli; do
        "${INSTALL_DIR}/${bin}" --version >/dev/null 2>&1 \
            || { err "  ${bin}: --version failed"; failures=$((failures + 1)); }
    done
    for bin in rgaa-api rgaa-mcp; do
        "${INSTALL_DIR}/${bin}" --help >/dev/null 2>&1 \
            || { err "  ${bin}: --help failed"; failures=$((failures + 1)); }
    done
    # MCP stdio probe: exit 124 means `timeout` killed an idle healthy server,
    # exit 0 means it answered and shut down cleanly on EOF. Both are healthy.
    # set +e around this: under `set -e` above, a non-zero (expected: 124)
    # from the pipeline would abort the script before we get to check it.
    local mcp_probe_status
    local mcp_probe_log
    mcp_probe_log="$(mktemp)"
    set +e
    # Complete minimal handshake: initialize + initialized notification,
    # then EOF. A clean shutdown (0) or an idle kill (124) both mean healthy.
    printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"install-verify","version":"0.0.0"}}}' '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
        | probe_with_timeout 15 "${INSTALL_DIR}/rgaa-mcp" >/dev/null 2>"$mcp_probe_log"
    mcp_probe_status=$?
    set -e
    if [[ $mcp_probe_status -ne 124 && $mcp_probe_status -ne 0 ]]; then
        err "  rgaa-mcp: stdio start probe failed (status=$mcp_probe_status)"
        err "  server stderr (tail):"
        tail -n 5 "$mcp_probe_log" | sed 's/^/    /' || true
        failures=$((failures + 1));
    fi
    rm -f "$mcp_probe_log"

    # Check obscura
    if [[ -x "${INSTALL_DIR}/obscura" ]] || command -v obscura &>/dev/null; then
        ok "  obscura: found"
        verify_obscura_version
    else
        warn "  obscura: NOT FOUND (browser automation unavailable)"
    fi

    # Check PATH
    if echo "$PATH" | tr ':' '\n' | grep -qx "$INSTALL_DIR"; then
        ok "  PATH includes ${INSTALL_DIR}"
    else
        warn "  ${INSTALL_DIR} is NOT in your PATH"
        warn "  Add to your shell profile:"
        warn "    export PATH=\"${INSTALL_DIR}:\$PATH\""
    fi

# Check Claude Code and Codex plugins
    if check_dep claude && claude plugin list 2>/dev/null | grep -q "$CLAUDE_PLUGIN_ID"; then
        ok "  Claude Code plugin: ${CLAUDE_PLUGIN_ID}"
    elif check_dep claude && claude mcp get rgaa-mcp >/dev/null 2>&1; then
        ok "  Claude Code: rgaa-mcp registered (plugin not installed)"
    else
        warn "  Claude Code: plugin not installed"
    fi
    local desktop_config
    desktop_config="$(claude_desktop_config_path)"
    if [[ -n "$desktop_config" && -f "$desktop_config" ]] && grep -q '"rgaa-mcp"' "$desktop_config"; then
        ok "  Claude Desktop: rgaa-mcp registered"
    fi

    if [[ -d "${CODEX_MARKETPLACE_DIR}/rgaa-rs/plugins/rgaa-codex" && \
          -d "${CODEX_HOME_DIR}/plugins/cache/${CODEX_MARKETPLACE_NAME}/${CODEX_PLUGIN_NAME}/local" ]]; then
        if codex_config_available && codex_config verify; then
            ok "  Codex plugin: installed"
        else
            warn "  Codex plugin: incomplete (registration missing, disabled, invalid, or unverifiable)"
        fi
    else
        warn "  Codex plugin: not installed"
    fi

    if [[ $failures -gt 0 ]]; then
        err "Installation incomplete. ${failures} required component(s) missing."
        return 1
    fi

    echo ""
    echo -e "${GREEN}${BOLD}Installation complete!${NC}"
    echo ""
    echo "  Binaries:  ${INSTALL_DIR}/"
    echo "  Plugin:    ${CLAUDE_PLUGIN_ID} (claude plugin list)"
    echo "  Codex:     ${CODEX_MARKETPLACE_DIR}"
    echo "  Settings:  ${XDG_CONFIG_HOME:-${HOME}/.config}/rgaa/.env"
    echo "  Config:    ${CONFIG_DIR}/config.yaml"
    echo ""
    echo "  Next steps:"
    echo "    1. Ensure ${INSTALL_DIR} is in your PATH"
    echo "    2. Restart Claude Code and Codex to load the plugins and MCP server"
    echo "    3. Configure the LLM for AI-assisted evaluation"
    # Fetched from the default branch rather than ${RELEASE_TAG}: the installer
    # is normally run straight off a URL with no repository checkout, so there
    # is no local .env.example to copy.
    echo "       curl -fsSL https://raw.githubusercontent.com/${REPO}/master/.env.example -o .env"
    echo "       then set MYIA_API_KEY in .env (default model: swift-1.5-27b)"
    echo "       providers: myia, openai, openrouter, groq, mistral, ollama, custom, ..."
    echo ""
    echo "  Quick test:"
    echo "    rgaa-cli analyze --url https://example.com"
    echo ""
}

# ── Uninstall ─────────────────────────────────────────────────────────────────

uninstall() {
    info "Uninstalling rgaa-rs..."

    rm -f "${INSTALL_DIR}/rgaa" && ok "Removed rgaa (TUI)"
    rm -f "${INSTALL_DIR}/rgaa-mcp" && ok "Removed rgaa-mcp"
    rm -f "${INSTALL_DIR}/rgaa-mcp-http" && ok "Removed rgaa-mcp-http"
    rm -f "${INSTALL_DIR}/rgaa-cli" && ok "Removed rgaa-cli"
    rm -f "${INSTALL_DIR}/rgaa-api" && ok "Removed rgaa-api"
    rm -f "${INSTALL_DIR}/obscura" && ok "Removed obscura"
    rm -f "${INSTALL_DIR}/obscura-worker" && ok "Removed obscura-worker"
    # `rm -f` alone left a copied (non-symlink) plugin tree behind: install.sh
    # copies rather than symlinks whenever it fetched the tree from GitHub.
    for dir in "$PLUGIN_DIR" "$LEGACY_PLUGIN_DIR"; do
        if [[ -L "$dir" ]]; then
            rm -f "$dir" && ok "Removed Claude Code plugin ($(basename "$dir"))"
        elif [[ -d "$dir" ]]; then
            rm -rf "$dir" && ok "Removed Claude Code plugin ($(basename "$dir"))"
        fi
    done

    if [[ -d "$CODEX_MARKETPLACE_DIR" ]]; then
        rm -rf "$CODEX_MARKETPLACE_DIR"
        ok "Removed Codex plugin marketplace (${CODEX_MARKETPLACE_DIR})"
    fi
    local cache_dir="${CODEX_HOME_DIR}/plugins/cache/${CODEX_MARKETPLACE_NAME}/${CODEX_PLUGIN_NAME}"
    if [[ -d "$cache_dir" ]]; then
        rm -rf "$cache_dir"
        ok "Removed Codex plugin cache (${cache_dir})"
    fi
    if codex_config_available; then
        codex_config remove || return 1
        ok "Removed Codex plugin registration from ${CODEX_HOME_DIR}/config.toml"
    else
        warn "Codex registration removal incomplete: python3 with tomllib or tomli is required."
    fi

    if check_dep claude; then
        claude plugin uninstall "$CLAUDE_PLUGIN_ID" --scope user >/dev/null 2>&1 \
            && ok "Removed Claude Code plugin ${CLAUDE_PLUGIN_ID}"
        claude mcp remove rgaa-mcp --scope user >/dev/null 2>&1 \
            && ok "Removed rgaa-mcp from Claude Code"
    fi
    remove_claude_desktop

    # Legacy MCP config entry (never read by Claude Code)
    if [[ -f "$MCP_CONFIG" ]] && command -v jq &>/dev/null; then
        jq 'del(.mcpServers["rgaa-mcp"])' "$MCP_CONFIG" > "${MCP_CONFIG}.tmp" \
            && mv "${MCP_CONFIG}.tmp" "$MCP_CONFIG"
        ok "Removed MCP server from ${MCP_CONFIG}"
    fi

    ok "Uninstall complete."
    echo "  Config files in ${CONFIG_DIR}/ were preserved."
    echo "  To remove: rm -rf ${CONFIG_DIR}"
}

# ── Help ──────────────────────────────────────────────────────────────────────

usage() {
    cat <<EOF
rgaa-rs installer

Usage:
  install.sh              Install pre-built binaries (fastest)
  install.sh --build      Build from source (requires Rust)
  install.sh --uninstall  Remove installed files
  install.sh --help       Show this help

Environment variables:
  RGAA_VERSION          Release tag to install (default: latest)
  RGAA_INSTALL_DIR      Install directory (default: ~/.local/bin)

Examples:
  curl -sSL https://raw.githubusercontent.com/jamon8888/Holo-RGAA/master/install.sh | bash
  curl -sSL .../install.sh | bash -s -- --build
  RGAA_VERSION=v0.1.0 curl -sSL .../install.sh | bash
EOF
}

# ── Main ──────────────────────────────────────────────────────────────────────

main() {
    local mode="download"

    case "${1:-}" in
        --build|-b)
            mode="build"
            ;;
        --uninstall|-u)
            uninstall
            exit 0
            ;;
        --help|-h)
            usage
            exit 0
            ;;
        "")
            mode="download"
            ;;
        *)
            die "Unknown option: $1. Use --help for usage."
            ;;
    esac

    echo -e "${BOLD}rgaa-rs installer${NC}"
    echo ""

    local platform
    platform=$(detect_platform)
    info "Platform: ${platform}"

    if [[ "$mode" == "download" ]]; then
        download_and_install "$platform"
        install_obscura "$platform"
    else
        build_from_source
    fi

    create_user_env
    install_plugin
    install_codex_plugin
    create_default_config
    verify_install
}

main "$@"
