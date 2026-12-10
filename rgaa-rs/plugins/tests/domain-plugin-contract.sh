#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
plugins=(deliv secu obso ia moteurs-ia traceurs perf design video depot)
groups=(deliv secu obso ia moteurs_ia traceurs perf design video depot)
for i in "${!plugins[@]}"; do
  plugin="rgaa-${plugins[$i]}"
  dir="$ROOT/$plugin"
  test -f "$dir/.claude-plugin/plugin.json"
  test -f "$dir/.mcp.json"
  test -f "$dir/skills/audit/SKILL.md"
  test -f "$dir/commands/audit.md"
  test -f "$dir/agents/auditeur.md"
  jq -e --arg group "${groups[$i]}" \
    '.mcpServers["rgaa-mcp"].args == ["--groups", $group] and (.mcpServers["rgaa-mcp"].command == "rgaa-mcp")' \
    "$dir/.mcp.json" >/dev/null
  jq -e '(.dependencies // []) | length == 0' "$dir/.claude-plugin/plugin.json" >/dev/null
  if grep -rnF '\`' "$dir"; then
    echo "escaped backticks render literally in: $plugin" >&2
    exit 1
  fi
  if grep -rniE '€|euros?|prix|montant|regle[_ -]?id|opportunit' "$dir/skills"; then
    echo "domain plugin contains business logic: $plugin" >&2
    exit 1
  fi
done
compte="$ROOT/rgaa-compte"
for path in .claude-plugin/plugin.json .mcp.json commands/brief.md skills/brief/SKILL.md skills/onboarding/SKILL.md skills/cartographie/SKILL.md skills/strategie/SKILL.md skills/commercial/SKILL.md skills/veille/SKILL.md agents/onboarding.md agents/cartographie.md agents/stratege.md agents/commercial.md agents/veille.md; do
  test -f "$compte/$path"
done
jq -e '.mcpServers["rgaa-mcp"].args == ["--groups", "compte"]' "$compte/.mcp.json" >/dev/null
if grep -rniE '€|euros?|prix|montant|regle[_ -]?id|opportunit' "$compte/skills"; then
  echo "compte plugin contains business logic: rgaa-compte" >&2
  exit 1
fi
echo "domain plugin contracts passed"
