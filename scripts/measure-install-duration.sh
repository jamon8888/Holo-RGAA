#!/usr/bin/env bash
# Mesure l'installation dans un HOME jetable ; la validation sur un poste vierge
# (macOS et Windows) reste une opération manuelle.
set -euo pipefail

if (($# == 0)); then
  echo "usage: $0 <commande d'installation> [args...]" >&2
  echo "exemple: $0 ./install.sh --build" >&2
  exit 64
fi

tmp_home=$(mktemp -d)
trap 'rm -rf "$tmp_home"' EXIT

start=$(date +%s)
HOME="$tmp_home" CODEX_HOME="$tmp_home/.codex" "$@"
finish=$(date +%s)
elapsed=$((finish - start))
printf 'durée_installation_secondes=%d\n' "$elapsed"
if ((elapsed >= 600)); then
  printf 'résultat=échec (seuil PRD: moins de 10 minutes)\n' >&2
  exit 1
fi
printf 'résultat=réussi (mesure locale ; poste vierge macOS/Windows à confirmer manuellement)\n'
