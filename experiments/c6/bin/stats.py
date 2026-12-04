# usage: stats.py SLUG MODEL EFFORT PR_URL
# Prints the "Run stats" markdown section for the PR body and appends one JSON line to results.jsonl.
#
# Token counts and cost come from the JSON result's modelUsage, which is cumulative over the whole
# `claude -p` process even when the result belongs to a later turn (e.g. one woken by a background
# task). duration_ms and num_turns are per turn, so wall time comes from the harness timestamps and
# request/subagent counts come from the session transcript. The transcript is split at the PR prompt.
import glob, json, os, subprocess, sys
from collections import Counter
from datetime import datetime

slug, model, effort, pr_url = sys.argv[1:5]
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
r = os.path.join(os.environ.get("C6_RUNS_DIR", f"{root}/generated/runs"), slug)
read = lambda name: open(f"{r}/{name}").read().strip() if os.path.exists(f"{r}/{name}") else ""
FIELDS = ["inputTokens", "outputTokens", "thinkingTokens", "cacheReadInputTokens", "cacheCreationInputTokens", "costUSD"]
PR_PROMPT = open(f"{root}/prompt_pr.txt").read().strip()[:40]


def load(name):
    try:
        return json.loads(read(name))
    except ValueError:
        return None


def totals(result):
    t = {f: 0 for f in FIELDS}
    for u in result["modelUsage"].values():
        for f in FIELDS:
            t[f] += u.get(f, 0)
    return t


def transcript():
    """Per step ("proof", "pr"): token totals, main-agent API requests, subagent counts, model names."""
    sid = read("session_id")
    main = glob.glob(os.path.expanduser(f"~/.claude/projects/*/{sid}.jsonl"))
    subs = glob.glob(os.path.expanduser(f"~/.claude/projects/*/{sid}/subagents/*.jsonl"))
    entries = [(json.loads(l), True) for p in main for l in open(p)] + [(json.loads(l), False) for p in subs for l in open(p)]
    split = min((e["timestamp"] for e, _ in entries if e.get("type") == "user"
                 and isinstance((e.get("message") or {}).get("content"), str)
                 and e["message"]["content"].startswith(PR_PROMPT)), default="9999")
    steps = {s: {"tokens": {f: 0 for f in FIELDS}, "requests": set(), "agents": Counter(), "models": set()} for s in ("proof", "pr")}
    seen = set()
    for e, is_main in entries:
        msg = e.get("message") or {}
        if e.get("type") != "assistant" or not msg.get("usage") or msg.get("id") in seen:
            continue
        seen.add(msg.get("id"))
        st = steps["proof" if e.get("timestamp", "") < split else "pr"]
        u, t = msg["usage"], st["tokens"]
        t["inputTokens"] += u.get("input_tokens", 0)
        t["outputTokens"] += u.get("output_tokens", 0)
        t["thinkingTokens"] += (u.get("output_tokens_details") or {}).get("thinking_tokens", 0)
        t["cacheReadInputTokens"] += u.get("cache_read_input_tokens", 0)
        t["cacheCreationInputTokens"] += u.get("cache_creation_input_tokens", 0)
        st["models"].add(msg.get("model"))
        if is_main:
            st["requests"].add(msg.get("id"))
            for b in msg.get("content") or []:
                if isinstance(b, dict) and b.get("type") == "tool_use" and b.get("name") in ("Agent", "Task"):
                    st["agents"][b["input"].get("subagent_type") or "general-purpose"] += 1
    for st in steps.values():
        st["tokens"]["costUSD"] = None
    return steps


def hms(ms):
    if ms is None:
        return "n/a"
    s = round(ms / 1000)
    return f"{s // 3600}h {s % 3600 // 60}m {s % 60}s" if s >= 3600 else f"{s // 60}m {s % 60}s"


def ts_ms(a, b):
    if not a or not b:
        return None
    p = lambda x: datetime.strptime(x, "%Y-%m-%dT%H:%M:%SZ")
    return int((p(b) - p(a)).total_seconds() * 1000)


