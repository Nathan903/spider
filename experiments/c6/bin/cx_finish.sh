#!/bin/bash
. "$(dirname -- "${BASH_SOURCE[0]}")/paths.sh"
# usage: cx_finish.sh SLUG MODEL EFFORT PR_URL — appends stats to the PR, records data, quits Codex, deletes the clone.
set -eu
SLUG=$1 M=$2 E=$3 URL=$4
R=$C6_RUNS_DIR/codex-$SLUG
python3 -I "$C6_ROOT/bin/cx_stats.py" "$SLUG" "$M" "$E" "$URL" > "$R/stats.md"
gh pr view "$URL" --json body --jq .body > "$R/pr_body_model.md"
{ cat "$R/pr_body_model.md"; printf '\n\n'; cat "$R/stats.md"; } > "$R/pr_body_final.md"
gh pr edit "$URL" --body-file "$R/pr_body_final.md" >/dev/null
gh pr view "$URL" --json body --jq .body | grep -q 'Run stats (measured by the harness)'
echo "$URL" > "$R/pr_url"
tmux kill-session -t "cx-$SLUG" 2>/dev/null || true
rm -rf "$R/spider"
python3 -I - "$R/spider" <<'PY'
import os, re, sys
p = os.path.expanduser("~/.codex/config.toml")
s = open(p).read()
s2 = re.sub(r'\n*\[projects\."' + re.escape(sys.argv[1]) + r'"\]\ntrust_level = "trusted"\n?', "\n", s)
open(p, "w").write(s2.rstrip("\n") + "\n")
PY
echo "finished codex-$SLUG -> $URL"
