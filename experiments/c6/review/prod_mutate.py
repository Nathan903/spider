# Applies each standard mutant to a fresh copy of the pinned PR and runs its verifier.
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parent))  # also support python3 -I
from mutants import MUTANTS
from review_env import CMDS, HERE, extract_pr, mutant_output, verify

FILES = ["components/spider-storage/src/cache/task/base.rs", "components/spider-storage/src/cache/task.rs"]
PINS = {
    "27": ("verification/c6/check.py", "3f3cfb2b212c687f85ee7232d2b74f61973a00d83d246cac4d96244676f421af"),
    "31": ("proofs/c6/verify.py", "5fe987493f6f6d4877f822b8a91e7ebeef824b4ba76026922dd1d4b3c405e563"),
}


def run(pr, base, out, variant, mutant, bypass):
    with TemporaryDirectory(prefix=f"pm{pr}-{variant}-") as tmp:
        work = Path(tmp) / "source"
        target = Path(tmp) / "target"
        shutil.copytree(base, work, symlinks=True)
        target.mkdir()
        applied = None
        if mutant:
            patch = HERE / "mutants" / f"pr-{pr}" / f"prod-{variant}.patch"
            if patch.is_file():
                subprocess.run(["patch", "-p1", "--forward", "-i", str(patch)], cwd=work, check=True,
                               capture_output=True, text=True)
                applied = ", ".join(re.findall(r"^\+\+\+ b/(.+)$", patch.read_text(), re.M))
            else:
                for file in FILES:
                    path = work / file
                    if path.exists():
                        text = path.read_text()
                        if mutant["old"] in text:
                            path.write_text(text.replace(mutant["old"], mutant["new"], 1))
                            applied = file
                            break
            if not applied:
                raise SystemExit(f"Mutant {variant} did not apply to PR #{pr}; refusing an unmodified test")
        cmd, result = verify(pr, work, target)
        text = result.stdout + result.stderr

        # Let the verifier inspect the changed source instead of stopping at source drift.
        if bypass:
            script, old = PINS[pr]
            path = work / script
            for updates in range(1, 4):
                hit = (re.search(r"source drift in C6 declarations/impls: ([0-9a-f]{64})", text)
                       or re.search(r"update SOURCE_REMAINDER_SHA256 to ([0-9a-f]{64})", text))
                if not hit:
                    break
                path.write_text(path.read_text().replace(old, hit.group(1)))
                cmd, result = verify(pr, work, target)
                text = f"[hash pin updated {updates}x to accept the mutated source]\n" + result.stdout + result.stderr
            variant += "-pinbypass"

        counts = re.findall(r"verification results:: (\d+) verified, (\d+) errors", text)
        res = {"variant": variant, "applied_to": applied, "exit": result.returncode, "results": counts,
               "passed": result.returncode == 0 and bool(counts) and all(e == "0" for _, e in counts)}
        (out / f"prod-{variant}.out").write_text(f"$ {cmd}\n(cwd: copy of pr-{pr}, mutant {variant} applied to {applied})\n\n{text}")
        (out / f"prod-{variant}.json").write_text(json.dumps(res))
        return res


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pr", choices=CMDS)
    pr = parser.parse_args().pr
    bypass = bool(os.environ.get("BYPASS"))
    if bypass and pr not in PINS:
        parser.error("BYPASS is only for PRs 27 and 31")
    out = mutant_output(pr)
    with TemporaryDirectory(prefix=f"pm{pr}-") as tmp:
        base = Path(tmp)
        extract_pr(pr, base)
        results = [run(pr, base, out, "baseline", None, bypass)]
        results += [run(pr, base, out, name, mutant, bypass) for name, mutant in MUTANTS.items()]
    for r in results:
        print(pr, r["variant"], "PASS" if r["passed"] else "FAIL", r["applied_to"], r["results"], "exit", r["exit"])


if __name__ == "__main__":
    main()
