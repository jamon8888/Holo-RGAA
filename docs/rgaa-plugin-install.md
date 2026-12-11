# RGAA Accessibility Plugin - Installation Guide

## Overview

The RGAA Accessibility Plugin provides a complete workflow for auditing, triaging, remediating, and verifying accessibility issues against the RGAA (Référentiel Général d'Amélioration de l'Accessibilité) standard.

## Prerequisites

- **Rust 1.80+** - Install from [rustup.rs](https://rustup.rs/)
- **Claude Code** - Latest version with MCP support, for the Claude plugin
- **Node.js 18+** - For the Claude plugin hooks
- **Codex desktop** - For the Codex plugin marketplace and installation

## Quick Start

### 1. Build from source

```bash
git clone https://github.com/jamon8888/Holo-RGAA.git
cd Holo-RGAA/rgaa-rs
cargo build --release
```

The binaries will be in `target/release/`:
- `rgaa-cli` - Local audit CLI
- `rgaa-mcp` - MCP server for Claude Code and Codex
- `rgaa-api` - Remote API server (optional)

### 2. Install the Claude Code plugin

The Claude Code plugin lives at `rgaa-rs/plugins/rgaa-consultant/`. The
top-level `claude-plugin/` directory this guide used to install from is a
deprecated pointer: it carries no manifest, and installing it gave you the
stale `rgaa-audit` 0.1.0 fork instead of `rgaa-accessibility` 2.0.0. Codex has a
separate package at `rgaa-rs/plugins/rgaa-codex/`.

The repository carries a marketplace manifest (`.claude-plugin/marketplace.json`),
so the plugin installs through the normal plugin commands:

```bash
# From GitHub
claude plugin marketplace add jamon8888/Holo-RGAA
claude plugin install rgaa-accessibility@holo-rgaa

# Or from this clone, for development
claude plugin marketplace add ./
claude plugin install rgaa-accessibility@holo-rgaa

# Or let the installer do it
./install.sh
```

`install.sh` sets up both Claude apps it finds:

| App | What the installer does | Where |
|---|---|---|
| Claude Code (`claude` on `PATH`) | `claude plugin marketplace add` (this checkout, or `jamon8888/Holo-RGAA` under `curl \| bash`), then `claude plugin install rgaa-accessibility@holo-rgaa --scope user`. The plugin's `.mcp.json` starts `rgaa-mcp`; if the plugin cannot install, `rgaa-mcp` alone is registered with `claude mcp add --scope user`. | `~/.claude/` |
| Claude Desktop (config folder present) | Merges an `rgaa-mcp` entry, with the absolute binary path, into `claude_desktop_config.json`; other servers and settings are kept. Restart Desktop afterwards. | macOS `~/Library/Application Support/Claude/`, Linux `~/.config/Claude/`, Windows `%APPDATA%\Claude\` |

It also creates `~/.config/rgaa/.env` (directory mode 0700, file mode 0600)
from `.env.example` when absent. See [installation.md](../installation.md#configuration-des-secrets)
for the files read by each binary, their precedence, and key rotation.

Earlier installers symlinked the plugin into `~/.claude/plugins/` and wrote
`~/.claude/mcp.json`; Claude Code reads neither. The installer now removes the
link (and the stale `rgaa-audit` copy) and `--uninstall` undoes everything
above, Desktop entry included.

Check it loaded with `claude plugin details rgaa-accessibility`, or `/plugin`
inside Claude Code: `rgaa-accessibility` should be listed, with the
`/audit-site`, `/audit-project` and `/generate-report` commands, four agents and
two hooks. `claude plugin validate rgaa-rs/plugins/rgaa-consultant` validates the
tree without installing it.

### 3. Install the Codex plugin

The Codex plugin reuses the local `rgaa-mcp` binary and provides seven skills.
Install the binary from the repository root if it is not already on `PATH`:

```bash
cargo install --path rgaa-rs/crates/rgaa-mcp
codex plugin marketplace add .
codex plugin marketplace list
```

The one-command installer also stages the plugin in a dedicated local
marketplace, registers it in `CODEX_HOME/config.toml` (or `~/.codex/config.toml`)
and enables it. Restart Codex desktop after installation. To install manually,
open Codex desktop's Plugin Directory, choose the `Holo RGAA Codex`
marketplace, and install `rgaa-accessibility-codex`. The plugin README lists
its MCP tools, skills and setup details:
[`rgaa-rs/plugins/rgaa-codex/README.md`](../rgaa-rs/plugins/rgaa-codex/README.md).

The `--uninstall` option removes this installer's Codex marketplace and its two
Codex configuration entries while leaving other Codex marketplaces and plugins
untouched.

### 4. Configure environment

Set the LLM route in `~/.config/rgaa/.env` (or a project `.env`); every
variable is documented in `.env.example`. Measured settings for Mistral Large 4
are in [llm-providers-measured.md](llm-providers-measured.md).

```bash
# Required for MyIA-assisted evaluation and remediation
export MYIA_API_KEY="your-myia-api-key"

# Optional: Remote bundle service
export REMOTE_API_KEY="your-remote-api-key"
export REMOTE_API_URL="https://your-api.example.com"

# Optional: Database for remote storage
export DATABASE_URL="postgres://localhost/rgaa"
```

### 5. Activate your licence

Without a licence, rgaa runs on the **Free** tier: static lint, plus full
audits (`analyze`) and their reports (`report`) when you bring your own model
key (`RGAA_LLM_MODE=byok`, the default once a provider key is set). This BYOK
allowance applies to local runs only (CLI, TUI, MCP stdio); the hosted HTTP
servers run on the instance's key and keep requiring a licence. Guided tests
(`igt`), remediation (`verify`, `review`, `policy`), batch and the instance's
managed model gateway (`RGAA_LLM_MODE=managed`) need **Professional** or
**Team**:

```bash
rgaa licence activate <key>          # or: --file path/to/key.txt
rgaa licence status                  # tier, status, expiry, quota
rgaa licence deactivate              # back to Free
```

The key is stored in `~/.config/rgaa/license.toml` (mode 0600). In CI or a
container, set `RGAA_LICENSE_KEY` instead (it overrides the file); in the
plugins, fill the `license_key` setting, which maps to it. Until a built-in
verification key ships, also set `RGAA_LICENSE_PUBLIC_KEYS` to the
`k4.public.…` key provided with your licence.

A command refused for licensing exits with code **4** and a French message
(e.g. « Fonctionnalité réservée à l'offre Professional … »). Local CLI and
stdio runs check the tier only; daily quotas apply to the HTTP servers.

## Usage

### Local Audit (Offline)

```bash
# Run a full accessibility audit
rgaa-cli analyze --url https://example.com

# Run guided tests
rgaa-cli igt --url https://example.com --criterion 1.1

# Generate reports
rgaa-cli report --url https://example.com --format sarif --output report.sarif
rgaa-cli report --url https://example.com --format junit --output report.xml
rgaa-cli report --url https://example.com --format markdown --output report.md

# Evaluate policy
rgaa-cli policy --baseline baseline.json --current current.json
```

### MCP Server (Claude Code)

The MCP server provides thirteen RGAA tools plus eight Compte tools that require
the agency API configuration. These are the names the server registers; call
them exactly as written:

- `analyze` - Per-criterion findings for one page, with evidence and justification
- `audit_url` - Full site audit through the orchestrator; returns a summary (`taux_global`, `etat_conformite`) plus `sampled_page_urls`
- `get_audit_result` - Retrieve a previously run audit by `audit_id`
- `list_audits` - List stored audit summaries, newest first; `limit` defaults to 50 and is clamped to 1–200, with an `offset` for pagination
- `get_test_methodology` - Official RGAA method for one test key, or `null` when it is outside RGAA 4.1.2
- `lint_static` - Static accessibility lint of HTML/JSX/TSX/Vue source: rule, severity, line/column and a fix hint, against a selectable profile (`rgaa-4.1`, `wcag-2.1-aa`, `section-508`). No browser and no build, so it suits an edit loop — a first pass over source, not a conformance verdict
- `list_analysis_plugins` - Compiled analysis plugins, their tests, models and sidecar commands
- `list_criteria` - The 106 RGAA criteria with id, title, and classification
- `remediate` - Approval-gated remediation proposals
- `run_analysis_plugin` - Run one analysis plugin and return proofs, never a status or verdict
- `source_map` - Map a browser finding back to the template that produced it: `source_location` (file, line, column, snippet) per finding. Best-effort literal match over React JSX, Vue SFC, Angular and vanilla HTML; ambiguous findings return in `unmappable` rather than guessed
- `verify_fix` - Re-verify corrected files against a reference audit (`fixed` / `remaining` / `new` / `unverified`)
- `compte_list` - Paginated agency account list (requires the agency API)
- `compte_get` - Read account status, follow-up date, and mandate presence
- `compte_create` - Create an account as a prospect
- `compte_add_asset` - Add a URL, domain, or repository
- `compte_import` - Import a bounded URL list or one-column CSV
- `compte_brief` - Assemble deterministic Markdown from structured account evidence and evaluated opportunities
- `compte_proposer_levier` - Deposit a regulatory lever proposal for human review (`rgaa leviers`)
- `compte_proposer_recherche` - Propose a 28-day Auto Research plan with a deterministic cost estimate for human review
- `compte_demander_validation` - Open a pending request for human validation
- `compte_proposer_recherche` - Propose an Auto Research plan with a deterministic cost estimate; never approves it (licence `Feature::Research`)
- `igt` - Guided keyboard test (**deprecated**: use `analyze` with `config.igt_tools: ["keyboard"]`)

`audit_url` returns a summary only. For per-criterion detail, call `analyze`
on the URLs it reports in `sampled_page_urls`.

Known limit (measured 2026-11-30): the stdio server is wired to
`NoOpStorageService`, so `get_audit_result` always returns `null` and the
per-criterion statuses of an `audit_url` run cannot be read back over MCP.
`analyze` returns only deterministic findings (axe-core and gap-fix failures,
with selector and HTML). For the full 106-criterion grid of a page, run the
same engine through `rgaa-cli audit analyze --urls-file pages.txt --format json`.

#### HTTP transport

`rgaa-mcp-http` — equivalently `rgaa mcp-server` — exposes the same twelve
tools as JSON-RPC over `POST /mcp`, with progress events on `GET /mcp/events`
(SSE). Both endpoints are authorized before a tool runs: a browser origin is
refused unless `RGAA_CORS_ORIGINS` (or `--cors-origin`) names it, and when
`RGAA_MCP_TOKEN` (or `--auth-token`) is set every request must present
`Authorization: Bearer <token>`. `GET /health` stays open. See
[plugin-integration.md](plugin-integration.md#http-transport).

### API Server (Remote)

```bash
# Start the API server
rgaa-api

# Available endpoints:
# POST /audits - Create a new audit
# GET /audits - List audits
# GET /audits/:id - Get audit details
# POST /v1/audit-bundles - Upload audit bundle (requires API key)
# GET /v1/audit-bundles - List bundles (requires API key)
# GET /v1/findings - List findings (requires API key)
# POST /v1/policy/evaluate - Evaluate policy (requires API key)
# POST /v1/batches - Start a multi-URL batch audit (requires API key)
# GET /v1/batches/:id - Batch status, per-URL progress (requires API key)
# GET /v1/batches/:id/results - Final aggregated batch results (requires API key)
#   Batches expire 24h after creation; reads return 410 afterwards.
```

## Workflow

### 1. Analyze

```bash
rgaa-cli analyze --url https://example.com
```

Produces an `AuditBundle` with findings, criteria results, and evidence.

### 2. Triage

Review findings in the generated report. Each finding has:
- Rule ID (e.g., `image-alt`)
- Criterion (e.g., `RGAA-1.1`)
- Severity (critical, serious, moderate, minor)
- Source location

### 3. Remediate

```bash
rgaa-cli remediate --finding-id f-1 --approve
```

Generates patch proposals for approved findings. Supports:
- React/Next.js
- Vue.js
- Angular

### 4. Verify

```bash
rgaa-cli verify --url https://example.com --baseline baseline.json
```

Compares current audit against baseline to verify fixes.

### 5. Report

```bash
rgaa-cli report --url https://example.com --format sarif
```

Generates compliance reports in multiple formats:
- JSON - Full audit data
- SARIF - Static analysis interchange format
- JUnit - Test results for CI
- Markdown - Human-readable report

## CI Integration

### GitHub Actions

```yaml
- name: RGAA Accessibility Audit
  run: |
    cargo build --release
    ./target/release/rgaa-cli analyze --url ${{ secrets.STAGING_URL }}
    ./target/release/rgaa-cli policy --baseline .rgaa/baseline.json --current current.json
```

### Exit Codes

- `0` - Policy passed
- `1` - Policy failed (findings found)
- `2` - Analysis error
- `3` - Configuration error

## Troubleshooting

### "Obscura binary not found"

The Obscura binary provides browser automation. If not available:
- Use the `--skip-obscura` flag for basic analysis
- Install Obscura separately for full functionality

### "MyIA API key required"

For AI-assisted remediation:
1. Get an API key for the configured MyIA endpoint
2. Set the `MYIA_API_KEY` environment variable, or `RGAA_LLM_API_KEY`
3. Use `--remote` flag when remediating

### "Database connection failed"

For remote storage:
1. Ensure PostgreSQL is running
2. Create the database: `createdb rgaa`
3. Run migrations: `cargo run -- migrate`

## Architecture

```
┌─────────────┐     ┌─────────────┐     ┌─────────────┐
│  rgaa-cli   │────▶│  rgaa-core  │────▶│  rgaa-mcp   │
│  (CLI)      │     │  (Domain)   │     │  (MCP)      │
└─────────────┘     └─────────────┘     └─────────────┘
                           │
                           ▼
                    ┌─────────────┐
                    │rgaa-remediate│
                    │  (Proposals) │
                    └─────────────┘
                           │
                           ▼
                    ┌─────────────┐
                    │  rgaa-api   │
                    │  (Remote)   │
                    └─────────────┘
```

## License

MIT
