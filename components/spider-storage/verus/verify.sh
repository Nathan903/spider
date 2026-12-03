#!/usr/bin/env bash

# Verifies the proofs of this crate with the `verus` binary on `PATH`.
#
# `spider-core` is type-checked first with the Rust toolchain that Verus was built for, because
# Verus reads `TaskState` from it.

set -o errexit
set -o nounset
set -o pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "${script_dir}/../../.." && pwd)"
target_dir="${script_dir}/target"

toolchain="$(verus --version | sed -n 's/^ *Toolchain: *//p')"
cargo "+${toolchain}" check --quiet --manifest-path "${repo_root}/Cargo.toml" \
    --package spider-core --target-dir "${target_dir}"

spider_core_rmeta="$(ls -t "${target_dir}"/debug/deps/libspider_core-*.rmeta | head -n 1)"
verus "${script_dir}/src/lib.rs" --crate-name spider_storage_verus --crate-type=lib \
    --edition=2024 --out-dir "${target_dir}" \
    --extern "spider_core=${spider_core_rmeta}" \
    -L "dependency=${target_dir}/debug/deps" \
    "$@"
