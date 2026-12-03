#!/usr/bin/env bash
# Self-test for scripts/check-pinned-actions.sh: each case is a workflow body and the expected exit code.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
script="$here/../check-pinned-actions.sh"
sha=0123456789abcdef0123456789abcdef01234567
fail=0
case_() { # name expected_exit body [dir]
  local d; d=$(mktemp -d); mkdir -p "$d/.github/${4:-workflows}"
  printf '%s\n' "$3" > "$d/.github/${4:-workflows}/x.yml"
  local got=0; "$script" "$d" >/dev/null 2>&1 || got=$?
  rm -rf "$d"
  [[ $got -eq $2 ]] || { echo "FAIL: $1 (exit $got, want $2)"; fail=1; }
}
case_ "mutable tag"            1 "      - uses: vendor/act@v1"
case_ "pinned by SHA"          0 "      - uses: vendor/act@$sha # v1"
case_ "quoted SHA pin"         0 "      - uses: \"vendor/act@$sha\""
case_ "quoted mutable tag"     1 "      - uses: \"vendor/act@v1\""
case_ "fake SHA in comment"    1 "      - uses: vendor/act@v1 # @$sha"
case_ "first-party exempt"     0 "      - uses: actions/checkout@v4"
case_ "local action exempt"    0 "      - uses: ./local"
case_ "lookalike owner"        1 "      - uses: some-actions/checkout@v4"
case_ "composite action file"  1 "      - uses: vendor/act@v1" actions
case_ "short SHA rejected"     1 "      - uses: vendor/act@0123456"
case_ "tag hiding a fake SHA, no space" 1 "      - uses: vendor/act@v1#@$sha"
case_ "SHA followed by junk"       1 "      - uses: vendor/act@${sha}#x"
exit $fail
