#!/bin/sh
set -eu

root=$(CDPATH= cd "$(dirname "$0")/../.." && pwd)
tmp=${TMPDIR:-/tmp}/instance-agence-test-$$
trap 'rm -rf "$tmp"' 0 HUP INT TERM
mkdir -p "$tmp/bin" "$tmp/data"
cat > "$tmp/bin/docker" <<'EOF'
#!/bin/sh
echo "$*" >> "$DOCKER_LOG"
EOF
chmod +x "$tmp/bin/docker"
: > "$tmp/env"
DOCKER_LOG=$tmp/docker.log
export DOCKER_LOG
PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data \
  "$root/deploy/instance-agence.sh" --dry-run create > "$tmp/output"
grep 'DRY-RUN:' "$tmp/output" >/dev/null
PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data \
  "$root/deploy/instance-agence.sh" --dry-run destroy > "$tmp/destroy-output" 2>&1
grep 'DRY-RUN:' "$tmp/destroy-output" >/dev/null
test ! -s "$DOCKER_LOG"
test ! -e "$tmp/data/agence-test"

# The deploy tree must never contain common credential formats or private keys.
secret_pattern='(AKIA[0-9A-Z]{16}|gh[pousr]_[A-Za-z0-9]{20,}|-----BEGIN ([A-Z ]+ )?PRIVATE KEY-----|password[=:][[:space:]]*[^$"[:space:]]+)'
if find "$root/deploy" -type f -exec grep -En "$secret_pattern" {} +; then
  echo "credential-like value found in deploy/" >&2
  exit 1
fi
echo "dry-run and deploy secret scan passed"
