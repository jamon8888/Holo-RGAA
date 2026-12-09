#!/usr/bin/env bash
# plugin-contract.sh — Validate Claude Code plugin structure and contracts

set -euo pipefail

PLUGIN_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FAILURES=0

check_file() {
  local path="$1"
  local desc="$2"
  if [[ ! -f "$PLUGIN_ROOT/$path" ]]; then
    echo "❌ MISSING: $desc ($path)"
    FAILURES=$((FAILURES + 1))
  else
    echo "✅ EXISTS: $desc"
  fi
}

check_json_valid() {
  local path="$1"
  local desc="$2"
  if ! jq empty "$PLUGIN_ROOT/$path" 2>/dev/null; then
    echo "❌ INVALID JSON: $desc ($path)"
    FAILURES=$((FAILURES + 1))
  else
    echo "✅ VALID JSON: $desc"
  fi
}

check_manifest_fields() {
  local path="$1"
  local fields=("$@")
  for field in "${fields[@]:1}"; do
    if ! jq -e ".$field" "$PLUGIN_ROOT/$path" >/dev/null 2>&1; then
      echo "❌ MISSING FIELD: $field in $path"
      FAILURES=$((FAILURES + 1))
    fi
  done
}

echo "=== Plugin Contract Validation ==="

# Required files
check_file ".claude-plugin/plugin.json" "Plugin manifest"
check_file ".mcp.json" "MCP config"
check_file "README.md" "Documentation"
check_file "scripts/check-runtime.sh" "Runtime check script"
check_file "hooks/hooks.json" "Hooks config"

# Skills — the seven general skills plus the eight analysis-proof skills (P-09)
# and visual-remediation from #497.
# Each analysis skill must exist: a missing SKILL.md is a slash command that
# silently does not exist, exactly as for the canonical commands below.
for skill in audit triage remediate verify report guided-test criteria \
             contraste daltonisme images medias mouvement langue structure pertinence \
             visual-remediation; do
  check_file "skills/$skill/SKILL.md" "Skill: $skill"
done

# Commands — only the canonical tree has them, and a missing command file is a
# slash command that silently does not exist.
for command in audit-site audit-project generate-report remediate-visual; do
  check_file "commands/$command.md" "Command: $command"
done

# Agents
for agent in scanner remediation-planner verification-reviewer compliance-report-writer; do
  check_file "agents/$agent.md" "Agent: $agent"
done

# JSON validity
check_json_valid ".claude-plugin/plugin.json" "Plugin manifest"
check_json_valid ".mcp.json" "MCP config"
check_json_valid "hooks/hooks.json" "Hooks config"

# Manifest required fields
check_manifest_fields ".claude-plugin/plugin.json" name version description author license

# Scripts executable
if [[ -x "$PLUGIN_ROOT/scripts/check-runtime.sh" ]]; then
  echo "✅ EXECUTABLE: scripts/check-runtime.sh"
else
  echo "❌ NOT EXECUTABLE: scripts/check-runtime.sh"
  FAILURES=$((FAILURES + 1))
fi

# No API keys in tracked files
if grep -r "sk-" "$PLUGIN_ROOT" --include="*.json" --include="*.yaml" --include="*.yml" --include="*.sh" 2>/dev/null | grep -v "your-api-key" | grep -v "REDACTED" | grep -v "example" | grep -v "placeholder"; then
  echo "❌ POTENTIAL API KEY FOUND in tracked files"
  FAILURES=$((FAILURES + 1))
else
  echo "✅ NO API KEYS in tracked files"
fi

# Skill files have required front matter
for skill in audit triage remediate verify report guided-test criteria \
             contraste daltonisme images medias mouvement langue structure pertinence \
             visual-remediation; do
  if ! grep -q "^name:" "$PLUGIN_ROOT/skills/$skill/SKILL.md" 2>/dev/null; then
    echo "❌ MISSING FRONT MATTER 'name' in skills/$skill/SKILL.md"
    FAILURES=$((FAILURES + 1))
  fi
  if ! grep -q "^description:" "$PLUGIN_ROOT/skills/$skill/SKILL.md" 2>/dev/null; then
    echo "❌ MISSING FRONT MATTER 'description' in skills/$skill/SKILL.md"
    FAILURES=$((FAILURES + 1))
  fi
done

