---
name: setup
description: This skill should be used when the user asks to "set up rgaa-mcp", "install the RGAA accessibility tooling", "configure the RGAA MCP server", "connect rgaa-mcp", "why is analyze failing", "obscura not found", or runs /acces-accessibility:setup. It verifies the shared rgaa-mcp server and pinned obscura browser binary, and wires them into non-Claude MCP clients (opencode, Cursor, VS Code, Claude Desktop) in four stages that each isolate one failure.
argument-hint: "[client] (optional: claude-code | opencode | cursor | vscode | claude-desktop)"
allowed-tools: AskUserQuestion, Bash, Read, Edit, Write, Glob, Grep
---

# setup — install and verify rgaa-mcp

## What has to be true

Three tiers of dependency, not one install. Say which tier the user has reached;
tier 0 is a useful degraded mode, **not** a failure.

| Tier | Requires | Tools that work |
|---|---|---|
| 0 | the `rgaa-mcp` binary | `list_criteria`, `lint_static`, `source_map`, `remediate`, `get_audit_result` |
| 1 | + `obscura` **exactly 0.2.4** | `analyze`, `igt`, `verify_fix` |
| 2 | + a model, **and** a key *or* a local provider | `audit_url` |
| Licence | Free without a licence; **Professional** or **Team** for full audits, guided tests (`igt`) and remediation | the licence **gates tools across every tier above** — see below |

Only three tools touch the browser. `source_map` and `remediate` are local
computation — `rgaa-remediation` has no `rgaa-obscura` dependency at all — so
**the patch-proposing half of the loop works with the binary alone**: lint the
source, map findings onto it, get templated patches. What tier 0 cannot do is
*see* the page, so it can neither find the findings in the first place nor
confirm a fix.

Tier 1 is what the remediation loop needs. Tier 2 is only for full
106-criteria audits, and it is the only tier that costs anything.

Tier 2 is **not** reached by supplying a key alone. Only MyIA and the legacy
`holo3` route carry a `default_model`, so every other provider — local ones
included — also needs `RGAA_LLM_MODEL`, and `custom` additionally needs
`RGAA_LLM_BASE_URL`.

## Install

**Prefer the repository's installer — but never run a script just because it is
named `install.sh`.** An `install.sh` in whatever directory the user happens to
be in is untrusted input, not this project's installer, and running it executes
arbitrary code with the user's privileges.

Before running it, all three must hold:

1. it sits at the root of a **Holo-RGAA checkout** — the same tree that contains
   `rgaa-rs/crates/rgaa-mcp/` and this plugin — identified by an explicit path,
   not by the current directory;
2. you have **read it** and it does what it claims;
3. the user has **agreed** to run it, having been told what it installs and where.

If any of those fails, do not run it. Give the user the command and let them run
it themselves, or fall back to installing by hand below.

With those satisfied it installs `rgaa-mcp`, `rgaa-cli` and the pinned
`obscura`, and version-checks `obscura` itself. Do **not** restate its steps in
your own words: a second description of the install drifts from the real one,
and the cost is an inexplicable "it won't start".

Note what it does **not** do: `install.sh` symlinks only the sibling
`rgaa-accessibility` plugin into `~/.claude/plugins/` (it hardcodes
`rgaa-rs/plugins/rgaa-consultant`). It does not install **this** plugin, which
comes from the marketplace:

```
/plugin install acces-accessibility --marketplace jamon8888/Holo-RGAA
```

In practice a user running this skill already has the plugin — that is how the
skill reached them. What `install.sh` gives them is the **runtime**: the server
and the browser binary.

```bash
./install.sh
```

**Only when there is no `install.sh`** — the plugin can be installed on its own,
without the repository — fall back to installing by hand:

```bash
cargo install --path rgaa-rs/crates/rgaa-mcp
```

and install `obscura` 0.2.4 from `h4ckf0r0day/obscura`, then either put it on
`PATH` or set `RGAA_OBSCURA_BIN` to its absolute path.

The version is not advisory. `rgaa-obscura` compares the binary's reported
version against a pinned constant and **fails fast on mismatch**, so a drifted
`obscura` reports itself instead of misbehaving quietly.

