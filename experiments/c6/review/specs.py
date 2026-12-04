# usage: specs.py PR_NUMBER
# Prints every proof fn signature with its requires/ensures (up to the body's opening brace), for the proof
# files a PR adds, so the claims a proof makes can be read in one place.
import re
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))  # also support python3 -I
from review_env import GIT

if len(sys.argv) != 2 or not sys.argv[1].isdecimal():
    raise SystemExit("usage: specs.py PR_NUMBER")
ref = f"refs/heads/pr-{sys.argv[1]}"
stats = subprocess.check_output(GIT + ["diff", "--numstat", f"refs/heads/main...{ref}"], text=True)
files = [line.split("\t")[-1] for line in stats.splitlines()]
files = [f for f in files if f.endswith((".rs", ".in")) and "src/cache/task.rs" not in f]
for f in files:
    lines = subprocess.check_output(GIT + ["show", f"{ref}:{f}"], text=True).splitlines()
    i = 0
    while i < len(lines):
        if re.match(r"\s*(pub(\([^)]*\))?\s+)?(broadcast\s+)?proof fn ", lines[i]):
            j, depth, out = i, 0, []
            while j < len(lines):
                out.append(lines[j].rstrip())
                if re.search(r"\{\s*$", lines[j]) and not re.search(r"(requires|ensures|decreases|recommends)\s*\{?\s*$", lines[j]) and j > i:
                    break
                if j == i and lines[j].rstrip().endswith("{"):
                    break
                j += 1
                if j - i > 40:
                    break
            print(f"--- {f}:{i + 1}")
            print("\n".join(out))
            i = j
        i += 1
