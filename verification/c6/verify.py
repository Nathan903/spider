"""Render the C6 proof from the current checkout and run Verus on it."""

import argparse
import re
import subprocess
import tempfile
from pathlib import Path
from textwrap import dedent, indent

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
TASK = (ROOT / "components/spider-storage/src/cache/task.rs").read_text()
CORE = (ROOT / "components/spider-core/src/task/mod.rs").read_text()
FLAGS = re.MULTILINE | re.DOTALL


def select(pattern, source, description, group=1):
    matches = list(re.finditer(pattern, source, FLAGS))
    if len(matches) != 1:
        raise ValueError(f"Expected one match for {description}, found {len(matches)}")
    return matches[0][group]


def method_body(owner, method):
    """Select a method from a rustfmt-formatted impl by its indentation."""
    source = CORE if owner == "TaskState" else TASK
    # SharedTaskControlBlock also has a test-only impl.
    impls = re.findall(rf"^impl {owner} \{{\n(.*?)^\}}", source, FLAGS)
    body = select(
        rf"^    (?:pub(?:\(super\))? |async |const )*fn {method}\b"
        r"[^{]*\{\n(.*?)^    \}",
        "\n".join(impls),
        f"{owner}::{method}",
    )
    return dedent(body).rstrip()


def locked_body(method):
    body = method_body("SharedTaskControlBlock", method)
    lock = "let mut tcb = self.inner.lock().await;\n"
    if not body.startswith(lock):
        raise ValueError(f"Expected {method} to start by locking the TCB")
    return body[len(lock):]


def source_fragment(key):
    if key == "TaskState":
        return select(r"^pub enum TaskState \{.*?^\}", CORE, key, 0)
    if key == "initial_state":
        body = method_body("SharedTaskControlBlock", "create")
        return select(r"let state = (if num_parents .*?\n\});", body, key)
    if key == "termination_state":
        body = method_body("SharedTerminationTaskControlBlock", "create")
        return select(r"^\s*state: (TaskState::\w+),", body, key)
    if key == "regular_registration":
        body = locked_body("register_task_instance")
        prefix = select(r"\A(.*?)^Ok\(ExecutionContext \{", body, key)
        # Represent the awaited input read by its arbitrary result.
        fetch = "let serialized_task_io = tcb.fetch_inputs().await?;"
        if prefix.count(fetch) != 1:
            raise ValueError("Input fetch changed")
        return prefix.replace(fetch, "inputs?;") + "Ok(())"
    if key == "regular_admission":
        return locked_body("admit_task_instance_success")
    if key == "regular_success":
        body = locked_body("succeed_task_instance")
        prefix = select(r"\A(.*?)^let partial_mutation_guard =", body, key)
        return prefix.rstrip() + "\nOk(())"
    if key == "parent_completion":
        body = method_body("SharedTaskControlBlock", "succeed_task_instance")
        block = select(
            r"^( +)let mut child_tcb = child.inner.lock\(\).await;\n(.*?)(?=^\1drop\(child_tcb\);)",
            body, key, 2,
        )
        # Project one successor-loop iteration, returning whether it published Ready.
        if block.count("continue;") != 1:
            raise ValueError("Successor loop control flow changed")
        return dedent(block).replace("continue;", "return Ok(false);") + "Ok(true)"
    return method_body(*key.split("::"))


def render():
    template = (HERE / "task.rs.in").read_text()
    return re.sub(
        r"^( *)// SOURCE (\S+)$",
        lambda m: indent(source_fragment(m[2]), m[1]),
        template,
        flags=re.MULTILINE,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--emit", type=Path, help="also save the expanded Verus input")
    args = parser.parse_args()
    proof = render()
    if args.emit:
        args.emit.write_text(proof)
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "c6.rs"
        path.write_text(proof)
        result = subprocess.run(["verus", "--crate-type=lib", "--no-cheating", str(path)], cwd=tmp)
        raise SystemExit(result.returncode)