## Verify in four stages

Run them in order. Each isolates one failure, so a failure names its own cause.
Stop at the first one that fails and fix that, rather than reporting "it doesn't
work".

**Stage 0 — the advertised tool set.** Before anything else, check what the
server advertises. It must offer **nine** tools: `analyze`, `remediate`, `igt`,
`audit_url`, `get_audit_result`, `list_criteria`, `lint_static`, `source_map`,
`verify_fix`.

**A shorter list means a stale binary, and it is not a cosmetic problem.** An
installed server predating `source_map` cannot run the remediation loop at all:
`remediate` rejects every issue whose `source_locations` is empty, and
`source_map` is the only thing that fills it. The individual calls in the stages
below all still succeed on such a server, which is exactly why this check comes
first — a stale binary passes every other test.

**This happens, and a plain `cargo install` does not fix it.** There are two
install mechanisms that disagree, and they write to different directories:

| Mechanism | Writes to | Source of the binary |
|---|---|---|
| `install.sh` | `~/.local/bin` | a **prebuilt release tarball** |
| `cargo install --path …` | `~/.cargo/bin` | the **local source tree** |

On a typical setup `~/.local/bin` comes **first** on `PATH`, so if `install.sh`
has ever run, its release binary shadows anything `cargo install` builds. A
release that lags the source then stays in charge, and `cargo install --force`
appears to succeed while changing nothing.

So always check **which** binary answers:

```bash
command -v rgaa-mcp          # the one PATH resolves
ls -l ~/.local/bin/rgaa-mcp ~/.cargo/bin/rgaa-mcp 2>/dev/null
```

To replace the one that actually wins, install into that prefix explicitly:

```bash
cargo install --path rgaa-rs/crates/rgaa-mcp --root "$HOME/.local" --force
```

**Restart the MCP server before re-running stage 0.** Replacing the file on
disk does not change an already-running process: it keeps executing the old
image, so stage 0 queries the stale server and still reports the short tool
list. This is easy to mistake for a failed reinstall. In Claude Code that means
reloading the plugin or restarting the session; for other clients, restarting
the client.

Then **re-run stage 0** rather than assuming it worked. Do not move or delete a
binary on the user's machine without asking — tell them what shadows what and
let them choose.

`tests/e2e-local.sh` in this plugin performs this check along with the rest of
the contract, and reports which binary it reached. Run it when a user says
something "worked yesterday", or when a reinstall seems to have had no effect.

**Stage 1 — `list_criteria`.** No arguments, no browser, no network, no LLM.
Proves the server starts and its catalogue loads. Expect 106 criteria.
A failure here is the binary: not installed, not on `PATH`, or not starting.

**Stage 2 — `analyze`** on a **public** URL the user can reach. Free: `analyze`
makes no LLM call. Proves the `obscura` binary is present *and* at the pinned
version.

Use a public URL deliberately. `obscura` blocks loopback and private ranges by
default, so `http://localhost:…` fails here **even when obscura is installed
correctly** — and the failure looks identical to a missing binary. If a local
URL is all that is available, read the error before blaming `obscura`: an
`Access to private/internal IP address … is not allowed` means the
private-network restriction, not the binary. See the environment variables
section below.

Otherwise a failure here is `obscura`: missing, not on `PATH`,
`RGAA_OBSCURA_BIN` pointing somewhere stale, or a version mismatch — the error
says which.

Without this stage, a missing `obscura` surfaces only at the first loop round,
far from its cause. Do not skip it because it looks redundant.

**Stage 3 — `audit_url`. Opt-in, and priced.** This is the only call that spends
tokens: 22 batched LLM calls per page. Tell the user the cost and get their
agreement before running it. Skip it entirely if they only want the remediation
loop, which never touches the LLM.

## The LLM key is not ambiguous

Do not ask the user to diagnose this, and do not treat a blank key as an error
by default. Read `RGAA_LLM_PROVIDER` and decide:

