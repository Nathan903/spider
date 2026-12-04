# C6 evaluation replay

This directory contains evaluation scripts and evidence for PRs #15–34. `mutants/`, `prodcheck/`, `evaluations/`, `verdict.txt` and `cost.json` contain recorded results, not replay outputs. Paths, timings and tool diagnostics inside those files and `model_mutation_protocol.md` are from the original machine. The scripts do not use those paths.

The commands below run from this directory. They need Python 3, Git, Bash, tar and (for model patch replay) GNU patch. None calls a model. Builds additionally need `verus` on `PATH`, Cargo/Rust and the appropriate toolchains (see `../manifest.json` for the original Verus version, toolchain and platform). PR #19 also needs `cargo-verus` on `PATH`.

## Restore the saved sources offline

```sh
python3 -IB setup_sources.py --from-bundle
```

This restores the 20 result branches from `../proof-branches.bundle` and obtains their base from this archive repository's Git history. It makes no network requests. A shallow checkout must contain the base commit. The analysis repository and pin checks are the same as in the network path below.

## Fetch the pinned sources

```sh
python3 -IB setup_sources.py
```

This creates a separate bare repo at `../generated/review/spider` and sets `main` to the pinned base and `pr-15` through `pr-34` to the pinned PR commits. It fetches `refs/pull/N/head` from the manifest's fork. If a PR head moved, the command stops before updating the analysis refs. `--use-pinned-heads` explicitly opts in to trying the exact original commit by SHA; it still fails if the pinned commit is unavailable. It never uses a moved head in place of the pinned one or fetches proofs into the experiment's agent clones.

`C6_REVIEW_DIR` overrides the generated output directory (including its `spider` repo). Use a separate directory, not one containing historical evidence. Reruns can replace earlier *generated* results at that path. `C6_RUNS_DIR` overrides the default read-only input directory `../runs`; the measurement lists remain `../results.jsonl` and `../results_codex.jsonl`.

## Mutations

```sh
python3 -IB prod_mutate.py 15                  # one PR's baseline, M1–M6 and W1
for pr in {15..33}; do python3 -IB prod_mutate.py "$pr"; done
BYPASS=1 python3 -IB prod_mutate.py 27
BYPASS=1 python3 -IB prod_mutate.py 31

python3 -IB audit_model.py 16                  # one PR's baseline and six saved patches
python3 -IB audit_model.py                     # all 78 saved patches across 13 PRs
```

Production variants apply the exact replacements in `mutants.py`, then run the PR's verifier. Refactored PR #34 uses the saved `prod-M*.patch` and `prod-W1.patch` edits instead, preserving the same semantic bugs. A missing source anchor or patch is an error, not an unmodified test. Check that the baseline passes and that `applied_to` is non-null for the mutant before interpreting a failure. PRs #27 and #31 have source hash pins that can stop verification before the proof sees a mutant. `BYPASS=1` updates only that pin, in the disposable copy, to test the proof separately. These results use the `-pinbypass` suffix so they remain distinct from ordinary production runs.

The model audit reads the bundled `mutants/pr-N/model-M*.patch` without editing it, applies each patch to a fresh copy and writes `audit.json`. See `model_mutation_protocol.md` for how the original reviewers constructed the patches. Check that the baseline passes: an infrastructure failure is not evidence that the proof caught a mutant. Both scripts write under `../generated/review/mutants/pr-N/` by default.

PR #19 upstream hard-codes four absolute Verus source dependencies in `verus/c6/Cargo.toml`. To rerun off the original machine, explicitly set `CARGO_VERUS_DIR` to the compatible Verus `source` directory containing `vstd`, `builtin`, `builtin_macros` and `state_machines_macros`. The harness reports this override and remaps those four Cargo paths only in its temporary copy; it does not change the pinned commit, proof, or evidence.

PR #34 also requires `cargo-verus` on `PATH` and `CARGO_VERUS_DIR` pointing to the matching Verus source directory. Its normal command is `cargo verus verify -p spider-storage`, with a temporary Cargo patch selecting that source tree's `vstd`; the replay helper supplies the patch without altering the pinned branch. After setting those prerequisites, run `python3 -IB prod_mutate.py 34` to replay its baseline and seven edits.

For PR #34's strict-mode evidence, do not count Cargo's cached success as verification. An entirely fresh strict dependency build rejected trusted vstd assumptions before reaching storage. The application-level result was obtained by verifying dependencies normally, then forcing the unchanged storage source to recheck under `--no-cheating`. [evaluations/pr-34.json](evaluations/pr-34.json) records the commands, source hashes and all three attempts. The crate-local check rejects exactly its three declared `TaskState` contracts.

## Clippy, tests and verdicts

```sh
bash prodcheck.sh main pr-15 pr-16 pr-25 pr-28 pr-29 pr-31
python3 -IB specs.py 16
python3 -IB verdict.py
```

`prodcheck.sh` runs nightly Clippy for all workspace targets and features with warnings denied, plus `cargo test -p spider-storage --lib`. It records per-command exits, logs and summaries under `../generated/review/prodcheck/`, using a separate Cargo target cache. `specs.py` prints proof signatures and contracts; `verdict.py` prints selected sentences from the saved model PR bodies and pinned PR READMEs. Neither writes files.

## Cost estimate

`python3 -IB cost.py` prints reconstructed proof-only USD list-price estimates to stdout. It uses the archived rate table and context thresholds in the script, not current prices or billed spend. Usage comes from each run's `proof_cost_inputs.jsonl`, which contains token counts without transcript content. Claude Code uses deduplicated per-request usage before the PR prompt, with unmatched aggregate usage priced at the base tier. Codex uses deltas of cumulative proof usage before the PR step. DeepSeek's off-peak rate selection uses the recorded proof start and end times.

PR #34's exported inputs also contain a signed `aggregate_adjustment`: its per-message usage differs from the final harness aggregate. That row reconciles the totals and is not counted as another request. The estimate uses the final aggregate, and [its reconciliation record](../runs/deepseek-v4-1-flash-production/usage_reconciliation.json) preserves the discrepancy.

If a fresh run lacks `proof_cost_inputs.jsonl`, the script reads local transcripts instead (`C6_CLAUDE_PROJECTS_DIR` or `C6_CODEX_SESSIONS_DIR` can override their default home-directory locations). The Codex fallback requires the original run location in `C6_RUNS_DIR` to match the clone path in rollout metadata. The bundled calculations do not need local transcripts.