# Command and agent files have front matter too: a command with no
# `description` shows up unlabelled in `/plugin`, and an agent with no `name`
# cannot be addressed.
for command in audit-site audit-project generate-report remediate-visual; do
  if ! grep -q "^description:" "$PLUGIN_ROOT/commands/$command.md" 2>/dev/null; then
    echo "❌ MISSING FRONT MATTER 'description' in commands/$command.md"
    FAILURES=$((FAILURES + 1))
  fi
done

for agent in scanner remediation-planner verification-reviewer compliance-report-writer; do
  for field in name description; do
    if ! grep -q "^$field:" "$PLUGIN_ROOT/agents/$agent.md" 2>/dev/null; then
      echo "❌ MISSING FRONT MATTER '$field' in agents/$agent.md"
      FAILURES=$((FAILURES + 1))
    fi
  done
done

# Documented MCP tools must match the ones the server actually registers.
#
# This is the check that was missing when the README said "three tools" for a
# six-tool server, and when docs/rgaa-plugin-install.md advertised
# `rgaa_analyze` / `rgaa_remediate` / `rgaa_igt` — three names no server has
# ever registered. Both read as correct to anyone not holding server.rs open,
# so the drift is invisible without comparing the two.
#
# Both directions are derived, never hardcoded. A hardcoded phantom list only
# catches the names already known to be wrong, so the next invented tool name
# would pass; and a free-text search for a registered name matches incidental
# prose, so a tool "documented" only by being mentioned in a sentence would
# pass too. Both sides therefore read the structured lists:
#
#   README.md                  | `tool` | ... |   (the tool table)
#   docs/rgaa-plugin-install.md - `tool` - ...    (the tool bullet list)
# Paths are relative to the plugin root, which is now
# rgaa-rs/plugins/rgaa-consultant/ — two levels under rgaa-rs/, three under the
# repository root.
REPO_ROOT="$(cd "$PLUGIN_ROOT/../../.." && pwd)"
SERVER_RS="$REPO_ROOT/rgaa-rs/crates/rgaa-mcp/src/server.rs"
INSTALL_DOC="$REPO_ROOT/docs/rgaa-plugin-install.md"
INTEGRATION_DOC="$REPO_ROOT/docs/plugin-integration.md"
MARKETPLACE="$REPO_ROOT/.claude-plugin/marketplace.json"

engine_plugin=$(jq -r '.name' "$PLUGIN_ROOT/.claude-plugin/plugin.json")
# Domain plugins share the engine declared by this base plugin.
if ! jq -e '.mcpServers["rgaa-mcp"].command == "rgaa-mcp"' "$PLUGIN_ROOT/.mcp.json" >/dev/null 2>&1; then
  echo "❌ MCP ENGINE: '$engine_plugin' must declare the rgaa-mcp server"
  FAILURES=$((FAILURES + 1))
fi
for dependent_id in rgaa-compte acces-accessibility; do
  source=$(jq -r --arg name "$dependent_id" \
    '.plugins[] | select(.name == $name) | .source // empty' "$MARKETPLACE")
  if [[ -z $source ]]; then
    echo "❌ MCP ENGINE: marketplace plugin '$dependent_id' was not found"
    FAILURES=$((FAILURES + 1))
    continue
  fi
  dependent_root="$REPO_ROOT/${source#./}"
  dependent_manifest="$dependent_root/.claude-plugin/plugin.json"
  dependent_name=$(jq -r '.name' "$dependent_manifest")
  if jq -e '.mcpServers["rgaa-mcp"] != null' "$dependent_root/.mcp.json" >/dev/null 2>&1; then
    echo "❌ MCP ENGINE: '$dependent_name' must not declare a second rgaa-mcp server"
    FAILURES=$((FAILURES + 1))
  fi
  if ! jq -e --arg name "$engine_plugin" \
    '(.dependencies // []) | any(if type == "string" then . == $name else .name == $name end)' \
    "$dependent_manifest" >/dev/null 2>&1; then
    echo "❌ MCP ENGINE: '$dependent_name' must depend on '$engine_plugin'"
    FAILURES=$((FAILURES + 1))
  fi
done

