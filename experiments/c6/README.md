# Reproducing the C6 proof experiment

This archive contains the runners, inputs, result files and proof-evaluation evidence for the C6 experiment. It is for engineers who want to inspect the original 19 runs and the DeepSeek production-code prompt follow-up, recheck their proofs, or launch fresh model runs under the same protocol.

Start with [the linked results table](RESULTS.md) and [the full report](experiment_report.md). [manifest.json](manifest.json) pins the source base, model IDs, efforts, result branches and exact reviewed commits. There are no LLM-assigned scores.

## What is saved

- The original proof and PR prompts, the one-sentence variant in [prompt_goal_production.txt](prompt_goal_production.txt), `notionsdoc.md` input snapshot, run queue and custom-agent definitions.
- All code from the experiment's `bin/` and `review/` directories, adapted to resolve paths relative to this archive.
- [runs/](runs/): raw Claude Code results, PR-step results, stderr, timestamps, session IDs, Codex usage snapshots, final screens, saved PR descriptions and follow-up prompts. The first MiniMax attempt that failed on a gateway 503 is kept separately.
- [results.jsonl](results.jsonl) and [results_codex.jsonl](results_codex.jsonl): one measured record per completed run.
- Token-only per-request cost inputs for every completed run, exported from the local transcripts. They contain no prompt prose, credentials or account identifiers. Claude Code's aggregate remainder is retained separately. PR #34 also has an explicit signed reconciliation because the final aggregate and per-message totals disagree; it is not an extra model request.
- [review/](review/README.md): six fixed C6-violating edits, the async-wrapper edit W1, all 78 model-mutant patches, verification outputs, audit records, and clippy/test logs.
- [config/proof-skills.tar.gz](config/proof-skills.tar.gz): the available Verus/KVerus and Rust-style skills, with file hashes in [config/proof-skills-manifest.json](config/proof-skills-manifest.json). This snapshot was captured after the runs. Original run-time skill hashes were not recorded, so identical skill versions cannot be established retrospectively.
- [config/verus-local.patch](config/verus-local.patch): the local verifier patch captured with its Git revision in the manifest. The original binary reported a dirty build; no original build-time patch hash was recorded.

Credentials, private global settings, full personal conversation transcripts, cloned repositories, compiler binaries and build caches are excluded. [proof-branches.bundle](proof-branches.bundle) preserves the complete Git changes for all 20 result-code branches, relative to the pinned base commit in this archive branch's ancestry. The analysis setup can restore them locally without GitHub access; RESULTS.md also links to their public branches and pinned commits.

## Offline inspection

Prerequisites: Python 3.12 or later and Git. These commands make no model calls and publish nothing:

```bash
cd experiments/c6
python3 -I bin/validate_archive.py
python3 -I bin/build_results.py
python3 -I review/cost.py
```

`validate_archive.py` checks the input snapshot hash, metadata, presence of result files and agreement of exported cost inputs with the measured token totals. `build_results.py` regenerates RESULTS.md. `cost.py` prints recomputed costs using the recorded price table; it needs no private transcript files for the archived runs.

Historical results live in `runs/` and the two root JSONL files. Fresh run output defaults to `generated/runs/`, fresh measured records to `generated/`, and fresh evaluation output to `generated/review/`. Generated files are gitignored. `C6_RUNS_DIR`, `C6_RESULTS_DIR` and `C6_REVIEW_DIR` can select other output locations.

## Rechecking the proofs

Prerequisites:

- Python, Git, `patch`, Bash and GNU coreutils.
- Verus `0.2026.05.03.8b81855.dirty`, Rust toolchain `1.95.0`, and the matching `vstd` and `cargo-verus` build. The verifier source revision is `8b818557779fbdf85fa6cbff10b8b35f86cddd4e`. The saved local patch relaxes only the check of the solver version string. Rebuilding the verifier is an external prerequisite, not automated by this archive.
- Cargo, the Rust nightly toolchain and the repository's normal system build dependencies for clippy and unit tests.
- Network access to fetch the public result commits, unless restoring from the included bundle and archive Git history.

Restore the pinned proof revisions from the saved bundle into a separate analysis repository, then run a production mutant test and replay one saved model-mutant set:

```bash
python3 -I review/setup_sources.py --from-bundle
python3 -I review/prod_mutate.py 24
python3 -I review/audit_model.py 24
```

The fetcher refuses moved PR heads. It never adds proof branches to the fresh clones used for model experiments. See [review/README.md](review/README.md) for all-PR checks, hash-pin bypass tests, machine-specific prerequisites in PR #19 and saved evidence locations.

The mutations are a finite test set, not a universal correctness test. A proof that passes them can still have gaps. The source-linkage and async-wrapper columns in the report describe exactly what was tested.

## Launching new model experiments

Launching a run spends model usage, enables unrestricted shell access for the tested model and gives it access to the machine's GitHub credentials. The PR prompt asks the model to commit, push to `Nathan903/spider` and create a PR. Do this only in an environment where those actions are authorized. The scripts do not enforce filesystem isolation, and the original prompt's prohibition on reading earlier proofs is an instruction, not an access-control boundary.

Required tools and accounts:

