#!/bin/sh
set -eu

root=$(CDPATH= cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/instance-agence-test.XXXXXX")
trap 'rm -rf "$tmp"' 0
trap 'rm -rf "$tmp"; exit 1' HUP INT TERM
mkdir -p "$tmp/bin" "$tmp/data"
cat > "$tmp/bin/docker" <<'EOF'
#!/bin/sh
echo "$*" >> "$DOCKER_LOG"
case "$*" in
  *pg_dump*) printf '%s\n' '-- PostgreSQL database dump' 'SELECT 1;' ;;
  *'ps --status running -q api'*)
    if [ "${MOCK_API_RUNNING:-0}" = 1 ]; then echo api-container; fi
    ;;
  *--single-transaction*)
    if [ "${MOCK_FAIL_RESTORE:-0}" = 1 ]; then exit 42; fi
    ;;
esac
EOF
chmod +x "$tmp/bin/docker"
cat > "$tmp/bin/mountpoint" <<'EOF'
#!/bin/sh
exit 0
EOF
chmod +x "$tmp/bin/mountpoint"
cat > "$tmp/env" <<'EOF'
POSTGRES_USER='user@/'
POSTGRES_DB='db:name'
POSTGRES_IMAGE=registry.test/postgres@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
API_IMAGE=registry.test/api@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
API_PORT=3042
RGAA_LLM_PROVIDER=mistral
EOF
printf '%s=%s\n' POSTGRES_PASSWORD "'p@ss:/?#\$'" RGAA_BOOTSTRAP_SECRET initial-secret RGAA_LLM_API_KEY provider-key >> "$tmp/env"
DOCKER_LOG=$tmp/docker.log
export DOCKER_LOG

url=$(python3 "$root/deploy/instance-agence-config.py" url "$tmp/env")
test "$url" = 'postgres://user%40%2F:p%40ss%3A%2F%3F%23%24@postgres:5432/db%3Aname'

printf '%s\n' 'POSTGRES_USER=test' 'BROKEN="bad\q"' > "$tmp/invalid.env"
if python3 "$root/deploy/instance-agence-config.py" url "$tmp/invalid.env" > "$tmp/config-out" 2> "$tmp/config-error"; then
  echo "malformed quoted env value was accepted" >&2
  exit 1
fi
grep -F 'line 2' "$tmp/config-error" >/dev/null

PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data \
  "$root/deploy/instance-agence.sh" --dry-run create > "$tmp/create"
expected="DRY-RUN: 'docker' 'compose' '--project-name' 'holo-agence-test' '--env-file' '$tmp/env' '-f' '$root/deploy/instance-agence.compose.yml' 'up' '--detach'"
grep -F "$expected" "$tmp/create" >/dev/null

PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data CONFIRM_DESTROY=agence-test \
  "$root/deploy/instance-agence.sh" --dry-run destroy > "$tmp/destroy"
expected="DRY-RUN: 'docker' 'compose' '--project-name' 'holo-agence-test' '--env-file' '$tmp/env' '-f' '$root/deploy/instance-agence.compose.yml' 'down' '--volumes' '--remove-orphans'"
grep -Fx "$expected" "$tmp/destroy" >/dev/null

PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data \
  "$root/deploy/instance-agence.sh" --dry-run backup > "$tmp/backup"
grep -F "'exec' '-T' 'postgres' 'sh' '-c' 'pg_dump" "$tmp/backup" >/dev/null

printf '%s\n' '-- PostgreSQL database dump' 'SELECT 1;' | gzip > "$tmp/backup.sql.gz"
PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data \
  "$root/deploy/instance-agence.sh" --dry-run restore "$tmp/backup.sql.gz" > "$tmp/restore" 2>&1
grep -F 'refuse restore if API is running' "$tmp/restore" >/dev/null
PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data \
  "$root/deploy/instance-agence.sh" --dry-run revoke > "$tmp/revoke"
grep -F "'stop'" "$tmp/revoke" >/dev/null
PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data \
  "$root/deploy/instance-agence.sh" --dry-run update > "$tmp/update"
grep -F "'pull'" "$tmp/update" >/dev/null
PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data \
  "$root/deploy/instance-agence.sh" --dry-run status > "$tmp/status"
grep -F "'ps'" "$tmp/status" >/dev/null
PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_BACKUP_DIR=$tmp/backups \
  "$root/deploy/instance-agence.sh" --dry-run purge > "$tmp/purge" 2>&1
grep -F 'database retention' "$tmp/purge" >/dev/null

test ! -s "$DOCKER_LOG"
test ! -e "$tmp/data/agence-test"

