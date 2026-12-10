# RGAA Accessibility Auditor Plugin

An AI-powered accessibility auditing plugin for Claude Cowork and Claude Code. Run full RGAA 4.1.2 compliance audits, triage findings, generate remediation proposals with source-level fixes, verify corrections, and produce defensible compliance reports.

## Who This Is For

- **Accessibility consultants** performing RGAA audits for clients
- **Developers** building French government or e-commerce sites requiring RGAA compliance
- **Product teams** needing continuous accessibility monitoring in CI/CD
- **Accessibility specialists** who need guided manual testing support

## What It Does

- **Audit** any URL or project against all 106 RGAA criteria
- **Triage** findings by severity, framework, and fix complexity
- **Remediate** with approval-gated source-level patch proposals
- **Verify** fixes with objective re-testing and evidence
- **Report** in JSON, Markdown, SARIF, JUnit, or HTML formats
- **Guided test** keyboard navigation, focus management, and visual checks

## Quick Start

### 1. Install the Plugin

This directory — `rgaa-rs/plugins/rgaa-consultant/` — is the canonical plugin
tree. There is no other: the former top-level `claude-plugin/` is a deprecated
pointer to this one.

```bash
# From the marketplace manifest in this repository
claude plugin marketplace add jamon8888/Holo-RGAA
claude plugin install rgaa-accessibility@holo-rgaa

# Or from a local clone, for development
claude plugin marketplace add ./
claude plugin install rgaa-accessibility@holo-rgaa

# Or let install.sh place it, alongside the binaries
./install.sh
```

Check it with `claude plugin details rgaa-accessibility`, or `/plugin` inside
Claude Code. `claude plugin validate rgaa-rs/plugins/rgaa-consultant` checks the
manifest, the hooks file and every skill, agent and command before you install.

### 2. Connect Your Tools

**Option A — CLI (recommended for local development)**
```bash
cargo install --path rgaa-rs/crates/rgaa-cli
```

**Option B — API Server (recommended for teams)**
```bash
cargo install --path rgaa-rs/crates/rgaa-api
# Start server
DATABASE_URL=postgres://localhost/rgaa rgaa-api
```

Configure in `.mcp.json`:
```json
{
  "mcpServers": {
    "rgaa-api": {
      "type": "http",
      "url": "http://localhost:3000"
    }
  }
}
```

### 3. Run Your First Audit

```
/audit-site
```

Claude will ask for a URL, run the full RGAA audit, and present findings with severity and compliance rate.

## Commands

| Command | Description |
|---------|-------------|
| `/audit-site` | Audit a live URL for RGAA compliance |
| `/audit-project` | Audit a local project (requires rgaa-cli) |
| `/generate-report` | Produce a formatted compliance report |
| `/remediate-visual` | Per-criterion screenshots and live-rendered AI remediation proposals (Playwright), exportable to the `rgaa-chrome` extension |

## Skills

Skills activate automatically when relevant — no need to invoke them directly.

| Skill | When It Fires |
|-------|---------------|
| `audit` | URL or project accessibility check requested |
| `triage` | Findings need prioritization and categorization |
| `remediate` | Fix proposals needed for accessibility violations |
| `verify` | Post-fix validation or re-audit requested |
| `report` | Compliance documentation or export needed |
| `onboarding` | Propose an agency offer catalogue draft from its website and supplied documents |
| `guided-test` | Manual accessibility testing (keyboard, focus, contrast) |
| `criteria` | A specific RGAA criterion needs looking up or explaining |
| `contraste` | `/rgaa:contraste` — contrast proofs from plugin `contrast` (ratio, threshold, vignette, states) |
| `daltonisme` | `/rgaa:daltonisme` — colour-vision proofs from `colorvision` (original vs simulation) |
| `images` | `/rgaa:images` — image proofs from `images` (pHash groups, alt, OCR, similarity) |
| `medias` | `/rgaa:medias` — media proofs from `media` (missing passages, Whisper transcript) |
| `mouvement` | `/rgaa:mouvement` — motion proofs from `motion` (L(t) curve, static thumbnails) |
| `langue` | `/rgaa:langue` — language proofs from `lang` |
| `structure` | `/rgaa:structure` — visual-structure proofs from `layout` |
| `pertinence` | `/rgaa:pertinence` — text-relevance proofs from `text` |
| `visual-remediation` | Screenshots of the existing site per RGAA criterion, plus several AI remediation proposals rendered side by side in Playwright/Chromium |

