# LLM routes: measured settings

What it took to run a full audit (`audit analyze --audit-type complet`, 7 pages,
106 criteria, about 43 model batches of 5 criteria) on two routes to Mistral
Large 4, measured on 2026-11-30 against `https://lubliner.art`. Re-measure
before relying on a figure: provider throughput and prices move.

## Mistral API (paid key): the recommended route

| Setting | Value | Why |
|---|---|---|
| `RGAA_LLM_PROVIDER` / `RGAA_LLM_MODEL` | `mistral` / `mistral-large-4` | Hosted route: no `enable_thinking` keys sent (the API answers 422 to them). |
| `RGAA_LLM_REASONING_EFFORT` | `medium` | Same latency as `low` (~18 s on a probe) with more reasoning. `high` spent its whole 8 192-token budget thinking and returned no answer. `none` is refused (HTTP 400). |
| `RGAA_LLM_MAX_TOKENS` | `8192` | Reasoning tokens count against it; at 400 the answer came back empty (`finish_reason: length`). |
| `RGAA_LLM_TIMEOUT_SECS` | `240` | 55–100 tokens/s; the slowest batch took ~114 s. |
| `RGAA_TACTICAL_RPM` / `RGAA_REASONING_RPM` | `300` | The account allowed 1 000 req/min and 15 M tokens/min. |
| `RGAA_AGENT_CONCURRENCY` | `6` | Per page; pages already run in parallel. |

Result: 43/43 batches succeeded, 4 min 42 s for the whole audit, **0.45 €**
billed (194 k input tokens, 163 k output tokens at 0.7 $/M and 2.1 $/M, the
prices in `docs/strategy/p0-et-mistral-large-4.md`).

Large 4 always reasons, and the API then returns `message.content` as a list
of `thinking` and `text` blocks. The agent's rig client could not decode it and
failed every batch with `ProviderResponseError: status 200 OK` (strategy note
B.3). `rgaa_agent::http::LlmHttpClient` now keeps only the `text` blocks
before rig decodes the body; reasoning is never read as a verdict.

`RGAA_LLM_CAPTURE_THINKING=true` is an explicit diagnostic opt-in for the
`rgaa-holo` transport. It returns accessible thinking blocks in the separate
`diagnostic_thinking` field; ordinary calls omit that field. The `rig` agent
path normalizes the response to final `text` before decoding and does not
expose the thinking artifact. The audit verdict and justification use final
text on both paths.

## NVIDIA NIM (`integrate.api.nvidia.com`)

| Setting | Value | Why |
|---|---|---|
| `RGAA_LLM_PROVIDER` | `nvidia` | Model `mistralai/mistral-large-4-1t-a52b`. Through `custom`, the route counts as local and sends `enable_thinking`/`think`, which NIM rejects (HTTP 400). |
| `RGAA_LLM_REASONING_EFFORT` | `low` | `medium` took ~30 % longer for the same verdict; `none` and `minimal` are refused. |
| `RGAA_LLM_MAX_TOKENS` | `8192` | As above. |
| `RGAA_LLM_TIMEOUT_SECS` | `900` | ~17 tokens/s and 2 000–4 300 output tokens per batch: 120–260 s. At 180 s and 300 s most batches timed out. |
| RPM | defaults | A burst of ~12 requests passes, then 429. Four parallel generations each kept ~17 tokens/s. |

At that throughput a full audit takes 25–35 minutes. Use NIM for tests, not
for client audits.

## Building on a small machine

`install.sh --build` links four release binaries with fat LTO. Linked in
parallel they were OOM-killed on a 32 GB box with no swap. The installer now
defaults `CARGO_BUILD_JOBS` to one job per ~8 GB of available memory; set it
yourself to override.
