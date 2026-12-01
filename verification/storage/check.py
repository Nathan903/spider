"""Generate and verify the storage contracts against the current checkout."""

import runpy
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
OUTPUT = HERE.parents[1] / "build/verus-storage"

if __name__ == "__main__":
    OUTPUT.mkdir(parents=True, exist_ok=True)
    for target in ("task", "report", "tree", "cache"):
        print(f"Verifying {target}", flush=True)
        source = runpy.run_path(str(HERE / target / "project.py"))["generate"]()
        entry = OUTPUT / f"{target}.rs"
        entry.write_text(source)
        subprocess.run(
            ["verus", "--no-cheating", "--crate-type=lib", entry], cwd=OUTPUT, check=True
        )