# Print a markdown file from the heading matching $2 up to the next heading of
# the same or higher level.
#
# Every check below reads a slice, never the whole file, because each of these
# docs says true things elsewhere that a whole-file reading misreports:
# plugin-integration.md has a binaries table whose first column is `rgaa`
# (read as a phantom tool), and a paragraph recounting the drift this script
# exists to stop — "described three tools for a six-tool server" (read as a
# stale count). Both are correct text. A check that fails on correct text gets
# switched off, and then it guards nothing.
doc_section() {
  local file="$1" heading_re="$2"
  [[ -f $file ]] || return 0
  awk -v re="$heading_re" '
    !started && $0 ~ re {
      started = 1
      h = $0; sub(/[^#].*$/, "", h); lvl = length(h)
      next
    }
    started {
      if ($0 ~ /^#+[ \t]/) {
        h = $0; sub(/[^#].*$/, "", h)
        if (length(h) <= lvl) exit
      }
      print
    }
  ' "$file"
}

# Tool names from a markdown table's first column: | `name` | ... |
table_tools() {
  grep -oE '^\| *`[a-z_]+` *\|' 2>/dev/null | tr -d '|` ' | sort -u
}

# Tool names from a markdown bullet list: - `name` - description
bullet_tools() {
  grep -oE '^- *`[a-z_]+` +-' 2>/dev/null | sed -E 's/^- *`([a-z_]+)` +-/\1/' | sort -u
}

# Counts claimed in prose: "nine tools", "the same six tools". Markdown
# emphasis is stripped first, because the claim is as often written
# `**nine** tools` as plainly, and a checker that reads only one of the two
# forms is a checker that passes the drifted half.
count_words() {
  sed -E 's/[*_]//g' |
    grep -oiE '\b(one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|[0-9]+) tools?\b' |
    awk '{print tolower($1)}' | sort -u
}

# Normalise a count token to a number, so "nine" and "9" compare equal.
# These docs spell the count out in prose far more often than they write a
# digit, so a numeric-only comparison would skip almost every claim it is
# meant to check.
word_to_num() {
  case "$1" in
    one) echo 1 ;; two) echo 2 ;; three) echo 3 ;; four) echo 4 ;;
    five) echo 5 ;; six) echo 6 ;; seven) echo 7 ;; eight) echo 8 ;;
    nine) echo 9 ;; ten) echo 10 ;; eleven) echo 11 ;; twelve) echo 12 ;;
    thirteen) echo 13 ;; fourteen) echo 14 ;; fifteen) echo 15 ;;
    sixteen) echo 16 ;; seventeen) echo 17 ;; eighteen) echo 18 ;;
    nineteen) echo 19 ;; twenty) echo 20 ;;
    *) echo "$1" ;;
  esac
}