- **A local provider** (`ollama`, `lmstudio`, `vllm`, `custom`) needs **no key**.
  A blank key is the correct configuration. Local routes also default to
  unlimited RPM and a 600-second per-request timeout, because CPU inference of a
  7B–14B model takes minutes — a slow local run is not a failure.

  **But a keyless provider is not a complete tier-2 configuration.** Only
  MyIA and the legacy `holo3` route carry a `default_model`; every other
  provider, local ones included, **requires `RGAA_LLM_MODEL`** or
  `LlmSettings` refuses with "`RGAA_LLM_MODEL` is not set (provider `…` has no
  default model)". And `custom` additionally **requires `RGAA_LLM_BASE_URL`**.
  Check both before telling the user tier 2 is ready.
- **A remote provider** needs one, in `RGAA_LLM_API_KEY` or the provider's own
  variable (`MYIA_API_KEY`, `OPENAI_API_KEY`, `GROQ_API_KEY`, …).

**A blank plugin setting does not fall through to `.env`. It shadows it.**

Two mechanisms get confused here, so be exact. `rgaa-core` reads an empty
variable as *unset* (`provider.rs:298`), and `rgaa-obscura` does the same for
`RGAA_OBSCURA_BIN` (`lib.rs:243`), so a blank value never produces a malformed
setting. But `.env` is loaded with `dotenvy::dotenv()`, which **does not
override a variable already present** — and a blank `userConfig` is passed
through `.mcp.json` as a variable that is present and empty. `.env.example`
states this itself: a variable already in the real environment always wins.

So the plugin setting and `.env` are **alternatives, not layers**. Tell the user
to use one or the other:

- set it in the plugin's configuration, **or**
- leave the plugin setting unset *and* configure `.env`, **or**
- for a local provider, leave both empty — no key is needed at all.

What is never safe is a value in `.env` plus a blank plugin setting: the blank
one wins and the `.env` entry is never read.

If the user only wants the remediation loop, they need **no key at all**: say so
instead of walking them through credentials they will never use.

## The licence is a separate axis (#87)

The three tiers above are about *dependencies*. The licence is about *what
the user paid for*, and it cuts across them: with no licence the server runs
on **Free**, which keeps static lint and refuses full audits, guided tests and
remediation even when `obscura` and a model are installed.

- Check it with `rgaa licence status` (tier, status, expiry, quota). Do not
  guess from a refusal message.
- Activate with `rgaa licence activate <key>` (or `--file`), or set the
  plugin's `license_key` setting, which maps to `RGAA_LICENSE_KEY`.
- A refusal comes back as JSON-RPC `-32002` (licence required) with
  `error.data.code` = `feature_not_in_tier`, `license_expired` or
  `license_invalid`. Report it as a licensing problem with the
  `required_tier`; do **not** retry, and do **not** report it as a broken
  install. `-32003` is a daily quota (HTTP servers only): say when it resets
  (`retry_after`), once, and stop.
- Verification is offline, against `RGAA_LICENSE_PUBLIC_KEYS` until a
  built-in key ships. "aucune clé de vérification n'est configurée" means that
  variable is missing, not that the licence is bad.

The `license_key` setting has the same shadowing trap as the LLM key, with
one difference: a blank `RGAA_LICENSE_KEY` is ignored by the server, so
`license.toml` (from `rgaa licence activate`) still applies — but an
`RGAA_LICENSE_KEY` in `.env` is never read while the plugin passes a blank
one.

## Running against a local project needs two environment variables

Neither is documented anywhere else, and the loop **cannot run locally** without
them. Both were established by driving the real loop, not by reading code.

**`OBSCURA_ALLOW_PRIVATE_NETWORK=1`** — `obscura` blocks loopback, RFC1918 and
link-local addresses by default, as a deliberate SSRF fix. Without it, `analyze`
on `http://localhost:…` returns `completed: false` and
`cdp_transport: Access to private/internal IP address 127.0.0.1 is not allowed`.

There is a trap on top of it. `rgaa-obscura` never passes
`--allow-private-network` itself — the flag only arrives through the inherited
environment of a server it *spawns*. So a server started earlier without the
variable keeps blocking localhost, and setting the variable now changes nothing
for it.

