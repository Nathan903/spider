# Rebuilds RESULTS.md from the archived measurements and pinned branch metadata.
import json
from pathlib import Path

root = Path(__file__).resolve().parents[1]
manifest = json.loads((root / "manifest.json").read_text())
evaluations = json.loads((root / "evaluation.json").read_text())
costs = json.loads((root / "review/cost.json").read_text())
records = {}
for filename, harness in [("results.jsonl", "Claude Code"), ("results_codex.jsonl", "Codex")]:
    for line in (root / filename).read_text().splitlines():
        record = json.loads(line)
        records[int(record["pr"].rsplit("/", 1)[1])] = (record, harness)


def duration(seconds):
    seconds = round(seconds)
    return f"{seconds // 60}m {seconds % 60:02}s"


def tokens(count):
    return f"{count / 1_000_000:.1f}M" if count >= 1_000_000 else f"{count / 1000:.0f}k"


approaches = {
    "Production code, refactored": "Production code after refactoring",
    "Production code, copied in at verify time": "Production code extracted at verification time",
    "Executable copy": "Handwritten executable model",
    "Spec-only model": "Handwritten specification model",
}

lines = [
    "# C6 experiment results",
    "",
    "This table covers all 19 completed runs: 15 in Claude Code and four in Codex. It compares what each proof checks, which planted bugs it detects, and the measured time, tokens and cost. No LLM-assigned scores are used.",
    "",
    "The four links for each run share one column: Branch opens the working code branch; Exact version opens the immutable commit evaluated; PR opens the change description and review; Run records opens the saved logs, usage and timestamps. They are related records, not interchangeable copies.",
    "",
    "Times and costs cover the proof run, excluding the later PR step. Input includes cached input and cache writes. Costs use the published rates recorded in [the report](experiment_report.md#cost), including Ollama Cloud rates for the `:cloud` models; they are estimates, not invoices.",
    "",
    "| Model | Agent harness | Reasoning effort | Code, PR and run records | What code is checked | Verification result | Planted bugs detected in the verified code (out of 6) | Planted bugs detected in production code (out of 6) | Proves claims over operation sequences? | Missing transitions in C6 identified (out of 3) | Changes to production code | Proof run elapsed time | Input / output tokens | Estimated proof-run cost (USD) |",
    "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|",
]
for run in manifest["runs"]:
    number = run["pr"]
    record, harness = records[number]
    ev = evaluations[str(number)]
    proof = record["proof"]
    if harness == "Claude Code":
        input_tokens = sum(proof[k] for k in ("inputTokens", "cacheReadInputTokens", "cacheCreationInputTokens"))
        output_tokens = proof["outputTokens"]
        wall = record["proof_wall_ms"] / 1000
        cost_key = "cc:" + record["slug"]
    else:
        input_tokens, output_tokens = proof["input_tokens"], proof["output_tokens"]
        wall = record["proof_wall_s"]
        cost_key = "cx:" + record["slug"]
    transition_count, separator, transition_note = ev["omitted_transitions_named"].partition(";")
    transitions = f"{transition_count}/3" + (f";{transition_note}" if separator else "")
    baseline_count, separator, baseline_note = ev["baseline"].partition(";")
    verification = f"{baseline_count} verified" + (f";{baseline_note}" if separator else "")
    changes = ev["production_changes"].replace("clippy", "Rust lint check")
    lines.append(
        f"| {ev['model_name']} | {harness} | {run['effort']} "
        f"| [Branch]({run['branch_url']}) · [Exact version]({run['commit_url']}) "
        f"· [PR #{number}]({run['url']}) · [Run records](runs/{run['slug']}/) "
        f"| {approaches[ev['approach']]} | {verification} "
        f"| {ev['verified_mutants_rejected']}/6 | {ev['production_mutants_rejected']}/6 "
        f"| {ev['sequence_theorem'].capitalize()} | {transitions} | {changes} | {duration(wall)} "
        f"| {tokens(input_tokens)} / {tokens(output_tokens)} | ${costs[cost_key]['cost']:.2f} |"
    )
lines += [
    "",
    "## How to read the checks",
    "",
    "- The six planted bugs are fixed edits that violate C6. Their definitions, saved patches and verifier outputs are in [review/](review/README.md). Detection counts describe this finite test set, not a correctness score.",
    "- The first bug-detection column tests the code the proof actually checks. For a handwritten model, the bugs are planted in that model. The second tests the same bugs in the shipped production code, without changing a separate proof model. A model can therefore detect 6/6 in its own code and 0/6 in production.",
    "- The operation-sequence column records whether the proof includes a theorem about histories or sequences, or a loop invariant over an arbitrary operation list. A Yes does not mean that async callers or every production execution are verified; the scope limits remain in [the full report](experiment_report.md#how-much-the-proofs-catch).",
    "- The three missing transitions are `Pending → Cancelled`, `Ready → Cancelled`, and `Running → Ready` when the last live instance is removed without consuming a retry. The transition column counts which ones the PR text identifies as missing from C6, not how many transitions the proof allows.",
    "- The production-change column records added/deleted source lines and the kind of edit. The Rust lint check is Clippy. Changes to proof-only files do not count as production changes.",
    "- Verification counts are Verus verification items, not the number of C6 claims proved. All baseline proofs verify. All but #15 also pass `--no-cheating`; #15 declares four trusted external function contracts with `assume_specification`. Failing that strict mode identifies an assumption boundary, not by itself an incorrect proof.",
    "- PR #27 first rejects changed production source by its hash pin. After accepting the new hash in a temporary copy, the proof also rejects all six edits.",
    "- The separate async-wrapper edit W1 passes verification in every proof. PR #31 initially refuses it because the unverified source hash changed; it passes after that hash is updated. This is not a verified concurrency or wrapper-level guarantee.",
    "- GPT-6.1 Terra under Claude Code was requested after these runs, but the gateway returned `HTTP 400: unknown model group: gpt-6.1-terra`. It produced no code branch and is not counted as a completed run.",
    "",
    "## Saved results",
    "",
    "[results.jsonl](results.jsonl) and [results_codex.jsonl](results_codex.jsonl) contain the measured records. [runs/](runs/) contains raw harness outputs, timestamps, saved PR bodies and token-only cost inputs. The failed first MiniMax attempt is retained separately in [runs/minimax-m3.attempt1-503/](runs/minimax-m3.attempt1-503/).",
    "",
    "Branch names can move or be deleted. Use each Exact version link and [manifest.json](manifest.json) to identify the code evaluated here.",
]
(root / "RESULTS.md").write_text("\n".join(lines) + "\n")
