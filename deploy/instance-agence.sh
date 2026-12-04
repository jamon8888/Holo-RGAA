#!/bin/sh
set -eu

usage() {
  echo "usage: $0 [--dry-run] {create|destroy|backup|restore FILE|purge|revoke|update|status}" >&2
  echo "defaults: AGENCY_DATA_DIR=/var/lib/holo/instances; AGENCY_ENV_FILE=/etc/holo/instances/AGENCY_ID.env" >&2
  exit 2
}

dry_run=0
if [ "${1-}" = --dry-run ]; then dry_run=1; shift; fi
[ "$#" -gt 0 ] || usage
action=$1
shift
case "$action" in create|destroy|backup|restore|purge|revoke|update|status) ;; *) usage ;; esac
[ "$#" -le 1 ] || usage
[ -n "${AGENCY_ID:-}" ] || { echo "AGENCY_ID is required and must not be empty" >&2; exit 2; }
case "$AGENCY_ID" in
  .|..|''|*[!a-z0-9-]*|-*|*-) echo "invalid AGENCY_ID" >&2; exit 2 ;;
esac
[ "${#AGENCY_ID}" -le 30 ] || { echo "AGENCY_ID must be at most 30 characters" >&2; exit 2; }

script_dir=$(CDPATH= cd "$(dirname "$0")" && pwd)
data_root=${AGENCY_DATA_DIR:-/var/lib/holo/instances}
agency_dir=$data_root/$AGENCY_ID
env_file=${AGENCY_ENV_FILE:-/etc/holo/instances/$AGENCY_ID.env}
compose_file=${AGENCY_COMPOSE_FILE:-$script_dir/instance-agence.compose.yml}
project=holo-$AGENCY_ID
backup_dir=${AGENCY_BACKUP_DIR:-$agency_dir/backups}
helper=$script_dir/instance-agence-config.py
lock_dir=$agency_dir/.lifecycle.lock
work_dir=
restore_file=
restore_active=0
lock_held=0

cleanup() {
  if [ -n "$work_dir" ]; then rm -rf "$work_dir" || :; fi
  if [ -n "$restore_file" ]; then rm -f "$restore_file" || :; fi
  if [ "$restore_active" -eq 1 ]; then
    for candidate in "$agency_dir"/.restore.*; do
      [ -f "$candidate" ] && rm -f "$candidate" || :
    done
  fi
  if [ "$lock_held" -eq 1 ]; then rmdir "$lock_dir" || :; fi
}
trap cleanup 0
trap 'exit 1' HUP INT TERM

run() {
  if [ "$dry_run" -eq 1 ]; then
    printf 'DRY-RUN:'
    for arg do printf " '%s'" "$arg"; done
    printf '\n'
  else
    "$@"
  fi
}

compose() {
  run docker compose --project-name "$project" --env-file "$env_file" -f "$compose_file" "$@"
}

needs_compose=0
case "$action" in create|destroy|backup|restore|revoke|update|status) needs_compose=1 ;; esac
if [ "$needs_compose" -eq 1 ]; then
  [ -r "$env_file" ] || { echo "cannot read protected env file: $env_file" >&2; exit 1; }
  case "$action" in create|update) python3 "$helper" validate "$env_file" ;; esac
  DATABASE_URL=$(python3 "$helper" url "$env_file")
  POSTGRES_USER=$(python3 "$helper" user "$env_file")
  POSTGRES_DB=$(python3 "$helper" database "$env_file")
  export DATABASE_URL
  export AGENCY_DATA_DIR=$agency_dir
fi

if [ "$dry_run" -eq 0 ]; then
  case "$action" in
    create|destroy|backup|restore|purge|revoke)
      mountpoint -q "$data_root" || { echo "AGENCY_DATA_DIR must be an already-mounted encrypted filesystem" >&2; exit 1; }
      ;;
  esac
  umask 077
  mkdir -p "$agency_dir"
  if ! mkdir "$lock_dir" 2>/dev/null; then
    echo "another lifecycle action holds $lock_dir; remove it only after confirming no operation is running" >&2
    exit 1
  fi
  lock_held=1
