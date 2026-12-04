#!/bin/bash
. "$(dirname -- "${BASH_SOURCE[0]}")/paths.sh"
# usage: check.sh SLUG PR_NUMBER — shows the PR's base/head/commits next to the clone's local commits, and checks the body.
R=$C6_RUNS_DIR/$1
gh pr view "$2" --repo Nathan903/spider --json url,baseRefName,headRefName,headRepositoryOwner,commits,state --jq '{url,base:.baseRefName,head:.headRefName,owner:.headRepositoryOwner.login,state,commits:[.commits[].oid[0:7]]}'
echo "local: $(git -C "$R/spider" log --format=%h 38a6fd81d50e87e227c26e516d23b4ce0ce3b5b1..HEAD | tr '\n' ' ') branch=$(git -C "$R/spider" branch --show-current) dirty=$(git -C "$R/spider" status --porcelain | grep -v notionsdoc.md | wc -l)"
B=$(gh pr view "$2" --repo Nathan903/spider --json body --jq .body)
for p in 'do not see or use the existing proofs' 'you may assume the reset function' 'Run the proofs and report'; do grep -qF "$p" <<<"$B" && echo "prompt-ok: $p" || echo "prompt-MISSING: $p"; done
grep -qiE 'claude ?code' <<<"$B" && echo "harness-ok" || echo "harness-MISSING"
