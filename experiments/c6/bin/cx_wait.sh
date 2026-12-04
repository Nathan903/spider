#!/bin/bash
. "$(dirname -- "${BASH_SOURCE[0]}")/paths.sh"
# usage: cx_wait.sh SLUG — waits up to 265 s for the Codex run's PR step to finish, then prints its state.
R=$C6_RUNS_DIR/codex-$1; end=$((SECONDS+265))
until [ -f "$R/pr_end" ] || ! tmux has-session -t "cx-$1" 2>/dev/null || [ $SECONDS -ge $end ]; do sleep 10; done
T=$(cat "$R/thread_id" 2>/dev/null); S=""
[ -n "$T" ] && S=$(python3 -I -c 'import sqlite3,os,sys;r=sqlite3.connect(os.path.expanduser("~/.codex/goals_1.sqlite")).execute("select status,tokens_used,time_used_seconds from thread_goals where thread_id=?",(sys.argv[1],)).fetchone();print(r)' "$T")
echo "$(date -u +%T) start=$(cat "$R/proof_start" 2>/dev/null) goal=$S outcome=$(cat "$R/proof_outcome" 2>/dev/null) pr_end=$(cat "$R/pr_end" 2>/dev/null) tmux=$(tmux has-session -t "cx-$1" 2>/dev/null && echo up || echo down)"
