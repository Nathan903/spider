# Estimates each run's proof-run cost at public list prices, pricing every request at its own context tier.
# Claude Code runs: per-request usage from the session transcripts (main + subagents) before the PR prompt,
# plus the remainder of the JSON totals (background calls such as the /goal checker) at the base tier.
# Codex runs: per-request deltas of the rollout's cumulative token counts before the PR prompt.
import json
import os
import sys
from datetime import datetime
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))  # also support python3 -I
from review_env import EXPERIMENT, RUNS

CLAUDE_PROJECTS = Path(os.environ.get("C6_CLAUDE_PROJECTS_DIR", Path.home() / ".claude/projects")).expanduser()
CODEX_SESSIONS = Path(os.environ.get("C6_CODEX_SESSIONS_DIR", Path.home() / ".codex/sessions")).expanduser()
# $/MTok: (input, cache read, cache write, output); tiers as (threshold_prompt_tokens, prices_above).
PRICES = {
    "claude-fable-5-2": ((8, 0.20, 16, 40), None),
    "claude-opus-5-5": ((4, 0.20, 8, 20), None),
    "claude-sonnet-5-5": ((2, 0.10, 4, 10), None),
    "claude-haiku-5-5": ((0.10, 0.01, 0.20, 0.50), (100_000, (0.50, 0.05, 1.00, 2.50))),
    # The gateway's `:cloud` models run on Ollama Cloud, so they are priced at ollama.com/pricing rates.
    # DeepSeek has an off-peak rate outside 12:00-18:00 UTC on weekdays; both DeepSeek runs fell in it.
    "deepseek-v4-pro": ((1.32, 0.044, 0, 3.96), None),
    "deepseek-v4-pro:offpeak": ((0.66, 0.022, 0, 1.98), None),
    "deepseek-v4.1-flash": ((0.30, 0.006, 0, 1.20), None),
    "deepseek-v4.1-flash:offpeak": ((0.15, 0.003, 0, 0.60), None),
    "glm-5.3": ((1.40, 0.26, 0, 4.40), None),
    "glm-5.3-flash": ((0.15, 0.03, 0, 0.50), None),
    "kimi-k3": ((3.00, 0.30, 0, 15.00), None),
    "kimi-k3.1-pro": ((2.00, 0.20, 0, 10.00), None),
    "minimax-m3": ((0.60, 0.12, 0, 2.40), None),
    "gpt-6-luna": ((0.10, 0.01, 0, 0.50), (272_000, (0.20, 0.02, 0, 0.75))),
    "gpt-5.6-terra": ((2.00, 0.20, 0, 12.00), (272_000, (4.00, 0.40, 0, 18.00))),
    "gpt-6.1-terra": ((1.00, 0.05, 0, 5.00), (272_000, (2.00, 0.10, 0, 7.50))),
    "gpt-6.2-sol": ((2.00, 0.10, 0, 10.00), (272_000, (4.00, 0.20, 0, 15.00))),
    "gpt-6.2-astra": ((8.00, 0.40, 0, 40.00), (272_000, (16.00, 0.80, 0, 60.00))),
}


def read_time(path):
    return datetime.fromisoformat(path.read_text().strip().replace("Z", "+00:00"))


def off_peak(slug):
    """Whether the whole proof run fell outside Ollama's 12:00-18:00 UTC weekday peak."""
    times = [read_time(RUNS / slug / name) for name in ("proof_start", "proof_end")]
    return all(t.weekday() >= 5 or not 12 <= t.hour < 18 for t in times) and times[0].date() == times[1].date()


def key(model):
    m = model.replace("[1m]", "").split(":")[0]
    return {"deepseek-v4.1-flash": "deepseek-v4.1-flash"}.get(m, m)


def price(k, prompt, unc, cr, cw, out):
    base, tier = PRICES[k]
    p = tier[1] if tier and prompt > tier[0] else base
    return (unc * p[0] + cr * p[1] + cw * p[2] + out * p[3]) / 1e6, bool(tier and prompt > tier[0])


def jsonl(path):
    with path.open() as file:
        yield from map(json.loads, file)


def archived_cost(run_dir, k):
    inputs = run_dir / "proof_cost_inputs.jsonl"
    if not inputs.is_file():
        return None
    cost, tiered, requests = 0.0, 0, 0
    totals = [0, 0, 0, 0]
    for row in jsonl(inputs):
        tokens = [row[f] for f in ("uncached_input_tokens", "cached_input_tokens", "cache_write_tokens", "output_tokens")]
        c, t = price(k, row["prompt_tokens"], *tokens)
        cost += c
        tiered += t
        requests += row["source"] not in ("aggregate_remainder", "aggregate_adjustment")
        totals = [a + b for a, b in zip(totals, tokens)]
    return cost, tiered, requests, totals


