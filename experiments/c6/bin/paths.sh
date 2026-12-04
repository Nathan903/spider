#!/bin/bash
# Generated files stay separate from the bundled historical results.
C6_ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
C6_RUNS_DIR="${C6_RUNS_DIR:-$C6_ROOT/generated/runs}"
C6_RESULTS_DIR="${C6_RESULTS_DIR:-$C6_ROOT/generated}"
export C6_ROOT C6_RUNS_DIR C6_RESULTS_DIR
