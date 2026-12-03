#!/usr/bin/env bash
# Fails when a third-party GitHub Action is referenced by a mutable tag or branch.
# Pin it to a full commit SHA (`uses: owner/repo@<40 hex> # vX.Y`). First-party
# `actions/*` and local `./` actions are exempt: GitHub itself publishes them.
set -euo pipefail
bad=$(grep -rnE '^\s*-?\s*uses:\s' .github/workflows \
  | grep -vE 'uses:\s*(\./|actions/)' \
  | grep -vE '@[0-9a-f]{40}(\s|$)' || true)
if [[ -n "$bad" ]]; then
  echo "Third-party actions not pinned to a commit SHA:" >&2
  echo "$bad" >&2
  exit 1
fi
