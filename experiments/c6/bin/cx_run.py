# usage: cx_run.py SLUG MODEL EFFORT
# Codex harness: fresh clone -> interactive `codex` TUI in tmux -> paste the /goal prompt -> wait until the
# goal leaves "active" and the thread is idle (4h cap) -> add fork remote -> paste the PR prompt -> wait
# (1h cap) -> quit. Writes timestamps, usage snapshots and the goal row to ~/c6exp/runs/codex-SLUG/.
import glob, json, os, shlex, sqlite3, subprocess, sys, time
from datetime import datetime, timezone

slug, model, effort = sys.argv[1:4]
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
R = os.path.join(os.environ.get("C6_RUNS_DIR", f"{ROOT}/generated/runs"), f"codex-{slug}")
C = f"{R}/spider"
TMUX = f"cx-{slug}"
now = lambda: datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
log = lambda msg: print(f"{now()} {msg}", flush=True)
sh = lambda *a, **k: subprocess.run(list(a), check=True, **k)


def write(name, text):
    with open(f"{R}/{name}", "w") as f:
        f.write(text if isinstance(text, str) else json.dumps(text, indent=1))


def pane():
    return subprocess.run(["tmux", "capture-pane", "-p", "-t", TMUX], capture_output=True, text=True).stdout


def alive():
    return subprocess.run(["tmux", "has-session", "-t", TMUX], capture_output=True).returncode == 0


def paste(path):
    sh("tmux", "load-buffer", "-b", TMUX, path)
    sh("tmux", "paste-buffer", "-p", "-b", TMUX, "-t", TMUX)
    time.sleep(2)
    sh("tmux", "send-keys", "-t", TMUX, "Enter")


def rollouts():
    """All rollout files (main thread and any subagents) whose cwd is this clone."""
    out = []
    for p in glob.glob(os.path.expanduser("~/.codex/sessions/**/rollout-*.jsonl"), recursive=True):
        if os.path.getmtime(p) < START_EPOCH - 5:
            continue
        try:
            meta = json.loads(open(p).readline())["payload"]
        except (ValueError, KeyError):
            continue
        if meta.get("cwd") == C:
            out.append((p, meta))
    return out


def main_rollout():
    for p, meta in rollouts():
        if meta.get("thread_source") == "user":
            return p, meta["id"]
    return None, None


def events(path):
    ev = []
    for line in open(path):
        try:
            d = json.loads(line)
        except ValueError:
            continue
        if d.get("type") == "event_msg":
            ev.append(d["payload"].get("type"))
    return ev


def goal(thread_id):
    db = sqlite3.connect(os.path.expanduser("~/.codex/goals_1.sqlite"))
    db.row_factory = sqlite3.Row
    row = db.execute("select * from thread_goals where thread_id = ?", (thread_id,)).fetchone()
    return dict(row) if row else None


def idle(path):
    ev = [e for e in events(path) if e in ("task_started", "task_complete", "turn_aborted")]
    return bool(ev) and ev[-1] in ("task_complete", "turn_aborted")


def usage_snapshot():
    snap = {}
    for p, meta in rollouts():
        last = None
        for line in open(p):
            try:
                d = json.loads(line)
            except ValueError:
                continue
            pl = d.get("payload") or {}
            if d.get("type") == "event_msg" and pl.get("type") == "token_count" and pl.get("info"):
                last = pl["info"]["total_token_usage"]
        snap[meta["id"]] = {"thread_source": meta.get("thread_source"), "source": meta.get("source"), "usage": last,
                            "turns": events(p).count("task_started")}
    return snap


if os.path.exists(R):
    raise SystemExit(f"Run already exists: {R}")
os.makedirs(R)
sh("git", "clone", "-q", "https://github.com/y-scope/spider.git", C)
sh("git", "-C", C, "checkout", "-q", "-B", "main", "38a6fd81d50e87e227c26e516d23b4ce0ce3b5b1")
write("base_commit", "38a6fd81d50e87e227c26e516d23b4ce0ce3b5b1\n")
sh("cp", f"{ROOT}/notionsdoc.md", f"{C}/notionsdoc.md")
if alive():
    raise SystemExit(f"tmux session already exists: {TMUX}")
START_EPOCH = time.time()
cmd = (f"cd {shlex.quote(C)} && codex -m {shlex.quote(model)} -c 'model_reasoning_effort=\"{effort}\"' "
       f"--dangerously-bypass-approvals-and-sandbox --no-alt-screen")
sh("tmux", "new-session", "-d", "-s", TMUX, "-x", "220", "-y", "50", cmd)
for _ in range(60):
    time.sleep(1)
    s = pane()
    if "1. Update now" in s:
        sh("tmux", "send-keys", "-t", TMUX, "Escape")
    elif "Trust this folder" in s:
        sh("tmux", "send-keys", "-t", TMUX, "Enter")
    elif "2. Use existing model" in s:  # retirement notice: keep the requested model
        sh("tmux", "send-keys", "-t", TMUX, "Down")
        time.sleep(0.5)
        sh("tmux", "send-keys", "-t", TMUX, "Enter")
        time.sleep(2)
    elif "Ask Codex to do anything" in s:
        break
else:
    log("TUI never became ready")
    write("pane_startup.txt", pane())
    sys.exit(1)
version = subprocess.run(["codex", "--version"], capture_output=True, text=True).stdout.strip()
write("harness.json", {"version": version, "model": model, "effort": effort, "command": cmd})

# Proof run.
write("proof_start", now())
paste(os.environ.get("CX_GOAL_PROMPT", f"{ROOT}/prompt_goal.txt"))
log("goal prompt sent")
path = tid = None
deadline = time.time() + 4 * 3600
outcome = None
while time.time() < deadline:
    time.sleep(30)
    if not alive():
        outcome = "tui-exited"
        break
    if not path:
        path, tid = main_rollout()
        if path:
            write("thread_id", tid)
            log(f"thread {tid}")
        continue
    g = goal(tid)
    if g and g["status"] != "active" and idle(path):
        time.sleep(20)  # let a continuation turn start if one is coming
        g = goal(tid)
        if g["status"] != "active" and idle(path):
            outcome = g["status"]
            break
else:
    outcome = "stopped at the 4-hour cap"
    sh("tmux", "send-keys", "-t", TMUX, "Escape")
    time.sleep(5)
    pause = f"{R}/pause.txt"
    write("pause.txt", "/goal pause")
    paste(pause)
    time.sleep(10)
write("proof_end", now())
write("proof_outcome", outcome or "unknown")
write("proof_usage.json", usage_snapshot())
write("proof_goal.json", goal(tid) if tid else {})
write("pane_proof_end.txt", pane())
log(f"proof done: {outcome}")
if outcome == "tui-exited" or not path:
    sys.exit(1)

# PR step.
sh("git", "-C", C, "remote", "add", "fork", "https://github.com/Nathan903/spider.git")
before = events(path).count("task_complete")
write("pr_start", now())
paste(os.environ.get("CX_PR_PROMPT", f"{ROOT}/prompt_pr_codex.txt"))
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
