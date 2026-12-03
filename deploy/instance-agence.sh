#!/bin/sh
set -eu

usage() {
  echo "usage: $0 [--dry-run] {create|destroy|backup|restore FILE|purge|revoke|update|status}" >&2
  exit 2
}

dry_run=0
if [ "${1-}" = --dry-run ]; then
  dry_run=1
  shift
fi
[ "$#" -gt 0 ] || usage
action=$1
shift
case "$action" in
  create|destroy|backup|restore|purge|revoke|update|status) ;;
  *) usage ;;
esac
[ "$#" -le 1 ] || usage

: "${AGENCY_ID:?set AGENCY_ID (lowercase letters, digits and hyphens)}"
case "$AGENCY_ID" in
  ''|*[!a-z0-9-]*|-*|*-) echo "invalid AGENCY_ID" >&2; exit 2 ;;
esac
script_dir=$(CDPATH= cd "$(dirname "$0")" && pwd)
agency_dir=${AGENCY_DATA_DIR:-/var/lib/holo/instances}/$AGENCY_ID
env_file=${AGENCY_ENV_FILE:-/etc/holo/instances/$AGENCY_ID.env}
compose_file=${AGENCY_COMPOSE_FILE:-$script_dir/instance-agence.compose.yml}
project=holo-$AGENCY_ID

run() {
  if [ "$dry_run" -eq 1 ]; then
    printf 'DRY-RUN:'
    for arg do printf ' %s' "$(printf '%s' "$arg" | sed "s/'/'\\\\''/g; s/^/'/; s/$/'/")"; done
    printf '\n'
  else
    "$@"
  fi
}

compose() {
  run docker compose --project-name "$project" --env-file "$env_file" -f "$compose_file" "$@"
}

case "$action" in
  create)
    [ -r "$env_file" ] || { echo "cannot read external env file: $env_file" >&2; exit 1; }
    compose up --detach
    ;;
  destroy)
    if [ "${CONFIRM_DESTROY:-}" != "$AGENCY_ID" ]; then
      echo "destroy permanently removes the agency database volume" >&2
      echo "set CONFIRM_DESTROY=$AGENCY_ID to proceed" >&2
      [ "$dry_run" -eq 1 ] || exit 2
    fi
    compose down --volumes --remove-orphans
    ;;
  backup)
    [ -r "$env_file" ] || { echo "cannot read external env file: $env_file" >&2; exit 1; }
    backup_dir=${AGENCY_BACKUP_DIR:-$agency_dir/backups}
    stamp=$(date -u +%Y%m%dT%H%M%SZ)
    if [ "$dry_run" -eq 1 ]; then
      printf 'DRY-RUN: mkdir -p %s and stream pg_dump to %s/%s.sql.gz\n' "$backup_dir" "$backup_dir" "$stamp"
    else
      umask 077
      mkdir -p "$backup_dir"
      raw=$backup_dir/$stamp.sql
      # shellcheck disable=SC2016
      if compose exec -T postgres sh -c 'pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB"' > "$raw"; then
        if gzip < "$raw" > "$raw.gz.tmp"; then
          mv "$raw.gz.tmp" "$backup_dir/$stamp.sql.gz"
        else
          rm -f "$raw" "$raw.gz.tmp"
          exit 1
        fi
        rm -f "$raw"
      else
        rm -f "$raw"
        exit 1
      fi
    fi
    ;;
  restore)
    [ "$#" -eq 1 ] || usage
    backup_file=$1
    [ -r "$backup_file" ] || { echo "cannot read backup file: $backup_file" >&2; exit 1; }
    echo "restore replaces all rows in the agency database; use a fresh instance or confirm separately" >&2
    if [ "${CONFIRM_RESTORE:-}" != "$AGENCY_ID" ]; then
      echo "set CONFIRM_RESTORE=$AGENCY_ID to proceed" >&2
      [ "$dry_run" -eq 1 ] || exit 2
    fi
    if [ "$dry_run" -eq 1 ]; then
      printf 'DRY-RUN: gzip -dc %s | docker compose ... exec -T postgres psql\n' "$backup_file"
    else
      restore_file=${TMPDIR:-/tmp}/holo-restore-$$.sql
      umask 077
      if gzip -dc "$backup_file" > "$restore_file"; then
        # shellcheck disable=SC2016
        if compose exec -T postgres sh -c 'psql -U "$POSTGRES_USER" -d "$POSTGRES_DB"' < "$restore_file"; then
          rm -f "$restore_file"
        else
          rm -f "$restore_file"
          exit 1
        fi
      else
        rm -f "$restore_file"
        exit 1
      fi
    fi
    ;;
  purge)
    retention=${BACKUP_RETENTION_DAYS:-365}
    case "$retention" in ''|*[!0-9]*) echo "BACKUP_RETENTION_DAYS must be an integer" >&2; exit 2 ;; esac
    backup_dir=${AGENCY_BACKUP_DIR:-$agency_dir/backups}
    if [ -d "$backup_dir" ]; then
      if [ "$dry_run" -eq 1 ]; then
        find "$backup_dir" -type f -name '*.sql.gz' -mtime "+$retention" -exec sh -c 'for file do printf "DRY-RUN: would remove %s\n" "$file"; done' sh {} +
      else
        find "$backup_dir" -type f -name '*.sql.gz' -mtime "+$retention" -exec rm -f {} \;
      fi
    fi
    echo "database retention and two-pass capture/DOM pruning require application support; see runbook" >&2
    ;;
  revoke)
    compose stop
    ;;
  update)
    compose pull
    compose up --detach --remove-orphans
    ;;
  status)
    compose ps
    ;;
esac
