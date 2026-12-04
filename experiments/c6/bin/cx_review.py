# usage: cx_review.py SLUG — prints the last agent message of the proof run and of the PR step, and any PR URLs.
import glob, json, os, re, sys
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
R = os.path.join(os.environ.get("C6_RUNS_DIR", f"{ROOT}/generated/runs"), f"codex-{sys.argv[1]}")
tid = open(f"{R}/thread_id").read().strip()
pr_start = open(f"{R}/pr_start").read().strip().replace("Z", "") if os.path.exists(f"{R}/pr_start") else "9999"
path = glob.glob(os.path.expanduser(f"~/.codex/sessions/**/rollout-*{tid}.jsonl"), recursive=True)[0]
proof_msg = pr_msg = ""
for line in open(path):
    d = json.loads(line); p = d.get("payload") or {}
    if d.get("type") == "event_msg" and p.get("type") == "task_complete":
        if d["timestamp"][:19] < pr_start[:19]:
            proof_msg = p.get("last_agent_message") or ""
        else:
            pr_msg = p.get("last_agent_message") or ""
print("PROOF:", open(f"{R}/proof_outcome").read().strip(), "\n" + proof_msg[:700], "\n")
print("PR:\n" + pr_msg[:500])
print("PR URLs:", sorted(set(re.findall(r"github\.com/[\w.-]+/spider/pull/\d+", pr_msg))))
