"""Project the production task control block into a standalone Verus crate."""

import re
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from textwrap import dedent, indent

HERE = Path(__file__).resolve().parent
COMPONENTS = HERE.parents[2] / "components"


def item(text, header, margin=""):
    """Read a Rust item through the closing brace at its declaration's indentation."""
    pattern = rf"^{margin}{header}[^\n]*\n.*?^{margin}\}}$"
    matches = re.findall(pattern, text, re.MULTILINE | re.DOTALL)
    if len(matches) != 1:
        raise ValueError(f"expected one source item matching {header}, found {len(matches)}")
    return dedent(matches[0])


def split_at(text, anchor):
    """Split at a unique source anchor."""
    parts = text.split(anchor)
    if len(parts) != 2:
        raise ValueError(f"expected one occurrence of {anchor!r}")
    return parts


def replace_once(text, old, new):
    """Replace a unique source anchor."""
    return new.join(split_at(text, old))


def between(text, start, end):
    """Read the statements strictly between two source anchors."""
    _, suffix = split_at(text, start)
    fragment, _ = split_at(suffix, end)
    return fragment


def project(template):
    """Use the original synchronous methods and project the state-changing async fragments."""
    tasks = (COMPONENTS / "spider-storage/src/cache/task.rs").read_text()
    states = (COMPONENTS / "spider-core/src/task/mod.rs").read_text()
    ids = (COMPONENTS / "spider-core/src/types/id.rs").read_text()

    def method(owner, name, code=tasks):
        impls = re.findall(rf"^impl {owner} \{{\n(.*?)^\}}$", code, re.MULTILINE | re.DOTALL)
        header = rf"(?:pub(?:\(super\))? )?(?:async |const )?fn {name}(?:<[^>]+>)?\("
        return item("\n".join(impls), header, "    ")

    def locked_prefix(name, end):
        return between(
            method("SharedTaskControlBlock", name),
            "    let mut tcb = self.inner.lock().await;\n",
            end,
        )

    create = method("SharedTaskControlBlock", "create")
    create_termination = method("SharedTerminationTaskControlBlock", "create")
    succeed = method("SharedTaskControlBlock", "succeed_task_instance")
    fragments = {
        "TaskControlBlock": replace_once(
            item(tasks, r"struct TaskControlBlock \{"),
            "    children: Vec<SharedTaskControlBlock>,\n    inputs: Vec<InputReader>,\n"
            "    outputs: Vec<OutputWriter>,\n    prepared_children: Vec<PreparedChild>,\n",
            "",
        ),
        "regular_initial_state": between(
            create,
            "    let num_parents = task.get_parent_indices().len();\n",
            "    let tdl_context = task.get_tdl_context().clone();\n",
        ),
        "regular_initializer": replace_once(
            between(create, "    let tcb = ", "\n\n    Ok(Self {"),
            "        children,\n        inputs: input_readers,\n"
            "        outputs: output_writers,\n        prepared_children: Vec::new(),\n",
            "",
        ),
        "termination_initializer": replace_once(
            replace_once(
                between(create_termination, "    let tcb = ", "\n\n    Self {"),
                "termination_task_descriptor.tdl_context",
                "()",
            ),
            "execution_policy.timeout_policy",
            "()",
        ),
        "register_regular": replace_once(
            locked_prefix("register_task_instance", "    Ok(ExecutionContext {"),
            "    let serialized_task_io = tcb.fetch_inputs().await?;",
            "    inputs?;",
        ),
        "admit_regular": locked_prefix("admit_task_instance_success", "\n}"),
        "succeed_regular": locked_prefix("succeed_task_instance", "    let partial_mutation_guard"),
        "parent_finished": replace_once(
            between(
                succeed,
                "            let mut child_tcb = child.inner.lock().await;\n",
                "            drop(child_tcb);\n",
            ),
            "                continue;",
            "                return Ok(false);",
        ),
    }

    fragments["admit_regular"] = fragments["admit_regular"].replace(
        "tcb.outputs.len()", "expected_outputs"
    )
    fragments["succeed_regular"] = fragments["succeed_regular"].replace(
        "tcb.outputs.len()", "expected_outputs"
    ).replace("task_outputs.len()", "num_task_outputs")

    def expand(match):
        margin, name = match.groups()
        if name in fragments:
            code = fragments[name]
        elif name == "TaskState":
            code = item(states, r"#\[derive\(Debug, Clone, Eq, PartialEq\)\]\npub enum TaskState \{")
            code = replace_once(code, "#[derive(Debug, Clone, Eq, PartialEq)]", "#[derive(Debug)]")
        elif name == "TaskState::is_terminal":
            code = method("TaskState", "is_terminal", states)
        elif name == "TaskInstanceId":
            code = re.search(r"^pub type TaskInstanceId = [^;]+;$", ids, re.MULTILINE)[0]
        elif "::" in name:
            code = method(*name.split("::"))
        else:
            code = item(tasks, rf"struct {name} \{{")
        return indent(dedent(code).rstrip(), margin)

    return re.sub(r'^([ ]*)source!\("([\w:]+)"\);$', expand, template, flags=re.MULTILINE)


def main():
    """Verify the projected crate and return Verus's exit status."""
    with TemporaryDirectory(prefix="spider-c6-") as temp:
        source = Path(temp) / "c6.rs"
        source.write_text(project((HERE / "c6.rs").read_text()))
        command = ["verus", str(source), "--edition=2024", "--crate-type=lib", "--out-dir", temp]
        return subprocess.run([*command, *sys.argv[1:]], check=False).returncode


if __name__ == "__main__":
    sys.exit(main())
