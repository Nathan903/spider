"""Check C6 using the lock-local Rust code from the current checkout."""

import argparse
import re
import subprocess
import tempfile
from pathlib import Path
from textwrap import dedent, indent


HERE = Path(__file__).resolve().parent
COMPONENTS = HERE.parents[2]


def item(source: str, header: str) -> str:
    """Read a rustfmt-formatted item ending with a brace at the opening line's indentation."""
    match = re.search(rf"^( *){header}[^{{}}]*\{{.*?^\1\}}", source, re.M | re.S)
    if match is None:
        raise ValueError(f"Rust item missing: {header}")
    return dedent(match[0])


def method(source: str, name: str) -> str:
    return item(source, rf"(?:pub(?:\(super\))? )?(?:async |const )?fn {name}(?=[<(])")


def body(method_source: str) -> str:
    return "{" + method_source.split("{", 1)[1]


def between(source: str, start: str, end: str) -> str:
    begin = source.index(start) + len(start)
    return dedent(source[begin : source.index(end, begin)]).rstrip()


def generate() -> str:
    storage = (COMPONENTS / "spider-storage/src/cache/task.rs").read_text()
    core = (COMPONENTS / "spider-core/src/task/mod.rs").read_text()
    ids = (COMPONENTS / "spider-core/src/types/id.rs").read_text()
    instance_id = re.search(r"^pub type TaskInstanceId = [^;]+;", ids, re.M)
    if instance_id is None:
        raise ValueError("Rust TaskInstanceId declaration missing")

    parts = {
        "TaskInstanceId": instance_id[0],
        "TaskState": item(core, "pub enum TaskState "),
        "TaskState.is_terminal": body(method(item(core, "impl TaskState "), "is_terminal")),
        "TerminationTaskControlBlock": item(storage, "struct TerminationTaskControlBlock "),
    }
    for name, methods in {
        "InstancePool": ("create", "is_full", "add", "remove", "contains", "is_empty"),
        "RetryCounter": ("new", "retry"),
        "TaskControlBlockBase": (
            "register_task_instance",
            "ensure_registrable",
            "add_task_instance",
            "admit_success",
            "succeed_task_instance",
            "fail_task_instance",
            "force_remove_task_instance",
            "cancel_non_terminal",
        ),
    }.items():
        parts[name] = item(storage, f"struct {name} ")
        implementation = item(storage, f"impl {name} ")
        for name_of_method in methods:
            parts[f"{name}.{name_of_method}"] = body(method(implementation, name_of_method))

    regular = item(storage, "impl SharedTaskControlBlock ")
    termination = item(storage, "impl SharedTerminationTaskControlBlock ")
    regular_create = method(regular, "create")
    termination_create = method(termination, "create")
    parts["regular_initial_state"] = between(
        regular_create, "let num_parents = task.get_parent_indices().len();\n", "let tdl_context"
    )
    parts["regular_pool_and_retries"] = (
        between(
            regular_create, "let tdl_context = task.get_tdl_context().clone();\n", "let timeout_policy"
        )
        .replace("task.get_execution_policy().max_num_instances as usize", "limit")
        .replace("task.get_execution_policy().max_num_retry as usize", "retries")
    )
    regular_init = item(regular_create, "let tcb = TaskControlBlock ")
    parts["regular_base"] = item(regular_init, "base: TaskControlBlockBase ") + ","
    parents_field = re.search(r"^ +num_unfinished_parents: [^,]+,", regular_init, re.M)
    if parents_field is None:
        raise ValueError("Rust num_unfinished_parents initializer missing")
    parts["regular_parents"] = parents_field[0].strip()
    parts["termination_initializer"] = item(
        termination_create, "let tcb = TerminationTaskControlBlock "
    ) + ";"

    lock = "let mut tcb = self.inner.lock().await;\n"
    parts["regular_register"] = between(
        method(regular, "register_task_instance"), lock, "Ok(ExecutionContext {"
    ).replace("let serialized_task_io = tcb.fetch_inputs().await?;", "inputs_result?;")

    admit = method(regular, "admit_task_instance_success").split(lock, 1)[1]
    parts["regular_admit"] = dedent(admit.removesuffix("\n}")).replace(
        "tcb.outputs.len()", "expected_outputs"
    )
    regular_success = method(regular, "succeed_task_instance")
    parts["regular_success"] = (
        between(regular_success, lock, "let partial_mutation_guard")
        .replace("task_outputs.len()", "num_task_outputs")
        .replace("tcb.outputs.len()", "expected_outputs")
    )
    # One iteration of the successor loop. The caller holds this successor's lock.
    parts["parent_succeeded"] = between(
        regular_success,
        "let mut child_tcb = child.inner.lock().await;\n",
        "drop(child_tcb);",
    ).replace("continue;", "return Ok(false);")

    template = (HERE / "task_state.rs.in").read_text()
    for key, code in parts.items():
        pattern = rf"^( *)// SOURCE {re.escape(key)}$"
        template, count = re.subn(pattern, lambda match: indent(code, match[1]), template, flags=re.M)
        if count != 1:
            raise ValueError(f"Expected one proof placeholder for {key}, found {count}")
    if "// SOURCE " in template:
        raise ValueError("Unfilled proof source placeholder")
    return template


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verus", default="verus", help="path to the Verus executable")
    parser.add_argument("--emit", type=Path, help="write the generated Rust input for inspection")
    args = parser.parse_args()

    source = generate()
    verus_path = Path(args.verus).resolve() if "/" in args.verus else args.verus
    with tempfile.TemporaryDirectory(prefix="spider-c6-") as directory:
        proof = args.emit.resolve() if args.emit is not None else Path(directory) / "task_state.rs"
        proof.write_text(source)
        return subprocess.run(
            [verus_path, "--no-cheating", "--triggers-mode", "silent", "--crate-type", "lib", proof],
            cwd=directory,
            check=False,
        ).returncode


if __name__ == "__main__":
    raise SystemExit(main())