run, pr, tr = load("run.json"), load("pr.json"), transcript()
run_exit = read("run.exit")
proof = totals(run) if run else tr["proof"]["tokens"]
total = totals(pr) if pr else None
if total and run:
    pr_step = {f: total[f] - proof[f] for f in FIELDS}
else:
    pr_step = tr["pr"]["tokens"]
    total = {f: None if proof[f] is None or pr_step[f] is None else proof[f] + pr_step[f] for f in FIELDS}
models = sorted(set((run or {}).get("modelUsage", {})) | {m for m in tr["proof"]["models"] | tr["pr"]["models"] if m and not m.startswith("<")})
if run:
    outcome = f"{run['subtype']} ({run.get('terminal_reason')})" + (" — error" if run["is_error"] else "")
else:
    outcome = "stopped at the 4-hour cap" if run_exit == "124" else f"no result (exit {run_exit})"
proof_wall = ts_ms(read("proof_start"), read("proof_end"))
pr_wall = ts_ms(read("proof_end"), read("pr_end"))
followups = [l for l in read("followups.txt").splitlines() if l.strip()]
if followups:
    # The PR step spans several calls with supervisor gaps between them; sum each call's own duration.
    pr_calls = [json.load(open(p)) for p in sorted(glob.glob(f"{r}/pr*.json"))]
    pr_wall = sum(c["duration_ms"] for c in pr_calls)
    failed_calls = sum(1 for c in pr_calls if c["is_error"])
proof_api = run["duration_api_ms"] if run else None
requests = len(tr["proof"]["requests"])
agents = dict(tr["proof"]["agents"])

diff = json.loads(subprocess.run(["gh", "pr", "view", pr_url, "--json", "additions,deletions,changedFiles"], capture_output=True, text=True).stdout or "{}")
version = subprocess.run(["claude", "--version"], capture_output=True, text=True).stdout.split()[0]

num = lambda v: "n/a" if v is None else f"{v:,}"
cost = lambda v: "n/a" if v is None else f"${v:.2f}"
row = lambda name, t: f"| {name} | {num(t['inputTokens'])} | {num(t['outputTokens'])} | {num(t['thinkingTokens'])} | {num(t['cacheReadInputTokens'])} | {num(t['cacheCreationInputTokens'])} | {cost(t['costUSD'])} |"
sub = ", ".join(f"{k} × {v}" for k, v in agents.items()) or "none"

md = f"""## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code {version}, headless (`claude -p`), permission prompts bypassed |
| Model | `{model}` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | {", ".join(f"`{m}`" for m in models)} |
| Reasoning effort | `{effort}` |
| Proof run outcome | {outcome} |
| Proof run wall time | {hms(proof_wall)} |
| Proof run API time | {hms(proof_api)} |
| Proof run API requests (main agent) | {num(requests)} |
| Subagents launched in proof run | {sub} |
| PR step wall time | {hms(pr_wall)}{f" (sum of {len(pr_calls)} calls, {failed_calls} of which ended in a gateway error)" if followups else ""} |
| Supervisor follow-up prompts | {len(followups) if followups else "none"} |
| Code changes in this PR | +{diff.get("additions", "?")} / −{diff.get("deletions", "?")} in {diff.get("changedFiles", "?")} files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
{row("Proof run", proof)}
{row("PR step", pr_step)}
{row("Total", total)}

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates."""
if followups:
    md += "\n\nThe supervisor sent these follow-up prompts in the same session after the PR prompt. Their usage is counted in the PR step.\n\n" + "\n".join(f"{i}. {l}" for i, l in enumerate(followups, 1))
print(md)

os.makedirs(os.environ.get("C6_RESULTS_DIR", f"{root}/generated"), exist_ok=True)
with open(os.path.join(os.environ.get("C6_RESULTS_DIR", f"{root}/generated"), "results.jsonl"), "a") as f:
    f.write(json.dumps({"slug": slug, "model": model, "effort": effort, "pr": pr_url, "outcome": outcome,
                        "proof_wall_ms": proof_wall, "proof_api_ms": proof_api, "proof_requests": requests,
                        "subagents": agents, "pr_wall_ms": pr_wall, "proof": proof, "pr_step": pr_step,
                        "total": total, "diff": diff, "models": models}) + "\n")
