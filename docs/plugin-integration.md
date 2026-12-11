# Plugin integration guide

How a third-party client (Codex, an IDE extension, a CI job) drives the RGAA
backend. Everything here is checked against the source; where a capability
does not exist yet, this guide says so rather than describing it.

- **MCP tools** — the audit surface, over stdio or HTTP JSON-RPC.
- **REST API** — bundle storage, findings, policy evaluation.

Those are two different servers with two different auth stories. Read
[Authentication](#2-authentication) before wiring anything.

---

## 1. Setup

Build the binaries:

```bash
cd rgaa-rs
cargo build --release
```

| Binary | Crate | What it is |
|---|---|---|
| `rgaa-mcp` | `rgaa-mcp` | MCP server, **stdio** transport |
| `rgaa-mcp-http` | `rgaa-mcp-http` | MCP server, **HTTP JSON-RPC + SSE** |
| `rgaa-api` | `rgaa-api` | REST API |
| `rgaa-cli` | `rgaa-cli` | Local audit CLI |
| `rgaa` | `rgaa-tui` | Terminal UI |

### stdio transport

For a client that spawns the server as a child process, configure one server:

```json
{
  "mcpServers": {
    "rgaa-mcp": { "command": "rgaa-mcp", "args": [] }
  }
}
```

In the Holo Claude Code marketplace, `rgaa-consultant` (plugin id
`rgaa-accessibility`) is the only plugin that declares this server.
`rgaa-compte` and `acces-accessibility` depend on it and do not declare their
own `.mcp.json`; installing either from this marketplace loads the shared
engine. This also installs `rgaa-accessibility`'s audit skills, a compromise
for reusing the existing base plugin instead of adding an engine-only package.
Configure `RGAA_COMPTE_BASE_URL` and `RGAA_COMPTE_API_KEY` for the `compte_*`
tools. Engine options `llm_api_key`, `license_key`, and `obscura_bin` are
configured on `rgaa-accessibility`; values previously stored for
`acces-accessibility` are not transferred automatically. The separate Codex
plugin has its own `.mcp.json` referenced by `.codex-plugin/plugin.json`; Claude
Code does not load that configuration. See the [official plugin dependency
documentation](https://code.claude.com/docs/en/plugins/dependencies).

### HTTP transport

```bash
rgaa-mcp-http --host 127.0.0.1 --port 3000 --cors-origin https://your-plugin.example

# Identical server, via the main CLI:
rgaa mcp-server --host 127.0.0.1 --port 3000 --cors-origin https://your-plugin.example
rgaa mcp-server --stdio   # same tools over stdin/stdout
```

| Flag | Env | Default |
|---|---|---|
| `--host` | `HOST` | `127.0.0.1` |
| `--port` | `PORT` | `3000` |
| `--cors-origin` | `RGAA_CORS_ORIGINS` (comma-separated) | *(none — see below)* |
| `--auth-token` | `RGAA_MCP_TOKEN` | *(none — see below)* |
| `--stdio` | — | off |

**Requests are authorized before a tool runs.** CORS alone was not enough:
it governs what a browser may *read*, not what the server will *run*. A
simple cross-origin `text/plain` POST triggers no preflight, so a page open
in the user's browser could reach `tools/call` and have `analyze` /
`audit_url` fetch attacker-chosen URLs — the page merely lost the response
(CWE-942). `POST /mcp` and `GET /mcp/events` therefore apply two checks
before dispatch:

1. **Origin.** A request carrying an `Origin` header — which is every
   cross-origin browser request — is refused with `403` unless that origin
   is on the `--cors-origin` allowlist. With no allowlist configured, every
   browser origin is refused: it fails closed.
2. **Bearer token.** When `--auth-token` / `RGAA_MCP_TOKEN` is set, every
   request must send `Authorization: Bearer <token>` or get `401`. A blank
   value counts as unset, so exporting the variable empty does not make
   `Bearer ` a valid credential.

Refusals come back as a JSON-RPC error envelope, so an RPC client can read
them with the parser it already has. `GET /health` stays open so a
supervisor can probe liveness without a credential.

A request with **no** `Origin` header (the CLI, curl, another service) is
not constrained by check 1 — CORS never constrained it either. The token is
what constrains it, so **set a token whenever `--host` is anything but a
loopback address**; the server logs a warning if you do not.

**Pass the token through `RGAA_MCP_TOKEN`, not `--auth-token`.** A command
line is world-readable on most systems — any local user can read it out of
`ps` or `/proc/<pid>/cmdline` — and it lands in shell history and in
process listings captured by monitoring agents. The flag exists for
symmetry with the other options and for throwaway local runs; anything
long-lived should set the environment variable instead (systemd
`EnvironmentFile=`, a Docker secret, your orchestrator's secret store).

---

## 2. Authentication

`rgaa-mcp-http` (and `rgaa mcp-server`) accepts a shared bearer token via
`--auth-token` / `RGAA_MCP_TOKEN`, plus the Origin check described above —
see [HTTP transport](#http-transport). The token is optional on loopback;
starting on any other address without a non-blank token exits with an error.

`rgaa-mcp` (stdio) has no authentication and needs none: it talks to the
process that spawned it.

Neither is a **licence** check, and the token is a single shared secret, not
a per-caller identity. Per-caller auth is not implemented.

### Licensing (#87)

The licence belongs to the **installation running the server**, not to the
caller: clients send nothing extra. Install it once on that machine:

Set `RGAA_LICENSE_PUBLIC_KEYS` to the trusted signing key before activation;
there is no built-in key yet.

```bash
export RGAA_LICENSE_PUBLIC_KEYS='k4.public.…'
rgaa licence activate <key>        # or: rgaa licence activate --file key.txt
rgaa licence status
```

or set `RGAA_LICENSE_KEY` (containers, CI; it overrides `license.toml`). The
key is a signed PASETO token verified offline against
`RGAA_LICENSE_PUBLIC_KEYS`. Without a licence the server runs as **Free**.
The grace baseline is set at activation and re-activating the same token does
not extend it. `RGAA_LICENSE_SERVER` only enables grace; this code does not
perform online revalidation.

| Tier | Features | Daily quota (HTTP servers) |
|---|---|---|
| Free | `static_lint` | 10 |
| Professional | + `full_audit`, `remediation`, `igt`, `batch` | 500 |
| Team | same as Professional | 5000 |

Quotas are counted per UTC day and enforced only by the HTTP servers
(`rgaa-api`, `rgaa-mcp-http`). Local CLI and stdio runs check the tier only.
Each URL in `POST /v1/batches` consumes one unit; the whole batch is refused
without consuming units if the remaining quota cannot cover every URL.
Units are consumed at admission and never refunded: if the server then fails
to record the batch (`500`), the units stay spent, so a client should retry a
`500` only if the remaining quota covers it. A `503` with code `usage_storage`
means the usage counter itself is unavailable and nothing was consumed.

Every gated response carries `X-License-Tier`, `X-License-Status`
(`unlicensed`, `valid`, `grace`, `expired`, `grace_exceeded`, `invalid`),
`X-License-Grace-Remaining` (seconds, in `grace` only) and, where quotas
apply, `X-RateLimit-Limit`, `X-RateLimit-Remaining`, `X-RateLimit-Reset`
(Unix seconds). A refusal is `401` / `402` / `429` with this body, which is
also the JSON-RPC `error.data` on MCP (`-32002` licence required, `-32003`
quota exceeded):

```json
{
  "error": "`full_audit` requires the professional tier (current tier: free)",
  "code": "feature_not_in_tier",
  "tier": "free",
  "feature": "full_audit",
  "required_tier": "professional",
  "upgrade_url": "https://…"
}
```

`code` is one of `license_invalid` (401), `license_expired` (402),
`feature_not_in_tier` (402), `quota_exceeded` (429, adds `limit`,
`remaining`, `reset_at`, `retry_after` and a `Retry-After` header). Do not
retry a 402: waiting does not change a tier. Retry a 429 only after
`Retry-After`, and do not loop on a daily quota. TypeScript:
`LicenseErrorBody` in `@holo-rgaa/mcp-types`.

The **REST API** is split:

| Routes | Auth |
|---|---|
| `GET /health`, `GET /criteria` | none |
| `POST /audit`, `GET /audit/{id}` | **none**, no licence check (deprecated) |
| `/v1/*` | `Authorization: Bearer <api-key>`, plus the server's licence |

`/v1/*` keys are validated against storage for the `audit:write` scope; a
missing or unknown key returns `401`.

Note `POST /audit` is unauthenticated *and* the REST API sets
`Access-Control-Allow-Origin: *`. Do not expose `rgaa-api` to a network you
do not control.

---

## 3. MCP tools

22 tools are registered. These names are what the server answers to —
verify against `#[tool(name = ...)]` in
`rgaa-rs/crates/rgaa-mcp/src/server.rs`, or just call `tools/list`.

| Tool | Input | Returns |
|---|---|---|
| `analyze` | `AnalyzeRequest` | Per-criterion findings for one page: `criterion_id`, `status`, `source`, evidence, justification |
| `audit_url` | `AuditUrlInput` | **Summary only**: `taux_global`, `etat_conformite`, `sampled_page_urls` |
| `get_audit_result` | `GetAuditInput` | A previously run audit, by `audit_id` |
| `list_audits` | `ListAuditsInput` (`limit`, `offset`) | Paginated audit summaries, newest first; `limit` defaults to 50 and is clamped to 1–200 |
| `get_test_methodology` | `GetTestMethodologyInput` | Official numbered method for one RGAA test key, or `null` outside RGAA 4.1.2 |
| `lint_static` | `LintStaticRequest` | Static lint of HTML/JSX/TSX/Vue **source**: `rule`, `severity`, line/column, fix hint. No browser, no build — a first pass over source, not a conformance verdict |
| `list_analysis_plugins` | *(none)* | Compiled analysis plugins, their RGAA tests, required models and sidecar commands |
| `list_criteria` | *(none)* | The 106 RGAA criteria: id, title, classification |
| `remediate` | `RemediationRequest` | Approval-gated fix proposals |
| `run_analysis_plugin` | `RunAnalysisPluginInput` | Proofs emitted by one analysis plugin; never a status or verdict |
| `source_map` | `SourceMapRequest` | `source_location` (file, line, column, snippet) per finding, mapping a browser finding back to the template that produced it; ambiguous ones return in `unmappable` |
| `verify_fix` | `VerifyFixRequest` | Re-verification against a reference audit: `fixed` / `remaining` / `new`, plus `unverified` for pages that could not be re-analysed |
| `igt` | `GuidedTestRequest` | Guided keyboard test — **deprecated**, use `analyze` with `config.igt_tools: ["keyboard"]` |
| `compte_list` | `CompteListInput` (`limit: Option<u32>`, `offset: Option<u32>`) | `Json<Value>`; list agency accounts (`limit`: 1–500, default 100; `offset`: at most 1,000,000, default 0) |
| `compte_get` | `CompteGetInput` (`id: String`) | `Json<Value>`; read one account, including status and recorded mandate presence |
| `compte_create` | `CompteCreateInput` (`nom: String`) | `Json<Value>`; create an account as a prospect; conversion to client remains a human action |
| `compte_add_asset` | `CompteAddAssetInput` (`compte_id: String`, `type_actif: String`, `valeur: String`) | `Json<Value>`; add a URL, domain (`domaine`) or repository (`depot`) asset |
| `compte_import` | `CompteImportInput` (`urls: Option<Vec<String>>`, `csv: Option<String>`) | `Json<Value>`; import up to 1,000 accounts using exactly one URL list or one-column CSV with a `url` header |
| `compte_brief` | `CompteBriefInput` (`opportunites: [{regle_id, actif, preuves}]`) | `String`; resolves opportunities from the configured instance catalogue, levers and rules, then calls `evaluate`; caller-supplied offers, prices and validations are rejected |
| `compte_proposer_levier` | `CompteProposerLevierInput` (`operation`, `levier_id`, `contenu?`, `source_url`, `consulte_le`) | `{proposition_id, statut, diff}`; deposits a pending lever proposal next to `RGAA_COMPTE_LEVIERS`. It never changes the registry: a human publishes it with `rgaa leviers approve` |
| `compte_proposer_recherche` | `CompteProposerRechercheInput` | `CompteProposerRechercheResponse`; proposes an Auto Research plan with a deterministic cost estimate and finalized 28-day period. The proposal is not persisted until storage support lands and requires human approval outside MCP |
| `compte_demander_validation` | `CompteDemanderValidationInput` (`compte_id`, `cible`, `empreinte`, `motif`) | Returns `{demande_id, statut}` for a pending human validation request |
| `compte_proposer_recherche` | `CompteProposerRechercheInput` (`compte_id`, `description`, `marche`, `langue`, `concurrents?`, `seeds?`, `pages`, `requetes`) | `{plan_id, etat, estimation, periode_debut, periode_fin, stored, raison}`; proposes an Auto Research plan with a deterministic cost estimate (cost per page from `RGAA_RESEARCH_COUT_PAR_PAGE`) and the finalized 28-day period (`endDate = J-3`). Unknown fields (price, status, validation) are rejected; the tool never approves a plan — a human approves it outside MCP — and the proposal is not persisted until the storage contract lands (licence `Feature::Research`) |

The Compte tools require an instance configured with `RGAA_COMPTE_BASE_URL`
and `RGAA_COMPTE_API_KEY`. Configure the optional `catalogue`, `leviers` and
`regles` file paths in the `rgaa-accessibility` plugin's `userConfig` (the
shared engine plugin required by `rgaa-compte`); `${user_config.KEY}`
substitution places them in the stdio server's `RGAA_COMPTE_CATALOGUE`,
`RGAA_COMPTE_LEVIERS` and `RGAA_COMPTE_REGLES` environment variables. Claude
Code documents this substitution for MCP server configs and environment
delivery to stdio processes in its [plugin manifest reference](https://code.claude.com/docs/en/plugins/manifest-reference#reference-a-saved-value).
If none of the three paths is configured, `compte_brief` succeeds without
opportunities and states that no instance catalogue is configured; a partial
configuration is an error. Each file is size-bounded and must be a regular
non-symlink file. There is deliberately no tool to create a mandate
or end follow-up: these are human actions under R12/F-CPT-2.

`compte_brief` verifies that every referenced asset belongs to the account
through `GET /v1/comptes/{id}/actifs`. The evidence fingerprints on opportunity
references are still supplied by the caller and are not verified against an
audit source; this limitation remains until F-ASN-3 (#622).

Two things clients get wrong:

1. **`audit_url` does not return per-criterion detail.** It returns a
   site-level summary plus the URLs it sampled. To answer "which criterion
   failed and why", call `analyze` on each URL in `sampled_page_urls`.
2. **`Manuel` and `PartiellementAutomatable` criteria both surface as
   `NeedsReview`.** There is no separate status for "needs a human" —
   `NeedsReview` *is* that queue.

### Calling a tool over HTTP

`POST /mcp`, JSON-RPC 2.0:

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "tools/call",
  "params": { "name": "list_criteria", "arguments": {} }
}
```

Response:

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "content": [{ "type": "text", "text": "…" }],
    "structuredContent": { "criteria": [ … ] },
    "isError": false
  }
}
```

Read `structuredContent`. The `content` array carries the same value
serialized as text, for clients that only render text.

Other methods: `initialize`, `tools/list`, and the notifications
`notifications/initialized` / `notifications/cancelled` (which answer `204`
with no body).

### Progress events

`GET /mcp/events` is a Server-Sent Events stream. Each tool call emits
`tool_started` and `tool_completed`, both carrying `{ "event": …, "tool": … }`.
Keep-alive every 15s.

The stream is a broadcast of *all* activity on the server, not a
per-request channel: it carries no request id, so a client running
concurrent calls cannot attribute an event to one of them. Subscribe before
issuing the call you want to watch.

---

## 4. REST API

| Method | Path | Auth | Notes |
|---|---|---|---|
| `GET` | `/health` | — | Returns the string `OK` (not JSON) |
| `GET` | `/criteria` | — | The 106 criteria |
| `POST` | `/audit` | — | Run an audit |
| `GET` | `/audit/{id}` | — | Fetch one; `404` if unknown |
| `POST` | `/v1/audit-bundles` | Bearer | Upload a bundle |
| `GET` | `/v1/audit-bundles` | Bearer | List |
| `GET` | `/v1/audit-bundles/{id}` | Bearer | Fetch one; `404` if unknown |
| `DELETE` | `/v1/audit-bundles/{id}` | Bearer | `204`; `400` if the id is not a UUID |
| `GET` | `/v1/findings` | Bearer | List findings |
| `POST` | `/v1/policy/evaluate` | Bearer | Evaluate policy |

`/audit` and `/audit/{id}` sit behind a concurrency limit with load
shedding and a timeout: under load they return `503` rather than queueing.
`/health` and `/criteria` deliberately sit outside that, so liveness stays
answerable while audits are being shed.

Batch endpoints are tracked in #167 / #168 and are not implemented.

---

## 5. Error reference

### MCP tool errors

A tool failure comes back as a JSON-RPC `error`. The message is prefixed
with a stable code, and the same code is repeated in `error.data.code` —
**match on `data.code`, never on the message text.**

| `data.code` | JSON-RPC code | Meaning |
|---|---|---|
| `INVALID_INPUT` | `-32602` | Arguments rejected (bad URL, bad shape) |
| `UNSUPPORTED_CONFIGURATION` | `-32602` | Config the server will not run (e.g. unsupported schema version) |
| `EMPTY_RESULT` | `-32602` | The run produced nothing usable |
| `POLICY_DENIED` | `-32603` | Refused by policy |
| `EXECUTION_FAILED` | `-32603` | Browser, network, LLM, storage, rate limit, timeout |
| `INCOMPLETE_RESULT` | `-32603` | Ran, but the evidence is incomplete — **not a pass** |

`INCOMPLETE_RESULT` is the one to handle deliberately. An analysis that
returns incomplete with no errors is rejected rather than reported clean: a
partial audit read as a passing audit is the failure mode that matters here.

Error messages are redacted before leaving the server — values under keys
that look secret (`password`, `secret`, `token`, …) are stripped.

### Transport-level JSON-RPC errors

| Code | When |
|---|---|
| `-32700` | Body is not valid JSON |
| `-32601` | Unknown `method` |
| `-32602` | `params` missing or undeserializable; unknown tool name |
| `-32002` | Licence required: invalid, expired, or feature not in tier (`error.data` is a `LicenseErrorBody`) |
| `-32003` | Daily quota exceeded (`error.data.retry_after` in seconds) |

### REST status codes

| Status | When |
|---|---|
| `200` / `204` | Success |
| `400` | Malformed path parameter (e.g. a non-UUID id) |
| `401` | Missing or unrecognised bearer key on `/v1/*`, or `license_invalid` |
| `402` | `feature_not_in_tier` or `license_expired` — do not retry |
| `404` | Unknown id |
| `429` | `quota_exceeded` — honour `Retry-After` |
| `500` | Storage or internal failure |
| `503` | Shed by the concurrency limiter, or timed out |

---

## 6. TypeScript types

`types/` holds the published package. The MCP tool types are **generated
from the server**, not written by hand:

```bash
cargo run -p rgaa-mcp --bin dump-tool-schemas > types/schemas.json
python3 scripts/generate-ts-types.py
```

Hand-written client types rot silently, and a wrong type is worse than a
wrong doc because it compiles. This repo has already had that failure: the
plugin docs described three tools for a six-tool server and named three
that no server has ever registered (#161).

CI regenerates on every PR and fails if the **tool names** disagree with the
server's `#[tool(name = ...)]` registrations — that is the drift that would
lie to a consumer. The generated files are not committed: `release.yml`
regenerates from the binary it publishes, so the package always matches the
released server.

---

## 7. Worked example

`examples/codex-client/` is a runnable Node client that starts from nothing
and performs a real end-to-end tool call over HTTP. See its README.
