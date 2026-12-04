import json
import os
import re
import shlex
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
EXPERIMENT = HERE.parent
RUNS = Path(os.environ.get("C6_RUNS_DIR", EXPERIMENT / "runs")).expanduser().resolve()
REVIEW = Path(os.environ.get("C6_REVIEW_DIR", EXPERIMENT / "generated" / "review")).expanduser().resolve()
REPO = REVIEW / "spider"
GIT = ["git", "-C", str(REPO)]

# Each PR's own verification command, run from the repository root unless noted.
CMDS = {
    "15": "bash components/spider-storage/verus/verify.sh",
    "16": "verus --crate-type=lib --out-dir {T} components/spider-storage/verus/task_control_block_c6.rs",
    "17": "verus components/spider-storage/verus/c6_task_state_machine.rs --out-dir {T}",
    "18": "verus verification/verus/c6_task_state_machine.rs --out-dir {T}",
    "19": "cargo-verus build",  # from verus/c6
    "20": "verus verification/c6_task_state_machine.rs --out-dir {T}",
    "21": "verus verification/task_state_c6/src/lib.rs --out-dir {T}",
    "22": "verus verus_c6/c6_task_state_machine.rs --out-dir {T}",
    "23": "verus verification/c6_task_state_machine.rs --out-dir {T}",
    "24": "verus verification/c6.rs --out-dir {T}",
    "25": "verus components/spider-storage/proofs/c6_task_control_block.rs --out-dir {T}",
    "26": "python3 tools/verus/c6/verify.py",
    "27": "python3 verification/c6/check.py",
    "28": "verus verus/c6_task_state.rs --out-dir {T}",
    "29": "verus --crate-type=lib components/spider-storage/verus/task_state_machine.rs --out-dir {T}",
    "30": "verus proofs/c6.rs --rlimit 30 --out-dir {T}",
    "31": "python3 proofs/c6/verify.py",
    "32": "python3 components/spider-storage/verification/c6/verify.py",
    "33": "python3 verification/c6/verify.py",
    "34": "cargo verus verify -p spider-storage",
}


def mutant_output(pr):
    root = (REVIEW / "mutants").resolve()
    out = (root / f"pr-{pr}").resolve()
    if out.is_relative_to((HERE / "mutants").resolve()):
        raise SystemExit("C6_REVIEW_DIR would overwrite bundled mutant evidence")
    out.mkdir(parents=True, exist_ok=True)
    return out


def extract_pr(pr, work):
    with subprocess.Popen(GIT + ["archive", f"refs/heads/pr-{pr}"], stdout=subprocess.PIPE) as archive:
        result = subprocess.run(["tar", "-x", "-C", work], stdin=archive.stdout)
        if archive.wait() or result.returncode:
            raise SystemExit(f"Could not extract pr-{pr} from {REPO}; run setup_sources.py first")

    if pr == "19" and os.environ.get("CARGO_VERUS_DIR"):
        # This opt-in relocation changes only Cargo path dependencies in the temporary copy.
        source = Path(os.environ["CARGO_VERUS_DIR"]).expanduser().resolve()
        manifest = work / "verus/c6/Cargo.toml"
        crates = "vstd|builtin|builtin_macros|state_machines_macros"

        def remap(match):
            path = source / match[2]
            if not (path / "Cargo.toml").is_file():
                raise SystemExit(f"CARGO_VERUS_DIR is missing {match[2]}/Cargo.toml")
            return match[1] + json.dumps(str(path))

        text, count = re.subn(r'(path\s*=\s*)"/[^"\n]+/(' + crates + r')"', remap, manifest.read_text())
        if count != 4:
            raise SystemExit("Unexpected PR #19 Cargo.toml; not remapping its path dependencies")
        manifest.write_text(text)
        print("PR #19: remapped four absolute Verus dependencies in the temporary Cargo.toml", flush=True)


def verify(pr, work, target):
    cmd = [arg.format(T=target) for arg in shlex.split(CMDS[pr])]
    env = dict(os.environ, TMPDIR=str(target))
    if pr == "34":
        source = os.environ.get("CARGO_VERUS_DIR")
        if not source or not (Path(source).expanduser() / "vstd/Cargo.toml").is_file():
            raise SystemExit("PR #34 requires CARGO_VERUS_DIR pointing to the matching Verus source directory")
        vstd = (Path(source).expanduser() / "vstd").resolve()
        cmd += ["--config", f"patch.crates-io.vstd.path={json.dumps(str(vstd))}"]
        env["CARGO_TARGET_DIR"] = str(target)
    cwd = work
    if pr == "19":
        cwd /= "verus/c6"
        env["CARGO_TARGET_DIR"] = str(target)
    result = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, timeout=1800, env=env)
    label = shlex.join(cmd)
    if pr == "19":
        label = f"cd verus/c6 && CARGO_TARGET_DIR={shlex.quote(str(target))} {label}"
        if os.environ.get("CARGO_VERUS_DIR"):
            label += "  # path dependencies remapped via CARGO_VERUS_DIR"
    return label, result
