#!/bin/bash
. "$(dirname -- "${BASH_SOURCE[0]}")/paths.sh"
# usage: run_one.sh SLUG MODEL EFFORT [GOAL_PROMPT_FILE]
# Fresh clone -> /goal proof run (4h cap) -> add fork remote -> PR step in the same session (1h cap).
set -u
SLUG=$1 M=$2 E=$3
ROOT=$C6_ROOT
R=$C6_RUNS_DIR/$SLUG
C=$R/spider
if [ -e "$R" ]; then printf "Run already exists: %s\n" "$R" >&2; exit 1; fi
mkdir -p "$R" "$C6_RESULTS_DIR"
cp "${4:-$ROOT/prompt_goal.txt}" "$R/prompt_goal.txt" || exit 1
cp "$ROOT/prompt_pr.txt" "$R/prompt_pr.txt" || exit 1
git clone -q https://github.com/y-scope/spider.git "$C" || { echo clone-failed > "$R/run.exit"; exit 1; }
git -C "$C" checkout -q -B main 38a6fd81d50e87e227c26e516d23b4ce0ce3b5b1 || exit 1
printf "%s\n" "38a6fd81d50e87e227c26e516d23b4ce0ce3b5b1" > "$R/base_commit"
claude --version > "$R/harness_version"
cp "$ROOT/notionsdoc.md" "$C/notionsdoc.md"

SID=$(python3 -I -c 'import uuid; print(uuid.uuid4())')
echo "$SID" > "$R/session_id"
SETTINGS=$(python3 -I -c 'import json, sys; m = sys.argv[1]; print(json.dumps({"env": {k: m for k in ["ANTHROPIC_DEFAULT_HAIKU_MODEL", "ANTHROPIC_DEFAULT_SONNET_MODEL", "ANTHROPIC_DEFAULT_OPUS_MODEL", "ANTHROPIC_DEFAULT_FABLE_MODEL", "CLAUDE_CODE_SUBAGENT_MODEL"]}}))' "$M")
AGENTS=$(python3 -I "$ROOT/bin/agents_inherit.py")
FLAGS=(--model "$M" --effort "$E" --settings "$SETTINGS" --agents "$AGENTS" --dangerously-skip-permissions --output-format json)

cd "$C" || exit 1
date -u +%FT%TZ > "$R/proof_start"
timeout 4h claude -p "$(cat "$R/prompt_goal.txt")" --session-id "$SID" "${FLAGS[@]}" </dev/null >"$R/run.json" 2>"$R/run.stderr"
echo $? > "$R/run.exit"
date -u +%FT%TZ > "$R/proof_end"

# An API error (e.g. gateway 503) ends the run early; don't open a PR from unfinished work.
if python3 -I -c 'import json, sys; sys.exit(0 if json.load(open(sys.argv[1]))["is_error"] else 1)' "$R/run.json" 2>/dev/null; then
    echo skipped-api-error > "$R/pr.exit"
    exit 0
fi

git remote add fork https://github.com/Nathan903/spider.git
timeout 1h claude -p "$(cat "$R/prompt_pr.txt")" --resume "$SID" "${FLAGS[@]}" </dev/null >"$R/pr.json" 2>"$R/pr.stderr"
echo $? > "$R/pr.exit"
date -u +%FT%TZ > "$R/pr_end"
