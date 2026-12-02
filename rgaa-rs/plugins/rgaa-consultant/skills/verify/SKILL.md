---
name: verify
description: Re-audit a page after fixes to confirm findings are resolved, with objective evidence, approval-state validation and a before/after compliance delta. Use when the user asks to verify fixes, re-check a corrected page, or confirm a remediation worked.
---

# verify — Remediation Verification

## Overview

Runs after `remediate` and `audit`; proposes rather than applies (`mode-default: suggest`).
This skill verifies that applied remediations actually resolve the original accessibility findings. It re-runs the audit (or targeted guided tests) and confirms findings are resolved with objective evidence.

## Inputs
- `remediation_plan` (RemediationPlan, required) — Output from `remediate` skill with applied proposals.
- `audit_bundle` (AuditBundle, required) — Original audit baseline.
- `approvals` (map<proposal_id, approval_state>, required) — Reviewer-confirmed approval states for applied proposals. Agents do not receive approval tokens.

## Workflow
1. **Validate approvals** — Confirm each applied proposal has reviewer approval. The human reviewer generates any required token with `rgaa approve --proposal <id> --hash <hash>` and keeps it; agents neither calculate nor receive it.
2. **Re-run audit** — Execute targeted re-analysis:
   - For deterministic findings: full re-audit or guided test (`igt` tool).
   - For Ia-Assisté findings: human review checklist + targeted `igt`.
3. **Compare findings** — Match re-audit findings against original by fingerprint.
4. **Produce verification report** — Per finding: resolved (pass), still failing, new regression, evidence.

## Outputs
- `VerificationReport` with:
  - `resolved`: findings that now pass with evidence.
  - `unresolved`: findings still failing with updated evidence.
  - `regressions`: new findings introduced.
  - `needs_review`: Ia-Assisté findings awaiting human confirmation.
  - Compliance delta: before/after compliance rate.

## Constraints
- Verification MUST use objective re-audit, not source inspection alone.
- Every resolved finding MUST have new evidence (screenshot/DOM snapshot).
- Reviewer approval MUST be confirmed before reporting resolved; the agent must not request or handle the token.
- Proposal hash MUST match at verification time.

## Failure Modes
- Missing reviewer approval → exit code 2 (`POLICY_DENIED`).
- Evidence missing for resolved finding → marked `needs_review`.
- Regression detected → flagged in report.