def cc_cost(slug, k):
    r = RUNS / slug
    run = json.loads((r / "run.json").read_text())
    tot = [sum(v[f] for v in run["modelUsage"].values()) for f in ("inputTokens", "cacheReadInputTokens", "cacheCreationInputTokens", "outputTokens")]
    archived = archived_cost(r, k)
    if archived is not None:
        return *archived[:3], tot

    sid = (r / "session_id").read_text().strip()
    files = list(CLAUDE_PROJECTS.glob(f"*/{sid}.jsonl")) + list(CLAUDE_PROJECTS.glob(f"*/{sid}/subagents/*.jsonl"))
    if not files:
        raise SystemExit(f"No archived cost inputs or local Claude Code transcripts for {slug}")
    rows = [row for file in files for row in jsonl(file)]
    split = min((e["timestamp"] for e in rows if e.get("type") == "user" and isinstance((e.get("message") or {}).get("content"), str)
                 and e["message"]["content"].startswith("put this on a PR")), default="9999")
    seen = {}
    for e in rows:
        m = e.get("message") or {}
        if e.get("type") == "assistant" and m.get("usage") and e.get("timestamp", "") < split:
            seen[m["id"]] = m["usage"]
    cost, tiered, acc = 0.0, 0, [0, 0, 0, 0]
    for u in seen.values():
        unc, cr, cw, out = (u.get("input_tokens", 0), u.get("cache_read_input_tokens", 0), u.get("cache_creation_input_tokens", 0), u.get("output_tokens", 0))
        c, t = price(k, unc + cr + cw, unc, cr, cw, out)
        cost += c; tiered += t
        for i, v in enumerate((unc, cr, cw, out)):
            acc[i] += v
    rest = [a - b for a, b in zip(tot, acc)]
    if any(value < 0 for value in rest):
        print(f"{slug}: transcript and aggregate usage disagree; pricing the signed reconciliation at the base tier", file=sys.stderr)
    cost += price(k, 0, *rest)[0]
    return cost, tiered, len(seen), tot


def cx_cost(slug, k):
    r = RUNS / f"codex-{slug}"
    archived = archived_cost(r, k)
    if archived is not None:
        return archived

    clone = str(r / "spider")
    pr_start = read_time(r / "pr_start")
    proof_start = read_time(r / "proof_start")
    cost, tiered, n = 0.0, 0, 0
    tot = [0, 0, 0, 0]
    for p in CODEX_SESSIONS.rglob("rollout-*.jsonl"):
        try:
            with p.open() as file:
                meta = json.loads(file.readline())["payload"]
        except (ValueError, KeyError):
            continue
        # Skip threads from earlier attempts that reused the same clone path.
        if meta.get("cwd") != clone or (datetime.fromisoformat(meta["timestamp"].replace("Z", "+00:00")) - proof_start).total_seconds() < -60:
            continue
        prev = {"input_tokens": 0, "cached_input_tokens": 0, "output_tokens": 0}
        for d in jsonl(p):
            pl = d.get("payload") or {}
            if d.get("type") != "event_msg" or pl.get("type") != "token_count" or not pl.get("info"):
                continue
            if datetime.fromisoformat(d["timestamp"].replace("Z", "+00:00")) >= pr_start:
                break
            cur = pl["info"]["total_token_usage"]
            delta = {f: cur[f] - prev[f] for f in prev}
            prev = {f: cur[f] for f in prev}
            if not any(delta.values()):
                continue
            size = (pl["info"].get("last_token_usage") or {}).get("input_tokens", delta["input_tokens"])
            unc = delta["input_tokens"] - delta["cached_input_tokens"]
            c, t = price(k, size, unc, delta["cached_input_tokens"], 0, delta["output_tokens"])
            cost += c; tiered += t; n += 1
            tot = [tot[0] + unc, tot[1] + delta["cached_input_tokens"], tot[2], tot[3] + delta["output_tokens"]]
    if not n:
        raise SystemExit(f"No archived cost inputs or matching local Codex usage for {clone}")
    return cost, tiered, n, tot


out = {}
for r in jsonl(EXPERIMENT / "results.jsonl"):
    k = key(r["model"])
    if k + ":offpeak" in PRICES and off_peak(r["slug"]):
        k += ":offpeak"
    c = cc_cost(r["slug"], k)
    out["cc:" + r["slug"]] = {"cost": c[0], "price_key": k, "tiered": c[1], "requests": c[2], "tokens": c[3]}
for r in jsonl(EXPERIMENT / "results_codex.jsonl"):
    c = cx_cost(r["slug"], key(r["model"]))
    out["cx:" + r["slug"]] = {"cost": c[0], "tiered": c[1], "requests": c[2], "tokens": c[3]}
json.dump(out, sys.stdout, indent=1)