fi

password_hash() { python3 "$helper" hash "$env_file"; }
check_password_unchanged() {
  marker=$agency_dir/.postgres-password.sha256
  current=$(password_hash)
  if [ -f "$agency_dir/postgres_data/PG_VERSION" ] && [ ! -f "$marker" ]; then
    echo "database password state is untracked; verify the existing role password and restore its matching env file, or provision a new instance; do not write a marker before verification" >&2
    exit 1
  fi
  if [ -f "$marker" ] && [ "$(cat "$marker")" != "$current" ]; then
    echo "POSTGRES_PASSWORD changed; coordinated password rotation is not supported by this script" >&2
    exit 1
  fi
}
preview_backup() {
  compose exec -T postgres sh -c 'pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB"'
  echo "DRY-RUN: create unique ${AGENCY_ID}_<timestamp>_<nonce>.sql.gz after gzip integrity check under $backup_dir"
}
create_backup() {
  check_password_unchanged
  mkdir -p "$backup_dir"
  work_dir=$(mktemp -d "$backup_dir/.${AGENCY_ID}.backup.XXXXXX")
  raw=$work_dir/dump.sql
  gzip_tmp=$work_dir/dump.sql.gz
  compose exec -T postgres sh -c 'pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB"' > "$raw"
  [ -s "$raw" ] && grep -q '^-- PostgreSQL database dump' "$raw" || { echo "pg_dump output is empty or lacks its SQL dump header" >&2; exit 1; }
  gzip < "$raw" > "$gzip_tmp"
  gzip -t "$gzip_tmp"
  stamp=$(date -u +%Y%m%dT%H%M%SZ)
  nonce=${work_dir##*.backup.}
  archive=$backup_dir/${AGENCY_ID}_${stamp}_${nonce}.sql.gz
  mv "$gzip_tmp" "$archive"
  gzip -t "$archive"
}

case "$action" in
  create)
    check_password_unchanged
    if [ "$dry_run" -eq 1 ]; then
      compose up --detach
    else
      mkdir -p "$agency_dir/postgres_data"
      compose up --detach
      password_hash > "$agency_dir/.postgres-password.sha256.tmp"
      mv "$agency_dir/.postgres-password.sha256.tmp" "$agency_dir/.postgres-password.sha256"
    fi
    ;;
  destroy)
    if [ "$dry_run" -eq 0 ]; then
      [ "${CONFIRM_DESTROY:-}" = "$AGENCY_ID" ] || { echo "set CONFIRM_DESTROY=$AGENCY_ID to confirm destruction" >&2; exit 2; }
      create_backup
    else
      preview_backup
    fi
    compose down --volumes --remove-orphans
    if [ "$dry_run" -eq 0 ]; then
      rm -rf "$agency_dir/postgres_data" "$agency_dir/.postgres-password.sha256"
    fi
    ;;
  backup)
    if [ "$dry_run" -eq 1 ]; then
      preview_backup
    else
      create_backup
    fi
    ;;
  restore)
    [ "$#" -eq 1 ] || usage
    backup_file=$1
    [ -r "$backup_file" ] || { echo "cannot read backup file: $backup_file" >&2; exit 1; }
    if [ "$dry_run" -eq 1 ]; then
      compose ps --status running -q api
      echo "DRY-RUN: refuse restore if API is running"
      compose exec -T postgres createdb -U "$POSTGRES_USER" --owner="$POSTGRES_USER" rgaa_restore_dryrun
      compose exec -T postgres psql -U "$POSTGRES_USER" -d rgaa_restore_dryrun -v ON_ERROR_STOP=1 --single-transaction -f -
      echo "DRY-RUN: rename $POSTGRES_DB to rgaa_previous_dryrun, then rgaa_restore_dryrun to $POSTGRES_DB; keep previous database until validation"
    else
      [ "$(compose ps --status running -q api)" = "" ] || { echo "stop the API before restoring" >&2; exit 1; }
      check_password_unchanged
      gzip -t "$backup_file"
      umask 077
      restore_active=1
      restore_file=$(mktemp "$agency_dir/.restore.XXXXXX")
      gzip -dc "$backup_file" > "$restore_file"
      [ -s "$restore_file" ] && grep -q '^-- PostgreSQL database dump' "$restore_file" || { echo "backup is not a plain pg_dump SQL archive" >&2; exit 1; }
      restore_nonce=${restore_file##*.restore.}
      staging_db=rgaa_restore_${AGENCY_ID}_${restore_nonce}
      previous_db=rgaa_previous_${AGENCY_ID}_${restore_nonce}
      compose exec -T postgres createdb -U "$POSTGRES_USER" --owner="$POSTGRES_USER" "$staging_db"
      # shellcheck disable=SC2016
      compose exec -T postgres psql -U "$POSTGRES_USER" -d "$staging_db" -v ON_ERROR_STOP=1 --single-transaction -f - < "$restore_file"
      # Keep the former database until the operator verifies the restored instance.
      if ! compose exec -T postgres psql -U "$POSTGRES_USER" -d postgres -v ON_ERROR_STOP=1 \
        -v target="$POSTGRES_DB" -v previous="$previous_db" -v staging="$staging_db" <<'SQL'
SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = :'target' AND pid <> pg_backend_pid();
ALTER DATABASE :"target" RENAME TO :"previous";
ALTER DATABASE :"staging" RENAME TO :"target";
SQL
      then
        echo "restore database switch failed; keep API stopped and inspect target/staging/previous databases" >&2
        exit 1
      fi
    fi
    ;;
  purge)
    retention=${BACKUP_RETENTION_DAYS:-365}
    case "$retention" in ''|*[!0-9]*) echo "BACKUP_RETENTION_DAYS must be an integer from 1 to 365" >&2; exit 2 ;; esac
    [ "$retention" -ge 1 ] && [ "$retention" -le 365 ] || { echo "BACKUP_RETENTION_DAYS must be from 1 to 365" >&2; exit 2; }
    minutes=$((retention * 1440))
    if [ "$dry_run" -eq 1 ]; then
      echo "DRY-RUN: remove only ${AGENCY_ID}_*.sql.gz older than $minutes minutes and this agency's abandoned staging directories older than 60 minutes under $backup_dir"
    fi
    if [ -d "$backup_dir" ]; then
      if [ "$dry_run" -eq 1 ]; then
        find "$backup_dir" -type f -name "${AGENCY_ID}_*.sql.gz" -mmin "+$minutes" -exec sh -c 'for file do printf "DRY-RUN: would remove %s\n" "$file"; done' sh {} +
        find "$backup_dir" -type d -name ".${AGENCY_ID}.backup.*" -mmin +60 -prune -exec sh -c 'for dir do printf "DRY-RUN: would remove stale staging directory %s\n" "$dir"; done' sh {} +
      else
        find "$backup_dir" -type f -name "${AGENCY_ID}_*.sql.gz" -mmin "+$minutes" -exec rm -f {} +
        find "$backup_dir" -type d -name ".${AGENCY_ID}.backup.*" -mmin +60 -prune -exec rm -rf {} +
      fi
    fi
    echo "database retention and two-pass capture/DOM pruning require application support; see runbook" >&2
    ;;
  revoke)
    if [ "$dry_run" -eq 0 ]; then
      create_backup
    else
      preview_backup
    fi
    compose stop
    ;;
  update)
    if [ "$dry_run" -eq 0 ]; then check_password_unchanged; fi
    compose pull
    compose up --detach --remove-orphans
    ;;
  status)
    compose ps
    ;;
esac
