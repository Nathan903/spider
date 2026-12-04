#!/bin/bash
. "$(dirname -- "${BASH_SOURCE[0]}")/paths.sh"
# usage: wait.sh SLUG — waits up to 265 s for the run's PR step to finish, then prints its state.
R=$C6_RUNS_DIR/$1; end=$((SECONDS+265))
until [ -f "$R/pr.exit" ] || [ $SECONDS -ge $end ]; do sleep 10; done
echo "$(date -u +%T) start=$(cat "$R/proof_start" 2>/dev/null) run.exit=$(cat "$R/run.exit" 2>/dev/null) pr.exit=$(cat "$R/pr.exit" 2>/dev/null)"