if [[ -f "$SERVER_RS" ]]; then
  # `explore` is a dev-only tool (feature `dev-explore`, off by default), not
  # part of the published MCP surface documented by these plugins.
  registered=$(grep -oE 'name = "[a-z_]+"' "$SERVER_RS" | sed 's/name = "//; s/"//' | sort -u | sed '/^explore$/d')
  if [[ -z "$registered" ]]; then
    echo "❌ TOOL CONTRACT: found no registered tools in server.rs (parser drifted?)"
    FAILURES=$((FAILURES + 1))
  fi

  README_DOC="$PLUGIN_ROOT/README.md"
  TOOL_SECTION_RE='^#+ .*(MCP Server|MCP tools)'

  readme_tools=$(doc_section "$README_DOC" "$TOOL_SECTION_RE" | table_tools)
  install_tools=$(doc_section "$INSTALL_DOC" "$TOOL_SECTION_RE" | bullet_tools)
  integration_tools=$(doc_section "$INTEGRATION_DOC" "$TOOL_SECTION_RE" | table_tools)

  # An empty list means the section was renamed or the list reshaped, not that
  # there is nothing to check. Reported, because silently skipping is how a
  # check stops guarding anything without anyone noticing.
  [[ -n $readme_tools ]] || {
    echo "❌ TOOL CONTRACT: no tool table found under the MCP section of README.md"
    FAILURES=$((FAILURES + 1))
  }
  [[ -n $install_tools ]] || {
    echo "❌ TOOL CONTRACT: no tool bullet list found under the MCP section of $(basename "$INSTALL_DOC")"
    FAILURES=$((FAILURES + 1))
  }
  [[ -n $integration_tools ]] || {
    echo "❌ TOOL CONTRACT: no tool table found under the MCP section of $(basename "$INTEGRATION_DOC")"
    FAILURES=$((FAILURES + 1))
  }

  undocumented=0

  # Report every registered tool absent from one doc's list ($2), named by
  # $label.
  #
  # Called for EVERY doc that enumerates the tool surface, not just the
  # README. Checking the README alone is how `lint_static` and `source_map`
  # reached master documented in one place and absent from two others: the
  # install guide listed seven tools and the integration guide six, and both
  # passed. A reader follows whichever file they opened, so a tool missing
  # from one of them is missing, full stop.
  check_documented() {
    local label="$1" documented="$2"
    [[ -z $documented ]] && return 0
    for tool in $registered; do
      if ! grep -qx "$tool" <<< "$documented"; then
        echo "❌ UNDOCUMENTED TOOL: server registers '$tool' but $label does not list it"
        FAILURES=$((FAILURES + 1))
        undocumented=$((undocumented + 1))
      fi
    done
  }
  check_documented "the README tool table" "$readme_tools"
  check_documented "$(basename "$INSTALL_DOC")" "$install_tools"
  check_documented "$(basename "$INTEGRATION_DOC")" "$integration_tools"
  if [[ $undocumented -eq 0 && -n "$registered" && -n "$readme_tools" ]]; then
    echo "✅ TOOL CONTRACT: all $(echo "$registered" | wc -w | tr -d ' ') registered tools documented in README, install and integration docs"
  fi

  # The count claimed in prose must match reality too. Every drift above was
  # accompanied by a stale number in the sentence introducing the list
  # ("seven tools", "the same six tools") that no check looked at, so the
  # docs contradicted both the server and each other while passing.
  n_registered=$(echo "$registered" | wc -w | tr -d ' ')
  miscounts=0
  for pair in \
    "README.md:$README_DOC" \
    "$(basename "$INSTALL_DOC"):$INSTALL_DOC" \
    "$(basename "$INTEGRATION_DOC"):$INTEGRATION_DOC"; do
    label=${pair%%:*}
    path=${pair#*:}
    [[ -f $path ]] || continue
    for w in $(doc_section "$path" "$TOOL_SECTION_RE" | count_words); do
      n=$(word_to_num "$w")
      if [[ $n != "$n_registered" ]]; then
        echo "❌ STALE TOOL COUNT: $label says '$w tools' but the server registers $n_registered"
        FAILURES=$((FAILURES + 1))
        miscounts=$((miscounts + 1))
      fi
    done
  done
  if [[ $miscounts -eq 0 && -n $registered ]]; then
    echo "✅ TOOL CONTRACT: prose tool counts agree with the $n_registered registered tools"
  fi

  # Reverse: every documented name must be a registered tool. Derived from
  # the same structured lists, so an invented name fails whatever it is
  # called — not only the three that were wrong when this check was written.
  phantoms=0
  check_phantoms() {
    local label="$1"
    shift
    for name in "$@"; do
      if ! grep -qx "$name" <<< "$registered"; then
        echo "❌ PHANTOM TOOL: $label documents '$name', which no server registers"
        FAILURES=$((FAILURES + 1))
        phantoms=$((phantoms + 1))
      fi
    done
  }
  # shellcheck disable=SC2086
  check_phantoms "README.md" $readme_tools
  # shellcheck disable=SC2086
  check_phantoms "$(basename "$INSTALL_DOC")" $install_tools
  # shellcheck disable=SC2086
  check_phantoms "$(basename "$INTEGRATION_DOC")" $integration_tools
  if [[ $phantoms -eq 0 ]]; then
    echo "✅ TOOL CONTRACT: no phantom tool names in README.md, $(basename "$INSTALL_DOC") or $(basename "$INTEGRATION_DOC")"
  fi
else
  echo "⚠️  SKIP TOOL CONTRACT: $SERVER_RS not found (plugin checked out standalone)"
fi

# The Claude Code CLI ships the authoritative validator for the manifest, the
# hooks file and the skill/agent/command front matter. It knows things this
# script cannot: `author` must be an object and `repository` a string (the
# manifest had them the other way round and passed every check above), and an
# unquoted ${CLAUDE_PLUGIN_ROOT} in a hook command splits on a path with a
# space. Run it when the CLI is on PATH; skip, loudly, when it is not, since a
# CI image without `claude` must not silently drop the strongest check here.
if command -v claude >/dev/null 2>&1; then
  for target in "$PLUGIN_ROOT" "$PLUGIN_ROOT/skills" "$PLUGIN_ROOT/agents" \
                "$PLUGIN_ROOT/commands" "$REPO_ROOT/.claude-plugin/marketplace.json"; do
    if claude plugin validate --strict "$target" >/tmp/rgaa-validate.$$ 2>&1; then
      echo "✅ CLAUDE VALIDATE: $(basename "$target")"
    else
      echo "❌ CLAUDE VALIDATE failed for $(basename "$target"):"
      sed 's/^/    /' /tmp/rgaa-validate.$$
      FAILURES=$((FAILURES + 1))
    fi
    rm -f /tmp/rgaa-validate.$$
  done
else
  echo "⚠️  SKIP CLAUDE VALIDATE: the claude CLI is not on PATH"
fi

# The marketplace entry and the plugin manifest must agree on name and version,
# or `claude plugin install` resolves a plugin whose manifest says something
# else — and `claude plugin tag` refuses to cut a release at all.
MARKETPLACE="$REPO_ROOT/.claude-plugin/marketplace.json"
if [[ -f $MARKETPLACE ]] && command -v jq >/dev/null 2>&1; then
  plugin_name=$(jq -r '.name' "$PLUGIN_ROOT/.claude-plugin/plugin.json")
  plugin_version=$(jq -r '.version' "$PLUGIN_ROOT/.claude-plugin/plugin.json")
  entry=$(jq -r --arg src "./${PLUGIN_ROOT#"$REPO_ROOT"/}" \
    '.plugins[] | select(.source == $src)' "$MARKETPLACE")
  if [[ -z $entry ]]; then
    echo "❌ MARKETPLACE: no entry in marketplace.json points at this plugin"
    FAILURES=$((FAILURES + 1))
  else
    for field in name version; do
      declare -n want="plugin_$field"
      got=$(jq -r ".$field // empty" <<< "$entry")
      if [[ $got != "$want" ]]; then
        echo "❌ MARKETPLACE: entry $field is '$got' but plugin.json says '$want'"
        FAILURES=$((FAILURES + 1))
      fi
    done
    [[ $FAILURES -eq 0 ]] && echo "✅ MARKETPLACE: entry agrees with plugin.json ($plugin_name $plugin_version)"
  fi
else
  echo "⚠️  SKIP MARKETPLACE CHECK: marketplace.json or jq missing"
fi

# RGAA references. The criteria skill once shipped a catalog written from memory
# (wrong topics, wrong titles) and guided-test mapped keyboard tests to 12.1 —
# the navigation-systems criterion. The skill is now generated from the official
# data and every cited criterion is checked against it.
# Évaluation des huit skills d'analyse (P-09 §4.1) : appels run_analysis_plugin,
# aucune écriture de statut (R7), commande models pull, et fixture Preuve.
if bash "$PLUGIN_ROOT/tests/skills-eval.sh" >/dev/null 2>&1; then
  echo "✅ P-09: les huit skills d'analyse passent l'évaluation contractuelle"
else
  echo "❌ P-09: évaluation des skills d'analyse échouée (bash tests/skills-eval.sh)"
  FAILURES=$((FAILURES + 1))
fi

if command -v python3 >/dev/null 2>&1; then
  if python3 -I "$PLUGIN_ROOT/scripts/gen-criteria-skill.py" --check; then
    echo "✅ RGAA: skills/criteria/SKILL.md matches the official RGAA 4.1.2 data"
  else
    FAILURES=$((FAILURES + 1))
  fi
  if python3 -I "$PLUGIN_ROOT/scripts/check-criteria-refs.py"; then
    echo "✅ RGAA: every criterion cited by skills, commands and agents exists and guided tests cite the right ones"
  else
    FAILURES=$((FAILURES + 1))
  fi
else
  echo "⚠️  SKIP RGAA REFERENCE CHECKS: python3 missing"
fi

echo
if [[ $FAILURES -eq 0 ]]; then
  echo "✅ ALL CONTRACT CHECKS PASSED"
  exit 0
else
  echo "❌ $FAILURES CONTRACT CHECK(S) FAILED"
  exit 1
fi