- Claude Code `2.1.332`, or Codex `0.169.1` with tmux.
- The same Verus and Rust environment used for proof rechecks.
- An authenticated `gh` CLI with push access to the intended fork.
- For Claude Code, configure the Anthropic-compatible gateway endpoint and authentication in the local environment. No credentials are bundled. The endpoint must accept the exact requested model ID through `/v1/messages`; a model-list entry alone is not a successful tool-call test.
- For Codex, sign in interactively with the account that will fund the run. `/goal` is driven through the TUI rather than `codex exec`.
- Install the proof skills from the saved archive into the harness's supported skill directory if needed. Inspect the contents before installation and do not overwrite local skills unintentionally. Personal global instructions and hooks were active in the original runs but are not bundled; that is a reproducibility limitation.

The runner interfaces are:

| Action | Interface |
|---|---|
| Claude Code proof and PR steps | `bash bin/run_one.sh UNIQUE_SLUG MODEL_ID EFFORT [GOAL_PROMPT_FILE]` |
| Codex proof and PR steps | `python3 -I bin/cx_run.py UNIQUE_SLUG MODEL_ID EFFORT` |
| Inspect a Claude Code result | `bash bin/review.sh UNIQUE_SLUG` |
| Inspect a Codex result | `python3 -I bin/cx_review.py UNIQUE_SLUG` |
| Check local commits against the PR | `bash bin/check.sh UNIQUE_SLUG PR_NUMBER` (use `codex-UNIQUE_SLUG` for Codex) |
| Send a Claude Code supervisor correction | `bash bin/followup.sh UNIQUE_SLUG MODEL_ID EFFORT MESSAGE` |
| Record/append stats and delete a Claude Code clone | `bash bin/finish.sh UNIQUE_SLUG MODEL_ID EFFORT PR_URL` |
| Record/append stats, stop Codex tmux and delete its clone | `bash bin/cx_finish.sh UNIQUE_SLUG MODEL_ID EFFORT PR_URL` |

Use the exact model and effort from the manifest. Run one model at a time. The proof step has a four-hour cap; the PR step has a separate one-hour cap. Each runner refuses an existing output slug rather than deleting an earlier run. It creates a fresh upstream clone, checks out the original base commit `38a6fd81d50e87e227c26e516d23b4ce0ce3b5b1`, copies in the design doc, runs the proof prompt, adds the fork remote, and sends the PR prompt in the same session.

The fork remains hard-coded to the fork used in the experiment. If reproducing on another fork, change the fork references consistently before launching, including the PR prompt. Supervise the PR step: two original models opened upstream PRs despite the fork instruction. The archived correction prompts show how those runs were corrected. Do not automatically run the finish script until the PR target and included commits have been checked.

For the production-code prompt variation, pass `prompt_goal_production.txt` as the fourth runner argument. The runner saves the exact goal and PR prompts in the new run directory. `python3 -I bin/export_cost_inputs.py UNIQUE_SLUG` exports token-only proof usage for that fresh Claude Code run before archiving it.

The runner interfaces have syntax checks. The Claude Code runner was used for the requested PR #34 follow-up. Exact model outputs cannot be reproduced deterministically. Model serving, account instructions, local hooks, tool versions and provider availability may have changed.

## Known exceptions

- GPT-6.1 Terra was used only in the Codex experiment. The later request to run it in Claude Code was blocked by `HTTP 400: unknown model group: gpt-6.1-terra`. There is no completed Claude Code result for that model.
- The failed first MiniMax attempt is not a completed result. The twentieth completed run is the explicitly requested DeepSeek production-code prompt variation, PR #34.
- Codex Terra had an aborted earlier GPT-5.6 thread at the same path. The archived final measurement and exported cost inputs exclude that thread.
- Astra's Codex driver died after proof completion. `cx_pr_only.py` records the completed proof and sends the PR prompt in the existing TUI; wall time was measured from the thread events, not the delayed supervisor recovery.
- Some original proof reproduction commands depend on local absolute paths. Those proof branches are not silently rewritten. The evaluation README explains the prerequisites and overrides needed to execute them.

## Validation of this archive

The initial archive was prepared without launching model calls. The later PR #34 was a separately requested live experiment. The following archive checks passed:

- Python parsing and Bash syntax checks for the runners and evaluation scripts.
- Fetching all 20 result heads and matching each against its pinned commit.
- Validating the 20 measured records against the token-only cost inputs.
- Recomputing all 20 costs exactly without personal transcript directories.
- Running PR #24's baseline and seven production edits from the packaged script, then replaying its six saved model patches. The baseline passed; production edits left this standalone model unchanged; all six model edits were rejected.
- A Claude Code runner smoke test using a test double instead of a model. It checked the pinned base, exact prompts, model/effort overrides, session resume and refusal to overwrite an existing run.
- Applying all 78 saved model patches to their pinned source trees without compiling them again.
- Scanning the saved files and skill archive for credential patterns; no matches were found. This is a pattern scan, not a guarantee against every possible secret.

Historical run artifacts and evaluation evidence remain byte-identical to their source files. [checksums.sha256](checksums.sha256) covers the archived files and is checked by `bin/validate_archive.py`.

## Archive changes from the original scratch scripts

The packaged runners pin the source base, use relative paths, freeze custom-agent prompts and keep new output separate from archived evidence. They refuse accidental reuse of a run slug. Evaluation scripts write regenerated results under `generated/`, read the bundled patches, and can reprice the archived runs from token-only inputs. These changes make the code portable; the saved historical outputs remain unchanged.
