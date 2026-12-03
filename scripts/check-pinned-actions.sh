#!/usr/bin/env bash
# Fails when a third-party GitHub Action is referenced by a mutable tag or branch.
# Pin it to a full commit SHA (`uses: owner/repo@<40 hex> # vX.Y`). First-party
# `actions/*` and local `./` actions are exempt: GitHub itself publishes them.
# Only the `uses:` value is checked: quotes and a trailing `# comment` are stripped
# first, so neither can hide or fake a SHA. Workflows and composite actions are scanned.
set -euo pipefail

root=${1:-.}
bad=""
while IFS= read -r f; do
  n=0
  while IFS= read -r line || [[ -n "$line" ]]; do
    n=$((n + 1))
    [[ "$line" =~ ^[[:space:]]*-?[[:space:]]*uses:[[:space:]]+(.*)$ ]] || continue
    v=${BASH_REMATCH[1]}
    v=${v%%[[:space:]]#*}                 # trailing comment
    v=${v%"${v##*[![:space:]]}"}          # trailing blanks
    v=${v#[\"\']}; v=${v%[\"\']}         # surrounding quotes
    [[ "$v" == ./* || "$v" == actions/* || "$v" == docker://* ]] && continue
    [[ "$v" =~ ^[^@[:space:]#]+@[0-9a-f]{40}$ ]] && continue
    bad+="$f:$n: $v"$'\n'
  done < "$f"
done < <(find "$root/.github/workflows" "$root/.github/actions" -type f \( -name '*.yml' -o -name '*.yaml' \) 2>/dev/null | sort)

if [[ -n "$bad" ]]; then
  echo "Third-party actions not pinned to a commit SHA:" >&2
  printf '%s' "$bad" >&2
  exit 1
fi
