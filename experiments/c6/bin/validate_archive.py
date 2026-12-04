# Validates the bundled metadata and token-only cost inputs without calling a model.
import hashlib
import json
from pathlib import Path

root = Path(__file__).resolve().parents[1]
manifest = json.loads((root / "manifest.json").read_text())
assert hashlib.sha256((root / "notionsdoc.md").read_bytes()).hexdigest() == manifest["notionsdoc_sha256"]
records = {}
for filename in ("results.jsonl", "results_codex.jsonl"):
    for line in (root / filename).read_text().splitlines():
        record = json.loads(line)
        number = int(record["pr"].rsplit("/", 1)[1])
        assert number not in records, f"Duplicate PR {number}"
        records[number] = record
assert set(records) == {r["pr"] for r in manifest["runs"]}
for run in manifest["runs"]:
    folder = root / "runs" / run["slug"]
    assert len(run["head_sha"]) == 40
    assert (folder / "pr_url").read_text().strip() == run["url"]
    for filename in ("proof_start", "proof_end", "pr_end", "pr_body_model.md", "pr_body_final.md"):
        assert (folder / filename).is_file(), f"Missing {folder / filename}"
    inputs = [json.loads(line) for line in (folder / "proof_cost_inputs.jsonl").read_text().splitlines()]
    assert inputs, f"No usage inputs for {run['slug']}"
    totals = [sum(r[key] for r in inputs) for key in ("uncached_input_tokens", "cached_input_tokens", "cache_write_tokens", "output_tokens")]
    proof = records[run["pr"]]["proof"]
    if run["harness"] == "Claude Code":
        expected = [proof[key] for key in ("inputTokens", "cacheReadInputTokens", "cacheCreationInputTokens", "outputTokens")]
    else:
        expected = [proof["input_tokens"] - proof["cached_input_tokens"], proof["cached_input_tokens"], 0, proof["output_tokens"]]
    assert totals == expected, f"Usage totals differ for {run['slug']}: {totals} != {expected}"
checksums = root / "checksums.sha256"
if checksums.exists():
    for line in checksums.read_text().splitlines():
        expected_hash, relative_path = line.split("  ", 1)
        assert hashlib.sha256((root / relative_path).read_bytes()).hexdigest() == expected_hash, relative_path
print(f"Validated {len(records)} completed runs, pinned commits, result files and usage totals.")
