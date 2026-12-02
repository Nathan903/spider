"""Typecheck and verify TCB operations extracted from the production sources."""

import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
COMPONENTS = HERE.parents[2] / "components"
TASK = (COMPONENTS / "spider-storage/src/cache/task.rs").read_text()
STATE = (COMPONENTS / "spider-core/src/task/mod.rs").read_text()
ID = (COMPONENTS / "spider-core/src/types/id.rs").read_text()


def item(text, pattern, indent=""):
    """Extract one rustfmt-formatted item through its matching indentation-level brace."""
    matches = list(re.finditer(rf"^{indent}{pattern}.*?^{indent}\}}", text, re.M | re.S))
    if len(matches) != 1:
        raise ValueError(f"expected one item matching {pattern!r}, got {len(matches)}")
    return matches[0][0].removeprefix(indent)


def projected_fragments():
    """Import the concurrency-free parts of registration and task construction."""
    shared, _ = TASK.split("#[cfg(test)]\nimpl SharedTaskControlBlock", 1)
    impl = item(shared, "impl SharedTaskControlBlock ")
    register = item(impl, r"pub async fn register_task_instance\(", "    ").split(" {\n", 1)[1]
    # The TCB is already locked. An input read returns a nondeterministic Result;
    # constructing the ExecutionContext only clones fields after registration.
    register = register.removeprefix("        let mut tcb = self.inner.lock().await;\n")
    register = register.replace("let serialized_task_io = tcb.fetch_inputs().await?;", "inputs?;")
    returned_context = """Ok(ExecutionContext {
            task_instance_id: instance_id,
            tdl_context: tcb.base.tdl_context.clone(),
            timeout_policy: tcb.base.timeout_policy.clone(),
            serialized_task_io,
        })"""
    register = register.removesuffix("\n    }").replace(returned_context, "Ok(())")

    create = item(impl, r"async fn create\(", "    ")
    term = item(item(TASK, "impl SharedTerminationTaskControlBlock "), r"fn create\(", "    ")

    def base(constructor):
        return re.search(
            r"^            base: (TaskControlBlockBase \{.*?^            \}),",
            constructor,
            re.M | re.S,
        )[1]

    regular_init = re.search(
        r"let state = if num_parents ==.*?let timeout_policy = [^;]+;", create, re.S
    )[0]
    regular_init = regular_init.replace("task.get_tdl_context().clone()", "()")
    regular_init = regular_init.replace("task.get_execution_policy()", "policy")
    regular_init = regular_init.replace("policy.timeout_policy.clone()", "policy.timeout_policy")
    counter = re.search(r"^            num_unfinished_parents: [^,]+,", create, re.M)[0].strip()
    regular_init += f"\n        TaskControlBlock {{ base: {base(create)}, {counter} }}"
    term_init = base(term).replace("termination_task_descriptor.tdl_context.clone()", "()")
    return {"register_regular": register, "regular_init": regular_init, "term_init": term_init}


def generate():
    source = (HERE / "task.rs.in").read_text()

    # Read declarations and method bodies afresh. Only the contracts live in the template.
    def declaration(match):
        name = match[1]
        if name == "TaskInstanceId":
            return re.search(r"^pub type TaskInstanceId = [^;]+;", ID, re.M)[0]
        if name == "TaskState":
            return item(STATE, "pub enum TaskState ")
        return item(TASK, f"struct {name} ")

    def method(match):
        owner, name, result, spec = match.groups()
        impl = item(STATE if owner == "TaskState" else TASK, f"impl {owner} ")
        function = item(impl, rf"(?:pub )?(?:const )?fn {name}\(", "    ")
        signature, body = function.split(" {", 1)
        # PartialEq is derived for an enum with a String payload. Verus has no
        # contract for that derive; comparison to its unit variant is a tag test.
        for operator, negation in (("==", ""), ("!=", "!")):
            body = body.replace(
                f"self.state {operator} TaskState::Running",
                f"{negation}matches!(self.state, TaskState::Running)",
            )
        if result:
            inputs, output = signature.rsplit(" -> ", 1)
            signature = f"{inputs} -> ({result}: {output})"
        return f"    {signature}\n{spec}    {{{body}"

    # A new method on a protected field's owner needs an induction case, even
    # when no existing method changes. Reset is the only excluded operation.
    for owner in ("InstancePool", "RetryCounter", "TaskControlBlockBase"):
        methods = set(re.findall(r"^    (?:const )?fn (\w+)\(", item(TASK, f"impl {owner} "), re.M))
        specified = set(re.findall(rf"// @fn {owner}::(\w+)", source))
        if methods - {"reset"} != specified:
            raise ValueError(f"review verification coverage for {owner}: {methods ^ specified}")
    for name, fragment in projected_fragments().items():
        source = source.replace(f"// @fragment {name}", fragment)
    source = re.sub(r"^// @type (\w+)$", declaration, source, flags=re.M)
    return re.sub(
        r"^    // @fn (\w+)::(\w+)(?: => (\w+))?\n(.*?)^    // @body$",
        method,
        source,
        flags=re.M | re.S,
    )
