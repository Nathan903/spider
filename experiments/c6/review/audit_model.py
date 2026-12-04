# Re-applies the saved model mutants to the pinned PRs and reruns their own verifiers.
import argparse
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parent))  # also support python3 -I
from review_env import HERE, extract_pr, mutant_output, verify

PRS = "16 17 18 19 20 21 22 23 24 25 28 29 30".split()


def apply_patch(work, patch):
    # Saved unified diffs may use a/ and b/ prefixes or bare paths. A dry run
    # avoids partially applying the patch before trying the other strip level.
    for strip in (1, 0):
        cmd = ["patch", "--batch", "--forward", f"-p{strip}", "-i", str(patch)]
        result = subprocess.run(cmd + ["--dry-run"], cwd=work, capture_output=True, text=True)
        if result.returncode == 0:
            return subprocess.run(cmd, cwd=work, capture_output=True, text=True)
    return result


def audit(pr):
    source = HERE / "mutants" / f"pr-{pr}"
    out = mutant_output(pr)
    results = {}
    with TemporaryDirectory(prefix=f"aud{pr}-") as tmp:
        root = Path(tmp)
        base = root / "base"
        base.mkdir()
        extract_pr(pr, base)
        for name in ("baseline", "M1", "M2", "M3", "M4", "M5", "M6"):
            work = root / name
            shutil.copytree(base, work, symlinks=True)
            if name != "baseline":
                patch = source / f"model-{name}.patch"
                if not patch.exists() or not patch.stat().st_size:
                    results[name] = {"result": "no patch"}
                    continue
                result = apply_patch(work, patch)
                if result.returncode:
                    results[name] = {"result": "patch failed", "detail": (result.stdout + result.stderr)[-300:]}
                    continue
            target = root / f"out-{name}"
            target.mkdir()
            _, result = verify(pr, work, target)
            counts = re.findall(r"verification results:: (\d+) verified, (\d+) errors", result.stdout + result.stderr)
            passed = result.returncode == 0 and bool(counts) and all(e == "0" for _, e in counts)
            label = ("passes" if passed else "fails") if name == "baseline" else ("not caught" if passed else "caught")
            results[name] = {"result": label, "verus": counts, "exit": result.returncode}
    (out / "audit.json").write_text(json.dumps(results, indent=1))
    print(pr, " ".join(f"{name}={value['result']}" for name, value in results.items()), flush=True)


def main():
    parser = argparse.ArgumentParser(description="Replay saved model mutants (default: all 13 PRs).")
    parser.add_argument("prs", nargs="*", metavar="PR")
    for pr in parser.parse_args().prs or PRS:
        if pr not in PRS:
            parser.error(f"No model mutants for PR {pr}")
        audit(pr)


if __name__ == "__main__":
    main()
