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

claude_runs = sum(run["harness"] == "Claude Code" for run in manifest["runs"])
codex_runs = sum(run["harness"] == "Codex" for run in manifest["runs"])
lines = [
    "# C6 experiment results",
    "",
    f"This table covers all {len(manifest['runs'])} completed runs: {claude_runs} in Claude Code and {codex_runs} in Codex. It compares what each proof checks, which planted bugs it detects, and the measured time, tokens and cost. No LLM-assigned scores are used.",
    "",
    "Times and costs cover the proof run, excluding the later PR step. Input includes cached input and cache writes. Costs use the published rates recorded in [the report](experiment_report.md#cost), including Ollama Cloud rates for the `:cloud` models; they are estimates, not invoices.",
    "",
    "| Model | Agent harness | Reasoning effort | Result | What code is checked | Planted bugs detected in the verified code (out of 6) | Planted bugs detected in production code (out of 6) | Proves claims over operation sequences? | Missing transitions in C6 identified (out of 3) | Changes to production code | Proof run elapsed time | Input / output tokens | Estimated proof-run cost (USD) |",
    "|---|---|---|---|---|---|---|---|---|---|---|---|---|",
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
    changes = ev["production_changes"].partition(";")[0]
    model_name = ev["model_name"] + (f" ({run['variant']})" if run.get("variant") else "")
    lines.append(
        f"| {model_name} | {harness} | {run['effort']} "
        f"| [result]({run['url']}) | {approaches[ev['approach']]} "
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
    "- The production-change column records added/deleted source lines and the kind of edit. Changes to proof-only files do not count as production changes. Lint and test outcomes are recorded in [the full report](experiment_report.md#production-code-and-repository-hygiene).",
    "- All baseline proofs verify. PR #15 declares four trusted external function contracts with `assume_specification`; PR #34 declares three. Their application-level checks fail `--no-cheating`. Failing that strict mode identifies an assumption boundary, not by itself an incorrect proof. PR #34 also requires forcing Cargo to recheck the application rather than reusing cached artifacts.",
    "- PR #27 first rejects changed production source by its hash pin. After accepting the new hash in a temporary copy, the proof also rejects all six edits.",
    "- The separate async-wrapper edit W1 passes verification in every proof. PR #31 initially refuses it because the unverified source hash changed; it passes after that hash is updated. This is not a verified concurrency or wrapper-level guarantee.",
    "- PR #34 is the separate DeepSeek prompt variation: the original prompt plus one sentence requiring production code rather than a copy or model. Its exact prompt is saved in [prompt_goal_production.txt](prompt_goal_production.txt).",
    "- For PR #34, transcript usage and final harness aggregates disagree. The cost uses the final aggregate; [usage_reconciliation.json](runs/deepseek-v4-1-flash-production/usage_reconciliation.json) preserves the signed adjustment. Treat the dollar figure as an estimate.",
    "- GPT-6.1 Terra under Claude Code was requested after these runs, but the gateway returned `HTTP 400: unknown model group: gpt-6.1-terra`. It produced no code branch and is not counted as a completed run.",
    "",
    "## Saved results",
    "",
    "[results.jsonl](results.jsonl) and [results_codex.jsonl](results_codex.jsonl) contain the measured records. [runs/](runs/) contains raw harness outputs, timestamps, saved PR bodies and token-only cost inputs. The failed first MiniMax attempt is retained separately in [runs/minimax-m3.attempt1-503/](runs/minimax-m3.attempt1-503/).",
    "",
    "[manifest.json](manifest.json) records the exact code commit evaluated for each PR.",
]
(root / "RESULTS.md").write_text("\n".join(lines) + "\n")