All eight analysis-proof skills share the same template: check
`list_analysis_plugins` first, call `run_analysis_plugin`, present the `Preuve`
values, print `rgaa models pull <plugin>` when a model is missing, and **never
write a status** (R7) — the reviewer takes the decision (D2). The `mouvement`
skill warns about photosensitive content before any replay. See `SPEC.md` and
`tests/README-eval.md`.

## MCP Server

The plugin declares `rgaa-mcp` (stdio transport), exposing **22 tools**: thirteen
RGAA tools and eight Compte tools. Its marketplace id is `rgaa-accessibility`;
`rgaa-compte` and `acces-accessibility` depend on it and share this server
process. Every accessibility skill reaches for the RGAA tools first; the `rgaa`
CLI is a fallback for when no MCP session is available, not the primary path.

| Tool | Signature | Use it for |
|------|-----------|------------|
| `analyze` | `AnalyzeRequest -> AnalyzeResponse` | Per-criterion findings for one page, with evidence and justification. |
| `audit_url` | `AuditUrlInput -> AuditUrlResult` | Whole-site audit through the orchestrator. Returns a **summary only** (`taux_global`, `etat_conformite`, `sampled_page_urls`). |
| `get_audit_result` | `GetAuditInput -> Option<AuditResultDto>` | Retrieve a previously run audit by `audit_id`. |
| `list_audits` | `ListAuditsInput -> Vec<AuditSummary>` | List stored audit summaries, newest first; `limit` defaults to 50 and is clamped to 1–200, with an `offset` for pagination. |
| `get_test_methodology` | `GetTestMethodologyRequest -> GetTestMethodologyResponse` | The official RGAA verification method for one test key (e.g. `1.2.3`), from `RGAA/methodologies.json` at the pinned upstream commit. Skills cite this instead of describing a method from memory. |
| `lint_static` | `LintStaticRequest -> LintStaticResponse` | Lint HTML, JSX/TSX or Vue **source** for missing `alt`, unlabelled form controls and nameless buttons/links — no browser, no build. Sub-millisecond per file, so it suits an edit loop. A first pass over source, **not** a conformance verdict: use `analyze` on a rendered page for that. |
| `list_analysis_plugins` | `() -> ListAnalysisPluginsResponse` | Compiled analysis plugins, their RGAA tests, required models and whether each model is cached. Call this **before** `run_analysis_plugin`; a missing model is reported as `present: false`. |
| `list_criteria` | `() -> ListCriteriaResponse` | The 106 RGAA criteria with id, title, classification. |
| `run_analysis_plugin` | `RunAnalysisPluginInput -> RunAnalysisPluginResponse` | Run one analysis plugin on a URL and return its `Preuve` values (measurements and artefacts). Returns **no status and no verdict**: a human reviewer decides (R7). |
| `remediate` | `RemediationRequest -> RemediationResponse` | Approval-gated fix proposals for a batch of issues. |
| `source_map` | `SourceMapRequest -> SourceMapResponse` | Relocate browser findings to the template that produced them: `source_location` (file, line, column, snippet) per finding. Best-effort literal match over React JSX, Vue SFC, Angular and vanilla HTML — the browser reports rendered DOM, the repository holds templates, so there is no exact inverse. Ambiguous findings come back in `unmappable` with a reason rather than a guessed location; check `confidence` and `matched_on` before editing. |
| `verify_fix` | `VerifyFixRequest -> VerifyFixResponse` | Re-verify corrected files against a reference audit: `fixed` / `remaining` / `new`, plus `unverified` for pages that could not be re-analysed. |
| `igt` | `GuidedTestRequest -> GuidedTestResponse` | **Deprecated** — prefer `analyze` with `config.igt_tools: ["keyboard"]`. |
| `compte_list` | `CompteListInput -> Json<Value>` (`limit: Option<u32>`, `offset: Option<u32>`) | List agency accounts; `limit` is 1–500 (default 100) and `offset` is at most 1,000,000 (default 0). Requires a configured Compte instance. |
| `compte_get` | `CompteGetInput -> Json<Value>` (`id: String`) | Read one account, including its status and whether a mandate is recorded. Requires a configured Compte instance. |
| `compte_create` | `CompteCreateInput -> Json<Value>` (`nom: String`) | Create an account as a prospect. Converting it to a client remains a human action. Requires a configured Compte instance. |
| `compte_add_asset` | `CompteAddAssetInput -> Json<Value>` (`compte_id: String`, `type_actif: String`, `valeur: String`) | Add a URL, domain (`domaine`) or repository (`depot`) asset to an account. Requires a configured Compte instance. |
| `compte_import` | `CompteImportInput -> Json<Value>` (`urls: Option<Vec<String>>`, `csv: Option<String>`) | Import up to 1,000 accounts from exactly one of a URL list or a one-column CSV with a `url` header. Requires a configured Compte instance. |
| `compte_brief` | `CompteBriefInput -> String` | Resolve opportunities from instance catalogue, levers and rules using caller references (`regle_id`, `actif`, `preuves`); rejects caller-supplied offer, price and validation data. Requires a configured Compte instance. |
| `compte_proposer_levier` | `CompteProposerLevierInput -> CompteProposerLevierResponse` | Deposit a pending lever proposal next to `RGAA_COMPTE_LEVIERS`; publication is the human `rgaa leviers approve` command. |
| `compte_proposer_recherche` | `CompteProposerRechercheInput -> CompteProposerRechercheResponse` | Propose an Auto Research plan from a structured site description with a deterministic cost estimate and finalized 28-day period; unknown price, status, and validation fields are rejected, and a human reviewer approves it outside MCP. |
| `compte_demander_validation` | `CompteDemanderValidationInput -> CompteDemanderValidationResponse` | Open a pending request for human validation. |
| `compte_proposer_recherche` | `CompteProposerRechercheInput -> CompteProposerRechercheResponse` | Propose an Auto Research plan with a deterministic cost estimate (`RGAA_RESEARCH_COUT_PAR_PAGE`) and the finalized 28-day period; never approves it and does not persist it yet (licence `Feature::Research`). |

