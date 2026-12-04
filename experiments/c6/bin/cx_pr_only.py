# usage: cx_pr_only.py SLUG — recovery path when cx_run.py died after the proof run finished.
# Records the proof-run files from the live Codex thread, then runs the PR step in the same tmux TUI.
import json, os, sys, time
from datetime import datetime

src = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "cx_run.py")).read()
helpers = src[: src.index("if os.path.exists(R):")]
slug = sys.argv[1]
sys.argv = [sys.argv[0], slug, "?", "?"]
exec(helpers)  # defines R, C, TMUX, now, log, sh, write, pane, alive, paste, rollouts, main_rollout, events, goal, idle, usage_snapshot

START_EPOCH = datetime.fromisoformat(open(f"{R}/proof_start").read().strip().replace("Z", "+00:00")).timestamp()
tid = open(f"{R}/thread_id").read().strip()
path, _ = main_rollout()
g = goal(tid)
assert alive() and g["status"] != "active" and idle(path), "proof run is not finished"
write("proof_end", now())
write("proof_outcome", g["status"])
write("proof_usage.json", usage_snapshot())
write("proof_goal.json", g)
write("pane_proof_end.txt", pane())
log(f"proof recorded: {g['status']} (driver died before recording it)")

sh("git", "-C", C, "remote", "add", "fork", "https://github.com/Nathan903/spider.git")
before = events(path).count("task_complete")
write("pr_start", now())
paste(f"{ROOT}/prompt_pr_codex.txt")
log("PR prompt sent")
deadline = time.time() + 3600
while time.time() < deadline:
    time.sleep(20)
    if events(path).count("task_complete") > before and idle(path):
        time.sleep(15)
        if idle(path):
            break
write("pr_end", now())
write("pr_usage.json", usage_snapshot())
write("pane_pr_end.txt", pane())
log("PR step done")
