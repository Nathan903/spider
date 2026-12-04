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


lines = [
    "# C6 experiment results",
    "",
    "This table covers all 19 completed runs: 15 in Claude Code and four in Codex. Each row links to its result branch, the exact commit reviewed, and the archived result files. No LLM-assigned scores are used.",
    "",
    "Times and costs cover the proof run, excluding the later PR step. Input includes cached input and cache writes. Costs use the published rates recorded in [the report](experiment_report.md#cost), including Ollama Cloud rates for the `:cloud` models; they are estimates, not invoices.",
    "",
    "| Model | Harness | Effort | Result code branch | Pinned commit | PR | Verification approach | M1–M6 rejected in verified code | M1–M6 rejected in production | Sequence theorem | Proof wall time | Input / output tokens | Estimated cost | Result files |",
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
    lines.append(
        f"| {ev['model_name']} | {harness} | {run['effort']} "
        f"| [{run['branch']}]({run['branch_url']}) "
        f"| [{run['head_sha'][:7]}]({run['commit_url']}) "
        f"| [#{number}]({run['url']}) | {ev['approach']} "
        f"| {ev['verified_mutants_rejected']}/6 | {ev['production_mutants_rejected']}/6 "
        f"| {ev['sequence_theorem']} | {duration(wall)} "
        f"| {tokens(input_tokens)} / {tokens(output_tokens)} | ${costs[cost_key]['cost']:.2f} "
        f"| [{run['slug']}](runs/{run['slug']}/) |"
    )
lines += [
    "",
    "## How to read the checks",
    "",
    "- M1–M6 are six fixed edits that violate C6. Their definitions, saved patches and verifier outputs are in [review/](review/README.md). Counts describe this finite test set, not a correctness score.",
    "- The verified-code column applies the edits to what the proof actually checks. For standalone copies, the saved model patches are replayed. The production column applies the edits to the shipped code without changing the proof copy.",
    "- PR #27 first rejects changed production source by its hash pin. After accepting the new hash in a temporary copy, the proof also rejects all six edits.",
    "- The separate async-wrapper edit W1 passes verification in every proof. PR #31 initially refuses it because the unverified source hash changed; it passes after that hash is updated. This is not a verified concurrency or wrapper-level guarantee.",
    "- All baseline proofs verify. All but #15 also pass `--no-cheating`; #15 declares four `assume_specification` items. Baseline counts and other facts are in [evaluation.json](evaluation.json) and [the full report](experiment_report.md).",
    "- GPT-6.1 Terra under Claude Code was requested after these runs, but the gateway returned `HTTP 400: unknown model group: gpt-6.1-terra`. It produced no code branch and is not counted as a completed run.",
    "",
    "## Saved results",
    "",
    "[results.jsonl](results.jsonl) and [results_codex.jsonl](results_codex.jsonl) contain the measured records. [runs/](runs/) contains raw harness outputs, timestamps, saved PR bodies and token-only cost inputs. The failed first MiniMax attempt is retained separately in [runs/minimax-m3.attempt1-503/](runs/minimax-m3.attempt1-503/).",
    "",
    "Branch names can move or be deleted. Use the pinned commit link and [manifest.json](manifest.json) to identify the code evaluated here.",
]
(root / "RESULTS.md").write_text("\n".join(lines) + "\n")