# Verify the case-insensitive detector catches conventional uppercase keys.
printf '%s=%s\n' POSTGRES_PASSWORD secret-value > "$tmp/secret.fixture"
secret_pattern='(AKIA[0-9A-Z]{16}|gh[pousr]_[A-Za-z0-9]{20,}|[-]{5}BEGIN ([A-Z ]+ )?PRIVATE KEY[-]{5}|((PASSWORD|SECRET|API_KEY|TOKEN)([A-Z0-9_]*)|[A-Z0-9_]*(PASSWORD|SECRET|API_KEY|TOKEN))([=][[:space:]]*|:[[:space:]]+)[^$"[:space:]]+)'
if ! grep -iE "$secret_pattern" "$tmp/secret.fixture" >/dev/null; then
  echo "secret scan missed uppercase credential assignment" >&2
  exit 1
fi
# Exclude this file because it contains the scanner regex; its uppercase fixture is checked above.
if find "$root/deploy" -type f ! -name 'test-instance-agence.sh' -exec grep -iEn "$secret_pattern" {} + > "$tmp/secret-matches"; then
  cat "$tmp/secret-matches" >&2
  echo "credential-like value found in deploy/" >&2
  exit 1
fi

# Exercise one real script path against a recording docker shim.
# The shim records a successful compose exit; it does not start containers.
PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data \
  "$root/deploy/instance-agence.sh" create
# The shim records successful commands but intentionally does not run Compose.
grep -F "compose --project-name holo-agence-test" "$DOCKER_LOG" >/dev/null
test -f "$tmp/data/agence-test/.postgres-password.sha256"

# Password rotation is rejected before any update reaches Docker.
python3 - "$tmp/env" "$tmp/rotated.env" <<'PY'
import pathlib, sys
source = pathlib.Path(sys.argv[1]).read_text()
pathlib.Path(sys.argv[2]).write_text(source.replace("p@ss:/?#$", "rotated-password"))
PY
if PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/rotated.env AGENCY_DATA_DIR=$tmp/data \
  "$root/deploy/instance-agence.sh" update > "$tmp/rotation" 2>&1; then
  echo "update accepted a changed PostgreSQL password" >&2
  exit 1
fi
grep -F 'password rotation is not supported' "$tmp/rotation" >/dev/null

# Backup uses a unique agency-prefixed name and a validated gzip archive.
PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data \
  "$root/deploy/instance-agence.sh" backup
set -- "$tmp/data/agence-test/backups/agence-test_"*.sql.gz
test -f "$1"
gzip -t "$1"

# Purge uses minute-level age and only removes this agency's prefixed archives.
mkdir -p "$tmp/shared-backups"
touch "$tmp/shared-backups/agence-test_expired.sql.gz" "$tmp/shared-backups/autre-agence_expired.sql.gz"
python3 - "$tmp/shared-backups" <<'PY'
import os, pathlib, sys, time
cutoff = time.time() - 25 * 60 * 60
for name in ("agence-test_expired.sql.gz", "autre-agence_expired.sql.gz"):
    path = pathlib.Path(sys.argv[1]) / name
    os.utime(path, (cutoff, cutoff))
PY
PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_DATA_DIR=$tmp/data AGENCY_BACKUP_DIR=$tmp/shared-backups BACKUP_RETENTION_DAYS=1 \
  "$root/deploy/instance-agence.sh" purge > "$tmp/purge-run" 2>&1
test ! -e "$tmp/shared-backups/agence-test_expired.sql.gz"
test -f "$tmp/shared-backups/autre-agence_expired.sql.gz"

if PATH="$tmp/bin:$PATH" AGENCY_ID=.. AGENCY_DATA_DIR=$tmp/data \
  "$root/deploy/instance-agence.sh" --dry-run purge > "$tmp/invalid-id" 2>&1; then
  echo "path traversal agency ID was accepted" >&2
  exit 1
fi

# Restore refuses a live API and propagates psql's SQL failure.
if PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data MOCK_API_RUNNING=1 \
  "$root/deploy/instance-agence.sh" restore "$1" > "$tmp/live-restore" 2>&1; then
  echo "restore accepted a running API" >&2
  exit 1
fi
if PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data MOCK_FAIL_RESTORE=1 \
  "$root/deploy/instance-agence.sh" restore "$1" > "$tmp/failed-restore" 2>&1; then
  echo "restore swallowed psql failure" >&2
  exit 1
fi
PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data \
  "$root/deploy/instance-agence.sh" restore "$1"
grep -F -- '--single-transaction' "$DOCKER_LOG" >/dev/null
grep -E 'createdb .*rgaa_restore_agence-test_[[:alnum:]]{6}' "$DOCKER_LOG" >/dev/null
if find "$tmp/data/agence-test" -name '.restore.*' -print | grep . >/dev/null; then
  echo "restore temp file was not cleaned" >&2
  exit 1
fi

# Destruction requires the agency's verified backup and explicit confirmation.
PATH="$tmp/bin:$PATH" AGENCY_ID=agence-test AGENCY_ENV_FILE=$tmp/env AGENCY_DATA_DIR=$tmp/data CONFIRM_DESTROY=agence-test \
  "$root/deploy/instance-agence.sh" destroy
test ! -e "$tmp/data/agence-test/postgres_data"
echo "dry-run, URL encoding, secret scan and mocked create passed"
