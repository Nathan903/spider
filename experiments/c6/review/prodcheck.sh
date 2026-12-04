#!/bin/bash
# usage: prodcheck.sh REF... — run workspace clippy and spider-storage unit tests for each ref.
set -euo pipefail
if [[ $# == 0 ]]; then
    printf 'usage: %s REF...\n' "$0" >&2
    exit 2
fi
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
review=$(realpath -m -- "${C6_REVIEW_DIR:-$here/../generated/review}")
out=$(realpath -m -- "$review/prodcheck")
historical=$(realpath -m -- "$here/prodcheck")
if [[ "$out" == "$historical" || "$out" == "$historical/"* ]]; then
    printf 'C6_REVIEW_DIR would overwrite bundled production checks\n' >&2
    exit 2
fi
repo=$review/spider
export CARGO_TARGET_DIR=$(realpath -m -- "${CARGO_TARGET_DIR:-$review/prodcheck-target}")
mkdir -p -- "$out"
for ref in "$@"; do
    sha=$(git -C "$repo" rev-parse --verify --end-of-options "$ref^{commit}")
    name=${ref//\//_}
    (
        work=$(mktemp -d)
        trap 'rm -rf -- "$work"' EXIT
        git -C "$repo" archive "$sha" | tar -x -C "$work"
        cd -- "$work"
        c=0 t=0
        cargo +nightly clippy --workspace --all-targets --all-features -- -D warnings > "$out/$name.clippy.log" 2>&1 || c=$?
        cargo test -p spider-storage --lib > "$out/$name.test.log" 2>&1 || t=$?
        {
            printf 'ref=%s clippy_exit=%s test_exit=%s\n' "$ref" "$c" "$t"
            grep -E '^(error|warning)(\[|:)' "$out/$name.clippy.log" | sort | uniq -c | head -5 || true
            grep -E '^test result:' "$out/$name.test.log" || true
        } > "$out/$name.txt"
    )
    cat -- "$out/$name.txt"
done
