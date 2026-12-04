# Export proof-phase Claude Code token counts without conversation content.
# Usage: export_cost_inputs.py SLUG
import json
import os
import sys
from pathlib import Path

root = Path(__file__).resolve().parents[1]
run = Path(os.environ.get("C6_RUNS_DIR", root / "generated/runs")) / sys.argv[1]
sid = (run / "session_id").read_text().strip()
projects = Path(os.environ.get("C6_CLAUDE_PROJECTS_DIR", Path.home() / ".claude/projects"))
files = list(projects.glob(f"*/{sid}.jsonl")) + list(projects.glob(f"*/{sid}/subagents/*.jsonl"))
if not files:
    raise SystemExit(f"No session transcripts for {sid}")
entries = [json.loads(line) for file in files for line in file.read_text().splitlines()]
pr_prompt = (run / "prompt_pr.txt" if (run / "prompt_pr.txt").exists() else root / "prompt_pr.txt").read_text().strip()[:40]
split = min((entry["timestamp"] for entry in entries
             if entry.get("type") == "user"
             and isinstance((entry.get("message") or {}).get("content"), str)
             and entry["message"]["content"].startswith(pr_prompt)), default="9999")
seen = {}
for entry in entries:
    message = entry.get("message") or {}
    if entry.get("type") == "assistant" and message.get("usage") and entry.get("timestamp", "") < split:
        seen[message["id"]] = (message["usage"], entry.get("timestamp"))
rows = []
acc = [0, 0, 0, 0]
fields = ("uncached_input_tokens", "cached_input_tokens", "cache_write_tokens", "output_tokens")
for usage, timestamp in seen.values():
    values = [usage.get(key, 0) for key in ("input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens", "output_tokens")]
    rows.append(dict(zip(fields, values), prompt_tokens=sum(values[:3]), timestamp=timestamp, source="transcript_message"))
    acc = [a + b for a, b in zip(acc, values)]
result = json.loads((run / "run.json").read_text())
totals = [sum(model[key] for model in result["modelUsage"].values())
          for key in ("inputTokens", "cacheReadInputTokens", "cacheCreationInputTokens", "outputTokens")]
remainder = [a - b for a, b in zip(totals, acc)]
source = "aggregate_adjustment" if any(value < 0 for value in remainder) else "aggregate_remainder"
rows.append(dict(zip(fields, remainder), prompt_tokens=0, timestamp=None, source=source))
if source == "aggregate_adjustment":
    (run / "usage_reconciliation.json").write_text(json.dumps({
        "fields": fields,
        "transcript_totals": acc,
        "harness_aggregate_totals": totals,
        "signed_adjustment": remainder,
        "note": "The transcript and final harness aggregate disagree. The signed adjustment reconciles to the final aggregate; it is not an additional API request. Cost is an estimate based on the aggregate, not a billing statement.",
    }, indent=2) + "\n")
(run / "proof_cost_inputs.jsonl").write_text("".join(json.dumps(row) + "\n" for row in rows))
print(f"Exported {len(seen)} request records and the aggregate remainder for {run.name}")
