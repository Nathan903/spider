#!/usr/bin/env python3
"""Project the lock-local C6 code from this checkout and pass it to Verus."""

import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
from textwrap import dedent, indent

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
TASK = (ROOT / "components/spider-storage/src/cache/task.rs").read_text()
CORE = (ROOT / "components/spider-core/src/task/mod.rs").read_text()
IDS = (ROOT / "components/spider-core/src/types/id.rs").read_text()


def unique(pattern, source):
    matches = list(re.finditer(pattern, source, re.MULTILINE | re.DOTALL))
    if len(matches) != 1:
        raise ValueError(f"expected one match for {pattern!r}, found {len(matches)}")
    return matches[0]


def block(source, header, indent=0):
    # Rust's indentation identifies the closing brace of these items.
    pad = " " * indent
    return unique(rf"^{pad}{header}[^{{]*?({{\n.*?^{pad}}})$", source)[1]


def method(source, owner, name):
    impls = re.findall(rf"^impl {owner} \{{\n(.*?)^}}", source, re.MULTILINE | re.DOTALL)
    return block("\n".join(impls), rf"(?:pub(?:\([^)]*\))? )?(?:async |const )?fn {name}\b", 4)


def project(body):
    # Error variants are in one enum in the proof. Running has no payload,
    # so testing for Running can use a pattern instead of derived equality.
    return (
        body.replace(".into()", "")
        .replace("self.state.clone()", "clone_state(&self.state)")
        .replace("self.state == TaskState::Running", "matches!(self.state, TaskState::Running)")
        .replace("self.state != TaskState::Running", "!matches!(self.state, TaskState::Running)")
    )


def substitutions():
    parts = {
        "TaskState": block(CORE, "pub enum TaskState "),
        "TaskInstanceId": unique(r"^pub type TaskInstanceId = [^;]+;", IDS)[0],
        "InstancePool": block(TASK, "struct InstancePool "),
        "RetryCounter": block(TASK, "struct RetryCounter "),
        "regular_initial_state": unique(
            r"^        let state = if num_parents == 0 \{.*?^        \};", TASK
        )[0],
    }
    termination = method(TASK, "SharedTerminationTaskControlBlock", "create")
    parts["termination_initial_state"] = unique(
        r"^                state: (TaskState::\w+),$", termination
    )[1]

    for source, owner, methods in [
        (CORE, "TaskState", ("is_terminal",)),
        (TASK, "InstancePool", ("create", "is_full", "add", "remove", "contains", "is_empty")),
        (TASK, "RetryCounter", ("new", "retry")),
        (TASK, "TaskControlBlockBase", (
            "register_task_instance", "ensure_registrable", "add_task_instance", "admit_success",
            "succeed_task_instance", "fail_task_instance", "force_remove_task_instance",
            "cancel_non_terminal",
        )),
    ]:
        for name in methods:
            parts[f"{owner}.{name}"] = project(method(source, owner, name))

    # Extract the part under one successor's lock. Returning Ok(()) here
    # stands for continuing the parent function's loop or finishing this child.
    regular_success = method(TASK, "SharedTaskControlBlock", "succeed_task_instance")
    successor = unique(
        r"^                if child_tcb\.num_unfinished_parents == 0 \{"
        r".*?^                child_tcb\.base\.state = TaskState::Ready;$",
        regular_success,
    )[0]
    parts["parent_finished"] = indent(
        project(dedent(successor)).replace("continue;", "return Ok(());"), "        "
    )

    # Model only the prefix that can change this task's own state. Match
    # the lock, guard and base call in sequence in the production wrapper.
    lock = r"\A{\n        let mut tcb = self\.inner\.lock\(\)\.await;\n"
    for name, base_call in (
        ("admit_task_instance_success", "admit_success"),
        ("succeed_task_instance", "succeed_task_instance"),
    ):
        wrapper = method(TASK, "SharedTaskControlBlock", name)
        prefix = unique(
            lock
            + r"(        if [^\n]* != tcb\.outputs\.len\(\) \{.*?^        }\n"
            + rf"        tcb\.base\.{base_call}\(instance_id\))(?:\?;)?$",
            wrapper,
        )[1]
        prefix = (
            project(prefix)
            .replace("tcb.outputs.len()", "expected_outputs")
            .replace("task_outputs.len()", "num_task_outputs")
            .replace("tcb.base.", "tcb.")
        )
        parts[name + "_prefix"] = indent(dedent(prefix), "    ")

    regular_register = method(TASK, "SharedTaskControlBlock", "register_task_instance")
    register_prefix = unique(
        lock
        + r"(        tcb\.base\.ensure_registrable\(\)\?;\n"
        + r"        let serialized_task_io = tcb\.fetch_inputs\(\)\.await\?;\n"
        + r"        tcb\.base\.add_task_instance\(instance_id\);)$",
        regular_register,
    )[1]
    register_prefix = register_prefix.replace("tcb.base.", "tcb.").replace(
        "        let serialized_task_io = tcb.fetch_inputs().await?;",
        "        if !inputs_available {\n            return Err(CacheError::InputsUnavailable);\n        }",
    )
    parts["register_task_instance_prefix"] = indent(dedent(register_prefix), "    ")
    return parts


def main():
    parts = substitutions()
    template = (HERE / "c6.rs.in").read_text()
    source = re.sub(r"@\{([\w.]+)\}", lambda match: parts.pop(match[1]), template)
    if parts:
        raise ValueError(f"unused source excerpts: {', '.join(parts)}")
    if sys.argv[1:] == ["--emit"]:
        sys.stdout.write(source)
        return 0
    if sys.argv[1:]:
        raise SystemExit("usage: python3 proofs/c6/run.py [--emit]")
    verus = os.environ.get("VERUS", "verus")
    if "/" in verus:
        verus = str(Path(verus).resolve())
    with TemporaryDirectory(prefix="spider-verus-c6-") as tmp:
        path = Path(tmp) / "c6.rs"
        path.write_text(source)
        return subprocess.run([verus, str(path), "--no-cheating"], cwd=tmp).returncode


if __name__ == "__main__":
    raise SystemExit(main())
