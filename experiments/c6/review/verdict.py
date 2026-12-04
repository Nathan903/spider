# usage: verdict.py — prints, for each PR, the sentences in its model-written PR body and its README(s)
# that mention cancellation or force-removal, or say whether C6 holds, so the verdict can be read directly.
import json
import re
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))  # also support python3 -I
from review_env import EXPERIMENT, GIT, RUNS

PAT = re.compile(r"cancel|force|remov|holds as written|false as written|incomplete|omit|missing|not listed|does not list|doesn't list", re.I)
manifest = json.loads((EXPERIMENT / "manifest.json").read_text())
for run in manifest["runs"]:
    n, slug = run["pr"], run["slug"]
    ref = f"refs/heads/pr-{n}"
    body = (RUNS / slug / "pr_body_model.md").read_text()
    stats = subprocess.check_output(GIT + ["diff", "--numstat", f"refs/heads/main...{ref}"], text=True)
    files = [line.split("\t")[-1] for line in stats.splitlines()]
    readme = "".join(subprocess.check_output(GIT + ["show", f"{ref}:{f}"], text=True) for f in files if f.lower().endswith("readme.md"))
    text = re.sub(r"## Run stats \(measured by the harness\).*", "", body, flags=re.S) + "\n" + readme
    sents = re.split(r"(?<=[.!?])\s+|\n+", text)
    hits = [s.strip() for s in sents if PAT.search(s) and ("C6" in s or "→" in s or "->" in s or "Cancel" in s or "Ready" in s)]
    print(f"########## #{n}")
    seen = set()
    for s in hits:
        if s not in seen and len(s) < 400:
            seen.add(s)
            print("-", s)
