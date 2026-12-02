---
name: remediate
description: Generate approval-gated, framework-specific source patches (React, Vue, Angular, Next) for accessibility findings, with diffs, rationale, risk and validation commands. Use when the user asks how to fix a finding or wants remediation proposed for selected findings.
---

# remediate — RGAA Remediation Proposals

## Purpose

Generate approval-gated source-level patch proposals for accessibility findings. Produces framework-specific fixes (React, Vue, Angular, Next) with diffs, rationale, risk assessment, and validation commands.

**Key principle: Proposals require explicit approval before any source changes.**

## When This Skill Activates

- User asks "fix these findings", "generate remediation", "how do I fix [issue]"
- User selects findings from triage report for remediation
- User asks about a specific accessibility violation and wants a fix

## Workflow

1. **Load findings** — From triage report or direct input (max 25 per batch)
2. **Detect framework** — Auto-detect from source files (React, Vue, Angular, Next) or use override
3. **Generate proposals** — Call `remediate` tool via rgaa-mcp or `rgaa audit verify` CLI
4. **Present proposal** — Show the diff, rationale, risks, proposal ID, proposal hash, and approval state
5. **Wait for human review** — The reviewer inspects the proposal and generates the token using `rgaa approve --proposal <id> --hash <hash>`.
6. **Apply on approval** — Apply only after the reviewer confirms approval; the agent must neither calculate nor receive the token.

## Inputs

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `findings` | array | Yes | Findings to remediate (1-25) |
| `framework` | string | No | Override: `react`, `next`, `vue`, `angular` |
| `require_approval` | boolean | No | Default: `true` — always require approval |

## Finding Format

```json
{
  "id": "fng_abc123",
  "rule": "image-alt",
  "element_html": "<img src=\"hero.png\">",
  "page_url": "https://example.test",
  "source_locations": [
    { "file": "src/components/Hero.tsx", "line": 42 }
  ],
  "summary": "Image missing alt attribute",
  "criteria": ["1.1"],
  "framework": "react"
}
```

## Proposal Response

```json
{
  "outcome": "ok",
  "issue_id": "fng_abc123",
  "explanation": "Add alt attribute with descriptive text",
  "steps": [
    "Locate the img element in src/components/Hero.tsx:42",
    "Add alt=\"Hero image showing team collaboration\" to the img tag"
  ],
  "confidence": "high",
  "criteria": ["1.1"],
  "proposal": {
    "proposal_id": "prop-abc123",
    "diff": "--- a/src/components/Hero.tsx\n+++ b/src/components/Hero.tsx\n@@ -40 +40 @@\n-<img src=\"hero.png\">\n+<img src=\"hero.png\" alt=\"Hero image showing team collaboration\">",
    "files": ["src/components/Hero.tsx"],
    "rationale": "Alt text provides textual alternative for screen readers and passes RGAA 1.1",
    "risks": ["None — purely additive change"],
    "validation_commands": ["npm run a11y:test", "npm test -- --testNamePattern=accessibility"],
    "expected_effect": "Passes RGAA 1.1",
    "approval_state": { "kind": "required" },
  }
}
```

The hash has the form `rgaa-proposal-v2-<64 hex>`. `remediate` and the verify
CLI do not return an approval token. Only the human reviewer runs the approve
command; it produces a token of the form `rgaa-approval-v2-<64 hex>`, which
stays with the reviewer and is never given to an agent.

## Approval States

| State | Meaning | Action |
|-------|---------|--------|
| `required` | Human review needed | Present diff, wait for approval |
| `not_required` | Safe, low-risk change | Auto-apply or offer one-click apply |
| `approved` | Previously approved | Apply immediately |

## Approval Flow

```
Claude: "I found 3 missing alt attributes. Here's the proposal for the first one:

PROPOSAL (prop-abc123)
File: src/components/Hero.tsx:42
Diff: <img src="hero.png"> → <img src="hero.png" alt="Hero image showing team collaboration">
Rationale: Alt text provides textual alternative for screen readers
Risk: None — purely additive change
Validation: npm run a11y:test

Proposal hash: rgaa-proposal-v2-<64 hex>

The human reviewer generates the approval token with
`rgaa approve --proposal prop-abc123 --hash rgaa-proposal-v2-<64 hex>`.
The agent must neither calculate nor receive it.

Approve? (yes/no)"
```

## Framework Adapters

| Framework | Handles | Examples |
|-----------|---------|----------|
| **React/Next** | JSX, `alt`, `aria-label`, semantic HTML | `<img alt={...}>` |
| **Vue** | Template syntax, `v-bind:alt`, ARIA | `<img :alt="description">` |
| **Angular** | Property bindings, ARIA attributes | `<img [alt]="description">` |
| **Ambiguous** | Cannot detect framework | Returns `NeedsReview` error |

## Batch Processing

- Process findings in batches of 1-25
- Split larger sets into multiple approval rounds
- Track proposal status across batches

## Error Handling

| Error | Meaning | Response |
|-------|---------|----------|
| `INSUFFICIENT_CONTEXT` | Cannot locate source element | Return error, suggest manual fix |
| `UNSUPPORTED_FRAMEWORK` | Framework not detected | Return `NeedsReview` per finding |
| `POLICY_DENIED` | Approval required but not granted | Block application |
| `MODEL_FAILURE` | LLM failed to generate proposal | Return error, preserve finding |

## Related Skills

- `triage` — Source of categorized findings
- `verify` — Validate fixes after application
- `report` — Document remediation work
