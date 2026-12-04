#!/bin/bash
. "$(dirname -- "${BASH_SOURCE[0]}")/paths.sh"
# usage: review.sh SLUG — prints both results' heads, finds the PR number, and runs check.sh.
R=$C6_RUNS_DIR/$1
for f in run pr; do python3 -I -c 'import json,sys
try:
    r=json.load(open(sys.argv[1]))
    print(sys.argv[2].upper()+":",r["subtype"],"error" if r["is_error"] else "ok","turn_idx",r.get("process_turn_index"));print(r["result"][:int(sys.argv[3])])
except Exception as e: print(sys.argv[2].upper()+": no JSON", e)' "$R/$f.json" $f $([ $f = run ] && echo 600 || echo 350); echo; done
N=$(grep -oE 'Nathan903/spider/pull/[0-9]+' "$R/pr.json" | tail -1 | cut -d/ -f4); echo "PR number: ${N:-none}"
[ -n "$N" ] && "$C6_ROOT/bin/check.sh" "$1" "$N"
