"""Fetch only the experiment's pinned base and PR heads into a separate analysis repo."""
import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))  # also support python3 -I
from review_env import EXPERIMENT, GIT, REPO


def git(*args, **kwargs):
    return subprocess.run(GIT + list(args), check=True, text=True, **kwargs)


def has_commit(sha):
    result = subprocess.run(GIT + ["cat-file", "-t", sha], capture_output=True, text=True)
    return result.returncode == 0 and result.stdout.strip() == "commit"


def fetch(url, *refs):
    git("fetch", "--atomic", "--no-tags", "--no-write-fetch-head", "--", url, *refs)


def ensure_commit(url, sha):
    if not has_commit(sha):
        fetch(url, sha)
    if not has_commit(sha):
        raise SystemExit(f"Could not fetch pinned commit {sha}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--use-pinned-heads", action="store_true",
                        help="if a PR moved, try fetching its original SHA; never use the moved head")
    parser.add_argument("--from-bundle", action="store_true",
                        help="restore the saved proof branches and archive base locally, without network access")
    args = parser.parse_args()
    manifest = json.loads((EXPERIMENT / "manifest.json").read_text())
    base, upstream, fork = (manifest[key] for key in ("base_commit", "upstream_url", "fork_url"))
    pins = {}
    for run in manifest["runs"]:
        pr = run["pr"]
        if not isinstance(pr, int) or pr < 1 or pr in pins:
            raise SystemExit(f"Invalid or duplicate PR number: {pr!r}")
        pins[pr] = run["head_sha"]
    if not pins or not all(re.fullmatch(r"[0-9a-f]{40}", sha) for sha in (base, *pins.values())):
        raise SystemExit("Expected full pinned SHA-1 commit IDs in manifest.json")

    if REPO.is_symlink():
        raise SystemExit(f"Will not use a symlink as the analysis repository: {REPO}")
    if not REPO.exists():
        REPO.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["git", "init", "--bare", "--initial-branch=main", REPO], check=True)
    elif not (REPO / "HEAD").is_file() or git("rev-parse", "--is-bare-repository", capture_output=True).stdout.strip() != "true":
        raise SystemExit(f"Choose a C6_REVIEW_DIR with a bare analysis repository or no spider directory: {REPO}")

    # Fetch into staging refs first: a moved head must not replace the pr-N ref.
    observed = {pr: f"refs/c6/fetched/pr-{pr}" for pr in pins}
    if args.from_bundle:
        archive_repo = subprocess.check_output(
            ["git", "-C", str(EXPERIMENT), "rev-parse", "--show-toplevel"], text=True
        ).strip()
        ensure_commit(archive_repo, base)
        fork = str(EXPERIMENT / "proof-branches.bundle")
        fetch(fork, *(f"+refs/heads/pr-{pr}:{ref}" for pr, ref in observed.items()))
    else:
        ensure_commit(upstream, base)
        fetch(fork, *(f"+refs/pull/{pr}/head:{ref}" for pr, ref in observed.items()))
    moved = []
    for pr, sha in pins.items():
        actual = git("rev-parse", "--verify", observed[pr], capture_output=True).stdout.strip()
        if actual != sha:
            print(f"PR #{pr} moved: expected {sha}, found {actual}", file=sys.stderr)
            moved.append(pr)
    if moved and not args.use_pinned_heads:
        raise SystemExit("Analysis refs unchanged. To try the original commits by SHA, pass --use-pinned-heads.")
    for pr in moved:
        ensure_commit(fork, pins[pr])

    updates = [f"update refs/heads/main {base}"]
    updates += [f"update refs/heads/pr-{pr} {sha}" for pr, sha in pins.items()]
    git("update-ref", "--stdin", input="\n".join(updates) + "\n")
    print(f"Pinned base and {len(pins)} PR heads: {REPO}")


if __name__ == "__main__":
    main()
