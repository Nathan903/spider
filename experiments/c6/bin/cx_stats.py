# usage: cx_stats.py SLUG MODEL EFFORT PR_URL
# Prints the "Run stats" section for a Codex-harness PR and appends one JSON line to results_codex.jsonl.
# Usage comes from the thread rollouts (main thread plus any subagent threads in the same clone),
# split at the moment the PR prompt was sent. Wall times come from the rollout's turn events.
import glob, json, os, subprocess, sys
from datetime import datetime

slug, model, effort, pr_url = sys.argv[1:5]
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
R = os.path.join(os.environ.get("C6_RUNS_DIR", f"{ROOT}/generated/runs"), f"codex-{slug}")
C = f"{R}/spider"
read = lambda n: open(f"{R}/{n}").read().strip() if os.path.exists(f"{R}/{n}") else ""
ts = lambda s: datetime.fromisoformat(s.replace("Z", "+00:00"))
pr_start = ts(read("pr_start"))
FIELDS = ["input_tokens", "cached_input_tokens", "output_tokens", "reasoning_output_tokens"]

threads = []
for p in glob.glob(os.path.expanduser("~/.codex/sessions/**/rollout-*.jsonl"), recursive=True):
    try:
        meta = json.loads(open(p).readline())["payload"]
    except (ValueError, KeyError):
        continue
    # Same clone path can hold threads from an earlier aborted attempt; keep only this run's threads.
    if meta.get("cwd") == C and ts(meta["timestamp"]).timestamp() >= ts(read("proof_start")).timestamp() - 120:
        threads.append((p, meta))

proof, total = {f: 0 for f in FIELDS}, {f: 0 for f in FIELDS}
models, efforts, sub_threads = set(), set(), 0
proof_turns = pr_turns = 0
proof_last_done = pr_first_start = pr_last_done = None
for p, meta in threads:
    is_main = meta.get("thread_source") == "user"
    sub_threads += not is_main
    before = last = None
    for line in open(p):
        try:
            d = json.loads(line)
        except ValueError:
            continue
        pl, t = d.get("payload") or {}, d.get("timestamp")
        if d.get("type") == "turn_context":
            models.add(pl.get("model"))
            efforts.add(pl.get("effort"))
        if d.get("type") != "event_msg":
            continue
        when = ts(t)
        if pl.get("type") == "token_count" and pl.get("info"):
            last = pl["info"]["total_token_usage"]
            if when < pr_start:
                before = last
        if is_main and pl.get("type") == "task_started":
            if when < pr_start:
                proof_turns += 1
            else:
                pr_turns += 1
                pr_first_start = pr_first_start or when
        if is_main and pl.get("type") == "task_complete":
            if when < pr_start:
                proof_last_done = when
            else:
                pr_last_done = when
    for f in FIELDS:
        proof[f] += (before or {}).get(f, 0)
        total[f] += (last or {}).get(f, 0)
pr_step = {f: total[f] - proof[f] for f in FIELDS}

proof_wall = (proof_last_done - ts(read("proof_start"))).total_seconds() if proof_last_done else None
pr_wall = (pr_last_done - pr_first_start).total_seconds() if pr_last_done and pr_first_start else None
g = json.loads(read("proof_goal.json") or "{}")
harness = json.loads(read("harness.json"))
diff = json.loads(subprocess.run(["gh", "pr", "view", pr_url, "--json", "additions,deletions,changedFiles"], capture_output=True, text=True).stdout or "{}")
followups = [l for l in read("followups.txt").splitlines() if l.strip()]


def hms(s):
    if s is None:
        return "n/a"
    s = round(s)
    return f"{s // 3600}h {s % 3600 // 60}m {s % 60}s" if s >= 3600 else f"{s // 60}m {s % 60}s"


num = lambda v: f"{v:,}"
row = lambda name, t: f"| {name} | {num(t['input_tokens'])} | {num(t['cached_input_tokens'])} | {num(t['output_tokens'])} | {num(t['reasoning_output_tokens'])} |"

md = f"""## Run stats (measured by the harness)

Recorded by the supervising session from the Codex thread logs (`~/.codex/sessions`) and the Codex goal store. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | {harness["version"]}, interactive TUI driven through tmux, `--dangerously-bypass-approvals-and-sandbox`, signed in with ChatGPT |
| Model | `{model}` |
| Model names in thread logs | {", ".join(f"`{m}`" for m in sorted(m for m in models if m))} |
| Reasoning effort | `{effort}` (thread logs: {", ".join(sorted(e for e in efforts if e))}) |
| Prompt delivery | pasted into the TUI, so `/goal` ran as Codex's goal command |
| Goal status at end of proof run | `{g.get("status", "n/a")}` |
| Proof run wall time | {hms(proof_wall)} |
| Goal time reported by Codex | {hms(g.get("time_used_seconds"))} |
| Proof run turns (main thread) | {proof_turns} |
| Subagent threads | {sub_threads or "none"} |
| PR step wall time | {hms(pr_wall)} ({pr_turns} turn{"s" if pr_turns != 1 else ""}) |
| Supervisor follow-up prompts | {len(followups) or "none"} |
| Code changes in this PR | +{diff.get("additions", "?")} / −{diff.get("deletions", "?")} in {diff.get("changedFiles", "?")} files |

| Step | Input (incl. cached) | Cached input | Output | Reasoning |
|---|---|---|---|---|
{row("Proof run", proof)}
{row("PR step", pr_step)}
{row("Total", total)}

Reasoning tokens are part of the output count. Codex does not report a cost for ChatGPT sign-in."""
if followups:
    md += "\n\nThe supervisor sent these follow-up prompts in the same thread after the PR prompt. Their usage is counted in the PR step.\n\n" + "\n".join(f"{i}. {l}" for i, l in enumerate(followups, 1))
print(md)

os.makedirs(os.environ.get("C6_RESULTS_DIR", f"{ROOT}/generated"), exist_ok=True)
with open(os.path.join(os.environ.get("C6_RESULTS_DIR", f"{ROOT}/generated"), "results_codex.jsonl"), "a") as f:
    f.write(json.dumps({"slug": slug, "model": model, "effort": effort, "pr": pr_url, "goal_status": g.get("status"),
                        "proof_wall_s": proof_wall, "goal_time_s": g.get("time_used_seconds"), "proof_turns": proof_turns,
                        "sub_threads": sub_threads, "pr_wall_s": pr_wall, "proof": proof, "pr_step": pr_step,
                        "total": total, "diff": diff, "models": sorted(m for m in models if m)}) + "\n")