The Compte tools require `RGAA_COMPTE_BASE_URL` and `RGAA_COMPTE_API_KEY` to
connect to an instance. There is deliberately no tool to create a mandate or
end follow-up: those are human actions under R12/F-CPT-2.

### MCP-first flow

`audit_url` gives the site-level verdict but no per-criterion detail. To get
both, chain the tools rather than re-running the audit:

1. `list_criteria` — once, to resolve criterion ids and classifications.
2. `audit_url` — site-level summary plus `sampled_page_urls`.
3. `analyze` — per page from `sampled_page_urls`, for findings and evidence.
4. `get_audit_result` — to re-read a completed audit instead of auditing again.
5. `remediate` — on the findings worth fixing.

Both `Manuel` and `PartiellementAutomatable` criteria surface as the single
`NeedsReview` status: watch that one status for everything needing a human.

### HTTP transport

`rgaa-mcp-http` — equivalently `rgaa mcp-server` — serves the same tool groups
as JSON-RPC over `POST /mcp`, with audit progress on `GET /mcp/events` (SSE).

Both are authorized **before** a tool runs. Cross-origin access is **denied
by default** and must be opened explicitly with `RGAA_CORS_ORIGINS`
(comma-separated origins) or `--cors-origin`; an origin outside that list
gets `403` even on a `text/plain` POST that triggers no CORS preflight.
Setting `RGAA_MCP_TOKEN` (or `--auth-token`) additionally requires
`Authorization: Bearer <token>` on every request — do set it whenever the
server is not bound to loopback. `GET /health` stays open.

### Licence (#87)

The MCP server, the REST API and the CLI share one licence, held by the
machine that runs them. Without one they run on the **Free** tier (static
lint); full audits, guided tests (`igt`) and remediation need
**Professional** or **Team**.

```bash
rgaa licence activate <key>   # stores ~/.config/rgaa/license.toml (0600)
rgaa licence status           # tier, status, expiry, grace baseline, quota
```

Or set `RGAA_LICENSE_KEY` in the server's environment (see
[CONNECTORS.md](CONNECTORS.md)). A refused tool call returns JSON-RPC
`-32002` (licence required: report the `required_tier`, do not retry) or
`-32003` (daily quota, HTTP servers only: report `retry_after`, once). A
refused CLI command exits with code `4`. Daily quotas (Free 10,
Professional 500, Team 5000 units) apply only to the HTTP servers.

## Agents

Subagents the skills delegate to for bounded, single-purpose work.

