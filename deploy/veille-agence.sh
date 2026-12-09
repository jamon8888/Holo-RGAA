#!/bin/sh
set -eu

: "${RGAA_API_URL:?RGAA_API_URL is required}"
: "${RGAA_API_KEY:?RGAA_API_KEY is required}"

limit=${RGAA_VEILLE_LIMIT:-1000}
accounts=$(curl --fail --silent --show-error \
  -H "Authorization: Bearer $RGAA_API_KEY" \
  "$RGAA_API_URL/v1/comptes?limit=$limit")

printf '%s\n' "$accounts" | jq -e 'type == "array"' >/dev/null
printf '%s\n' "$accounts" | jq -r '.[].id' | while IFS= read -r account_id; do
  urls=$(curl --fail --silent --show-error \
    -H "Authorization: Bearer $RGAA_API_KEY" \
    "$RGAA_API_URL/v1/comptes/$account_id/actifs" \
    | jq -c '[.[] | select(.type_actif == "url") | .valeur]')
  [ "$(printf '%s' "$urls" | jq 'length')" -gt 0 ] || continue
  curl --fail --silent --show-error -X POST \
    -H "Authorization: Bearer $RGAA_API_KEY" \
    -H 'Content-Type: application/json' \
    -d "$(jq -cn --argjson urls "$urls" '{urls: $urls}')" \
    "$RGAA_API_URL/v1/batches" >/dev/null
done
