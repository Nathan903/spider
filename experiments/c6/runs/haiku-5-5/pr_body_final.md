# Description

The new file [verification/verus/c6_task_state_machine.rs](verification/verus/c6_task_state_machine.rs) models the task control block (TCB) state machine in [task.rs](components/spider-storage/src/cache/task.rs) and proves the rules of C6 on that model. The model covers the base state transitions, the instance pool (a `HashSet<u64>`, the production type), the retry counter, and the parent-counter step that each child receives when its parent succeeds (`release_parent`). Each operation states its result and its state change in an `ensures` clause. A driver, `run_trace`, runs any sequence of operations on one TCB and counts the successful `succeed` calls.

Verus checks the file with `--no-cheating`, so the file uses no `assume`, `admit`, or `external_body`. The Rust code is unchanged.

Under the model, the proof shows the following.

* Every operation keeps the invariant. A running task has a live instance. A pending or ready task has none. The parent counter is positive only while the task is pending or cancelled.
* Every state change is an allowed edge: pending to ready, ready to running, running to succeeded, running to failed, running to ready, or non-terminal to cancelled. Terminal states never change.
* `register` on a terminal task fails with `TaskAlreadyTerminated` and changes nothing.
* On the base state machine, `admit_success`, `succeed_task_instance`, and `fail_task_instance` fail with `InvalidTaskInstanceId` for an id that is not live, and change nothing.
* `fail_task_instance` moves a running task to ready only when no other instance is live and retries remain. With another live instance, the task stays running. With no retries left, it fails.
* `TaskNotRunning` is never returned under the invariant.
* For any operation sequence, at most one `succeed` call succeeds, and the task is `Succeeded` afterwards.

## Corrections to C6 as written

The proof covers the corrected rules. The design doc needs these corrections. The design doc, `notionsdoc.md`, is not tracked in this repository, so this PR does not change it.

* The edge list omits Cancelled from Pending and Ready. Production reaches both. When a job from Ready, Running, or CommitReady is deactivated, [apply_tree_state](components/spider-storage/src/cache/job.rs) cancels every non-terminal task in its graph. The design doc's §8.5 already says a non-terminal task becomes Cancelled.
* "Running → Ready on a retry" holds only when no other instance is live. With another live instance, a retry leaves the task Running.
* "One success per task" holds only while `SharedTaskControlBlock::reset` never runs. `reset` sets a Succeeded task back to Ready or Pending. No code in this repository calls `reset`, and this PR leaves it unchanged.

## Assumed and not proved

* The TCB lock makes each method call atomic. The proof is sequential per TCB.
* `reset` never runs.
* vstd's trusted specifications for `HashSet`, and its axioms `obeys_key_model` and `builds_valid_hashers`.
* Instance ids are not reissued while a TCB is alive. Ids come from a shared `AtomicU64` counter. This matters for reading "unknown instance" as "straggler".
* The model is a hand transcription of `task.rs`, and nothing checks the correspondence mechanically. The existing unit tests exercise the same operations, but they do not prove equivalence.
* Not covered: output and input payloads, prepared children, hooks, the successor loop as a whole (including its error path), job-level callers, liveness, and restart behavior. A termination TCB is modeled as a regular TCB with zero parents and zero outputs.

# Checklist

* [ ] The PR satisfies the [contribution guidelines][yscope-contrib-guidelines].
* [x] This is a breaking change and that has been indicated in the PR title, OR this isn't a breaking change.
* [x] Necessary docs have been updated, OR no docs need to be updated.

[yscope-contrib-guidelines]: https://docs.yscope.com/dev-guide/contrib-guides-overview.html

# Validation performed

* Proof: run `verus --no-cheating /path/to/spider/verification/verus/c6_task_state_machine.rs` from an empty scratch directory, because Verus writes an executable to the current directory. Result: `verification results:: 24 verified, 0 errors`. Verus `0.2026.05.03.8b81855.dirty`, built locally, on linux_aarch64, toolchain 1.95.0.
* Mutation check: 13 copies of the proof file, each with one deliberate change to a transition or check. The same command rejects 12 of them. The one it accepts makes `succeed_task_instance` accept a `Ready` task. That change is equivalent under the invariant: a successful removal needs a pooled id, and a `Ready` task has an empty pool. The mutation harness is not part of this PR.
* Unit tests, on the unchanged Rust code: `cargo test -p spider-storage --lib cache::task::tests` gives `18 passed; 0 failed`.
* Not run locally: the CI lint tasks in `taskfiles/lint.yaml`. The Rust lint tasks check Cargo workspace crates, and the new file sits outside the workspace.

# Run metadata

Original prompt, verbatim:

```text
use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)

Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
do not see or use the existing proofs in other branches in this repo.
```

| Item | Value |
| --- | --- |
| Harness | Claude Code 2.1.332, VS Code extension |
| Model | claude-haiku-5-5, all 49 API calls |
| Reasoning effort | max, all 49 API calls |
| Subagents | none |
| Human prompts | 1 |
| API calls | 49 |
| Tool calls | 53: Bash 42, Read 9, Write 1, Edit 1 |
| Input tokens, not cached | 98 |
| Cache-creation input tokens | 329,443 |
| Cache-read input tokens | 10,263,116 |
| Output tokens | 203,477 |
| Total tokens | 10,796,134 |
| Wall-clock | 39.0 min, 10:16:12 to 10:55:14 UTC |
| API time, session total | 882.3 s |
| Tool time, session total | 13.9 s |
| Idle, waiting on a background command | 24.1 min |
| Cost | Not reported |

* Scope: from the `/goal` command to my last reply before this PR request. Token counts sum each API call once. API time and tool time are the session's own totals. All figures come from the local Claude Code session transcript.
* The session sat idle for 24.1 min, from my final reply at 10:30:54 UTC to the notification at 10:54:57 UTC. The command it waited for was a wait loop that matched its own process, so it ran to its 25 min limit. The cargo run it was waiting on had finished after about 49 s.
* Cost is not reported. The session's cost record shows $0.04 with an empty per-model breakdown.
* Constraint from the prompt: no other branch was opened, and no existing proof was read.



## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `claude-haiku-5-5[1m]` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `claude-haiku-5-5` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 39m 1s |
| Proof run API time | 14m 42s |
| Proof run API requests (main agent) | 49 |
| Subagents launched in proof run | none |
| PR step wall time | 8m 50s |
| Code changes in this PR | +554 / −0 in 1 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 102 | 204,210 | 175,749 | 10,263,116 | 471,639 | $0.04 |
| PR step | 44 | 113,111 | 96,297 | 8,763,410 | 126,715 | $0.02 |
| Total | 146 | 317,321 | 272,046 | 19,026,526 | 598,354 | $0.06 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