| Agent | Used by | Purpose |
|-------|---------|---------|
| `scanner` | `audit` | Run the accessibility scan and collect evidence |
| `remediation-planner` | `remediate` | Draft approval-gated source patches |
| `verification-reviewer` | `verify` | Re-audit and confirm fixes against the baseline |
| `compliance-report-writer` | `report` | Assemble the compliance report |

## Hooks

`hooks/hooks.json` registers `scripts/check-runtime.sh` on two events:

- **SessionStart** — detect the project framework (Next, React, Vue, Angular) and
  write `RGAA_FRAMEWORK` to `.rgaa/env` for the skills to read.
- **PostToolUse** on `Edit|Write|MultiEdit` — mark audit state stale for the
  edited file, so a later verify knows the baseline no longer matches the source.

## RGAA Compliance Tiers

Not all criteria are automated. The plugin reports which tier each finding belongs to:

| Tier | Count | How It's Tested |
|------|-------|-----------------|
| **Deterministe** | 77 | axe-core + gap-fix rules (fully automated) |
| **IA-Assistee** | 22+ | MyIA LLM visual evaluation (AI-assisted) |
| **Manuel** | Remaining | Guided testing protocol (human judgment) |

## Compliance Calculation

```
Taux Global = Conforme / (Conforme + Non Conforme) × 100
```

**Conformity Status:**
- **Conforme** — 100% criteria pass
- **Partiellement Conforme** — ≥50% pass
- **Non Conforme** — <50% pass

## Example Workflows

### Audit a Client Site

```
/audit-site
→ "https://client.gouv.fr"
→ Full 106-criteria audit runs
→ Taux Global: 72%
→ 77 pass, 18 fail, 11 needs review
→ Detailed findings with evidence
```

### Remediate Findings

```
Claude: "I found 5 missing alt attributes on the hero images"
Claude: → Generates diff for each
Claude: → Presents the proposal ID, hash, and approval state for each patch
→ The human reviewer generates the token with `rgaa approve --proposal <id> --hash <hash>`
→ The reviewer keeps the token and confirms approval; the agent never calculates or receives it
→ Patches applied with validation commands
```

### CI/CD Integration

```yaml
# GitHub Actions
- name: RGAA Audit
  run: |
    rgaa audit analyze --url ${{ env.AUDIT_URL }} --output audit.json
    rgaa audit policy --input audit.json
```

## Supported Standards

- **RGAA 4.1.2** — French accessibility standard (primary)
- **WCAG 2.2** — Cross-referenced
- **EN 301 549** — European accessibility standard cross-referenced

## File Structure

```
rgaa-consultant/
├── .claude-plugin/plugin.json
├── .mcp.json
├── README.md
├── CONNECTORS.md
├── SPEC.md
├── agents/
│   ├── scanner.md
│   ├── remediation-planner.md
│   ├── verification-reviewer.md
│   └── compliance-report-writer.md
├── commands/
│   ├── audit-site.md
│   ├── audit-project.md
│   └── generate-report.md
├── hooks/hooks.json
├── scripts/
│   ├── check-runtime.sh
│   └── visual/capture.mjs   # Playwright/Chromium screenshots (npm ci)
├── tests/
│   ├── plugin-contract.sh
│   ├── skills-eval.sh
│   ├── README-eval.md
│   ├── fixtures/preuves-analyse.json
│   ├── visual-capture.sh
│   └── e2e-local.sh
└── skills/
    ├── audit/
│   ├── triage/
│   ├── remediate/
│   ├── verify/
│   ├── report/
│   ├── guided-test/
│   ├── criteria/
│   ├── contraste/        # analyse P-09
│   ├── daltonisme/
│   ├── images/
│   ├── medias/
│   ├── mouvement/
│   ├── langue/
│   ├── structure/
│   ├── pertinence/
│   └── visual-remediation/
```

## Getting Help

- Full documentation: `rgaa-rs/docs/`
- CLI reference: `rgaa-rs/docs/cli/README.md`
- API reference: `rgaa-rs/docs/api/README.md`
- Runbooks: `rgaa-rs/docs/runbooks/`

## Notes

- Automated testing covers ~77 criteria. Remaining criteria require guided manual testing.
- AI-assisted evaluation (MyIA) provides additional coverage but requires LLM API configuration.
- All findings include stable fingerprints for deduplication across re-audits.
- Remediation proposals require explicit approval before any source changes.
