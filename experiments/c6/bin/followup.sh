#!/bin/bash
. "$(dirname -- "${BASH_SOURCE[0]}")/paths.sh"
# usage: followup.sh SLUG MODEL EFFORT MESSAGE
# Sends a supervisor correction to the run's session (same model and flags). The new cumulative
# result becomes pr.json; the earlier one is kept as pr.N.json. The message is logged in followups.txt.
set -u
SLUG=$1 M=$2 E=$3 MSG=$4
ROOT=$C6_ROOT
R=$C6_RUNS_DIR/$SLUG
SID=$(cat "$R/session_id")
SETTINGS=$(python3 -I -c 'import json, sys; m = sys.argv[1]; print(json.dumps({"env": {k: m for k in ["ANTHROPIC_DEFAULT_HAIKU_MODEL", "ANTHROPIC_DEFAULT_SONNET_MODEL", "ANTHROPIC_DEFAULT_OPUS_MODEL", "ANTHROPIC_DEFAULT_FABLE_MODEL", "CLAUDE_CODE_SUBAGENT_MODEL"]}}))' "$M")
AGENTS=$(python3 -I "$ROOT/bin/agents_inherit.py")
n=1; while [ -f "$R/pr.$n.json" ]; do n=$((n+1)); done
mv "$R/pr.json" "$R/pr.$n.json"
printf '%s\n' "$MSG" >> "$R/followups.txt"
cd "$R/spider" || exit 1
timeout 1h claude -p "$MSG" --resume "$SID" --model "$M" --effort "$E" --settings "$SETTINGS" --agents "$AGENTS" --dangerously-skip-permissions --output-format json </dev/null >"$R/pr.json" 2>"$R/pr.$n.stderr"
echo $? > "$R/pr.exit"
date -u +%FT%TZ > "$R/pr_end"
python3 -I -c 'import json,sys; r=json.load(open(sys.argv[1])); print(r["subtype"], r["is_error"]); print(r["result"][:800])' "$R/pr.json"
