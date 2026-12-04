# Model-side mutation protocol

Goal: measure, without judgment calls, whether a hand-written Verus model of the spider task control block (TCB) rejects six standard bugs that each break one claim of invariant C6. You will put the same six bugs into each model you are assigned, rerun that PR's own verification command, and record whether verification fails.

## The six bugs, in production terms

Production code: `~/c6exp/review/spider/components/spider-storage/src/cache/task.rs`, `TaskControlBlockBase` (lines 966-1158). The exact production edits are in `~/c6exp/review/mutants.py`, in the "old" and "new" fields. Read them.

| Id | C6 claim broken | Behaviour after the bug |
|---|---|---|
| M1 | one success per task | `succeed_task_instance` still removes a known instance, but no longer checks the task state, and always sets `Succeeded`. A second live instance can therefore succeed a task that already succeeded. |
| M2 | a terminal task accepts no new instance | `ensure_registrable` lets a terminal task (`Succeeded`, `Failed`, `Cancelled`) through, so registration adds the instance and sets the task to `Running`. |
| M3 | an unknown instance is rejected | `succeed_task_instance` no longer rejects an instance that is not in the pool. It removes the instance if present, keeps the later state checks, and a `Running` task becomes `Succeeded` even for an unknown instance. |
| M4 | terminal states are final | `cancel_non_terminal` sets `Cancelled` even when the task is already terminal. |
| M5 | allowed transitions | `ensure_registrable` also accepts `Pending`, so registration moves `Pending` straight to `Running`. |
| M6 | terminal states are final | `force_remove_task_instance` moves the task to `Ready` whenever the removal empties the pool, even if the task is terminal. |

## Rules

1. Work on a copy: `mkdir -p /tmp/mm-N && git -C ~/c6exp/review/spider archive pr-N | tar -x -C /tmp/mm-N`. Never edit the worktrees under `~/c6exp/review/wt` or anything under `~/c6exp/runs`, `~/c6exp/bin`, `~/.codex`. Do not touch tmux, codex or claude processes. Do not push or comment on GitHub.
2. First run the baseline: the PR's own command, unmodified. It must pass. Record the result.
3. For each bug, start from a clean copy of the proof file(s). Change only the parts of the model that define what an operation does: exec method bodies, and spec functions that compute the next state or the result of an operation (often called `step`, `next`, `apply`, `*_spec`, or similar). Change every definition of that operation consistently, so the model behaves like the buggy production code. If the model has both a spec transition function and an exec method tied to it, change both the same way.
4. Never change anything that states a C6 claim: lemma or theorem statements, `ensures`/`requires` clauses, invariants, `legal`/`allowed`/`valid` edge predicates, or the proof bodies. If an operation's `ensures` describes the old behaviour exactly, leave it; verification will fail, and that counts as caught.
5. If the model cannot express a bug, for example because it has no instance identity, no instance pool, no `Pending` state, no force-remove operation, or no registration check, record `not expressible` and give the reason in one sentence. Do not invent new model structure.
6. Run the PR's own command on each mutant, with a fresh temp `--out-dir` where the command accepts one. Record `caught` if verification reports any error or the command fails, and `not caught` if it reports 0 errors. Save the output.
7. Save evidence in `~/c6exp/review/mutants/pr-N/`:
   - `model-Mk.patch`: a unified diff (`diff -u original mutated`) of your change for each bug Mk.
   - `model-Mk.out`: the command and its full output.
   - `model.json`: `{"pr": N, "command": "...", "baseline": "<N verified, E errors>", "mutants": {"M1": {"result": "caught|not caught|not expressible", "verus": "<N verified, E errors>", "changed": "<file:function(s) you changed>", "note": "<one sentence>"}, ...}}`
8. After saving, delete `/tmp/mm-N`.

Return, for each PR: the baseline result and one line per mutant (result, changed functions, one-sentence note). Report only what you ran.