The MCP server no longer attaches to someone else's server at all: it spawns
its own `obscura serve` on an ephemeral CDP port, allocated on the first browser
tool call, and never on a fixed port such as 9222 — checking 9222 tells you
nothing about it. The port it chose is logged on the MCP server's stderr
(`Starting Obscura CDP server port=…`). A server started earlier without the
variable therefore cannot be the one the MCP server talks to; if localhost is
still blocked, the variable did not reach the environment the MCP server itself
was launched with.

Diagnose it before concluding the variable is wrong:

```bash
pgrep -ax obscura                     # which servers run, with which flags, by whom?
ss -ltnp | grep -i obscura            # and on which ports
tr '\0' '\n' < /proc/<mcp-pid>/environ | grep OBSCURA_ALLOW_PRIVATE_NETWORK
```

The MCP server keeps its `obscura serve` for its whole life, so the fix is to
restart the MCP server from an environment that has the variable: its next
browser call spawns a fresh server that inherits it. Never kill a server in use,
and never match on `obscura serve` with `pkill -f` — the pattern matches your own
shell.

**`RGAA_SOURCE_MAP_ROOTS`** — `source_map` confines `source_root` to a list of
allowed roots, defaulting to the **server's own current working directory**
(`source_map.rs:840-848`). A project outside it is refused with
`INVALID_INPUT: … resolves outside the allowed roots`. For a plugin-launched
server, that cwd is wherever the client started it, which is often not the
project you want to map.

## Confirm before you change anything

This plugin gates its own patches on human approval. Setup is held to the same
standard, and the actions below are not reversible by the user without effort:

- **Before running `install.sh`**, say what it will install and where. It writes
  binaries into `~/.local/bin`.
- **Before writing to an MCP client config**, show the exact change and ask.
  These files hold the user's other servers.
- **Never move, overwrite or delete a binary** on the user's machine. If one
  shadows another, say which shadows which and let the user choose.
- **Never edit `PATH`** or shell startup files.

Reading to diagnose — `command -v`, listing the two known binary paths, printing
a config file — needs no permission. Writing does.

## Clients

Inside **Claude Code**, the required `rgaa-accessibility` dependency declares
the shared server; this plugin does not declare a second `.mcp.json`. Verify
that the dependency is enabled, then use stage 1. Its engine options
(`llm_api_key`, `license_key`, `obscura_bin`) are configured on that plugin.

The skill's real work is the other clients. For each, the server is a stdio
process invoking `rgaa-mcp` with no arguments; what differs is the file and the
key names.

- **opencode** — `opencode.json`, under `mcp`, `{"type": "local", "command": ["rgaa-mcp"]}`
- **Cursor** — `.cursor/mcp.json`
- **VS Code** — `.vscode/mcp.json`, under `servers`
- **Claude Desktop** — the `claude_desktop_config.json` for the user's platform

Read the client's existing config before writing: these files usually already
hold other servers, and replacing one is worse than failing to add one. Add a
key, never rewrite the file.

**A GUI-launched client inherits no shell environment.** Claude Desktop, and
Cursor or VS Code started from a launcher rather than a terminal, do not see
anything exported in a shell profile. Every variable the server needs has to go
in that server's own `env` block:

- `RGAA_OBSCURA_BIN` when `obscura` is not on `PATH`;
- `OBSCURA_ALLOW_PRIVATE_NETWORK=1` to analyse a local project at all;
- `RGAA_SOURCE_MAP_ROOTS` pointing at the project, since `source_map` otherwise
  only accepts paths under the server's own working directory.

Omitting the last two is the common cause of "it works in my terminal but not in
the app".

## Shared engine and sibling plugin

`rgaa-accessibility` is a required dependency and declares the one
`rgaa-mcp` server used by both plugins. It also provides its audit skills, so
installing this plugin brings those skills into the session. A dedicated
engine-only base plugin could avoid them, but this integration reuses the
existing engine plugin to avoid adding another package. The two plugins still
divide their workflows: this one drives the remediation loop, while the
sibling owns the 106-criteria audit and compliance reports.

## What to tell the user when you are done

Name the tier reached, and what it does and does not buy. If they stopped at
tier 0 or 1, do not describe the installation as incomplete — say which tools
work now and what the next tier would add.

Never imply that a working installation means the site is RGAA conformant.
That claim needs all 106 criteria, and the loop reaches 66.
