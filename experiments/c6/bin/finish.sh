#!/bin/bash
. "$(dirname -- "${BASH_SOURCE[0]}")/paths.sh"
# usage: finish.sh SLUG MODEL EFFORT PR_URL
# Appends the harness stats to the PR body, records the run in results.jsonl, and deletes the clone.
set -eu
SLUG=$1 M=$2 E=$3 URL=$4
R=$C6_RUNS_DIR/$SLUG
python3 -I "$C6_ROOT/bin/stats.py" "$SLUG" "$M" "$E" "$URL" > "$R/stats.md"
gh pr view "$URL" --json body --jq .body > "$R/pr_body_model.md"
{ cat "$R/pr_body_model.md"; printf '\n\n'; cat "$R/stats.md"; } > "$R/pr_body_final.md"
gh pr edit "$URL" --body-file "$R/pr_body_final.md" >/dev/null
gh pr view "$URL" --json body --jq .body | grep -q 'Run stats (measured by the harness)'
echo "$URL" > "$R/pr_url"
rm -rf "$R/spider"
echo "finished $SLUG -> $URL"
