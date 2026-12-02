"""Verify the storage report path with the Rust decisions from this checkout."""

import re
from pathlib import Path
from textwrap import dedent

HERE = Path(__file__).resolve().parent
COMPONENTS = HERE.parents[2] / "components"
STORAGE = COMPONENTS / "spider-storage/src"


def body(source, name):
    """Extract one Rust function at its declaration's indentation."""
    pattern = rf"^(?P<i> *)[^\n/]*?\bfn {name}(?:<[^\n]*?>)?\(.*?\{{\n(.*?)^\1\}}"
    found = list(re.finditer(pattern, source, re.S | re.M))
    if len(found) != 1:
        raise ValueError(f"expected one definition of {name}, found {len(found)}")
    return dedent(found[0][2]).strip()


def once(text, anchor):
    if text.count(anchor) != 1:
        raise ValueError(f"expected exactly one source anchor: {anchor}")
    return text.split(anchor)


def between(text, start, end):
    return once(once(text, start)[1], end)[0]


def sub(text, pattern, replacement):
    text, n = re.subn(pattern, lambda _: replacement, text, flags=re.S)
    if n != 1:
        raise ValueError(f"expected one match for {pattern}, found {n}")
    return text


def generate():
    task = (STORAGE / "cache/task.rs").read_text()
    job = (STORAGE / "cache/job.rs").read_text().split("#[cfg(test)]\nmod tests")[0]
    state = (STORAGE / "state/service/state.rs").read_text()
    fence = (STORAGE / "db/mariadb/fence.rs").read_text()
    task_state = (COMPONENTS / "spider-core/src/task/mod.rs").read_text()
    job_state = (COMPONENTS / "spider-core/src/job.rs").read_text()
    shutdown = (STORAGE / "partial_mutation.rs").read_text()
    shared = task.split("impl SharedTaskControlBlock {", 1)[1].split("#[cfg(test)]", 1)[0]
    success = body(shared, "succeed_task_instance")
    report = body(job, "succeed_task_instance")
    pieces = {}
    pieces["task_states"] = re.search(r"pub enum TaskState \{[^}]+\}", task_state)[0]
    pieces["job_states"] = re.search(r"pub enum JobState \{[^}]+\}", job_state)[0]
    pieces["task_terminal"] = body(task_state, "is_terminal")
    pieces["job_terminal"] = body(job_state, "is_terminal")
    pieces["running"] = body(job_state, "is_running")
    for name in (
        "ensure_running",
        "ensure_commit_ready",
        "ensure_cleanup_ready",
        "ensure_succeeded",
    ):
        pieces[name] = body(job, name)

    # Introduce observations only where production acquires a lock or performs I/O.
    # Everything inside the write lock after acquisition is compiled by Verus.
    write = body(task, "write_outputs")
    pieces["write_slot"] = dedent(
        between(write, "let mut output = output_writer.write().await;\n", "\n}")
    )
    pieces["check_arity"] = between(
        success,
        "let mut tcb = self.inner.lock().await;\n",
        "tcb.base.succeed_task_instance(instance_id)?;",
    ).strip()
    pieces["successor"] = dedent(
        between(
            success, "let mut child_tcb = child.inner.lock().await;\n", "\n    }\n    drop(tcb);"
        )
    ).replace("continue;", "return Ok(());")
    pieces["successor"] = re.sub(r'"child task [^"]*"\s*\.to_owned\(\)', "()", pieces["successor"])
    # The model executes one fetch_sub in this atomic's modification order. Keep the
    # ordering, operands, returned-value adjustment and branch predicates verbatim.
    pieces["decrement"] = next(
        line for line in report.splitlines() if "let num_incomplete_tasks =" in line
    )
    branches = between(
        report, pieces["decrement"], "let outputs = job.task_graph.read_output_payloads().await?;"
    )
    branches = sub(
        branches,
        r"return Err\(InternalError::TaskGraphCorrupted\(\s*\"no incomplete tasks while new ready task indices are generated\"\.to_owned\(\),\s*\)\s*\.into\(\)\);",
        "return Action::Corrupt;",
    )
    branches = sub(
        branches,
        r"job\.inbound_queue_sender\s*\.send_task_ready\(jcb.owner_id, jcb.id, ready_task_indices\)\s*\.await\?;\s*partial_mutation_guard.disarm\(\);\s*return Ok\(job.state\);",
        "return Action::PublishReady;",
    )
    pieces["after_decrement"] = (
        branches.replace(
            "partial_mutation_guard.disarm();\n    return Ok(job.state);", "return Action::Return;"
        )
        + "Action::ReadOutputs"
    )

    scan = body(task, "get_all_ready_task_indices")
    scan = scan.replace(
        "for shared_tcb in &self.tasks {",
        "for shared_tcb in it: self.tasks.iter()\n    invariant it.elements == self.tasks@, 0 <= it.pos <= self.tasks.len(), ready_task_indices@ == ready_prefix(self.tasks@, it.pos as nat),\n{",
    )
    scan = scan.replace("let tcb = shared_tcb.inner.lock().await;", "let tcb = shared_tcb;")
    pieces["ready_scan"] = scan
    resend = once(body(job, "resend_ready_tasks"), "let jcb = &self.inner;")[1]
    for guard_name in ("running", "commit_ready", "cleanup_ready"):
        resend = resend.replace(
            f"if let Ok(job) = jcb.job_execution_state.read_{guard_name}().await",
            f"if {guard_name}.ensure_{guard_name}().is_ok()",
        )
    resend = resend.replace(
        "job.task_graph.get_all_ready_task_indices().await", "tasks.get_all_ready_task_indices()"
    )
    for send, event in (
        ("task", "Regular(ready_task_indices)"),
        ("commit", "Commit"),
        ("cleanup", "Cleanup"),
    ):
        args = ", ready_task_indices" if send == "task" else ""
        resend = sub(
            resend,
            rf"job\.inbound_queue_sender\s*\.send_{send}_ready\(jcb.owner_id, jcb.id{args}\)\s*\.await\?;",
            f"sent = Publication::{event};",
        )
    pieces["resend"] = resend.replace("Ok(())", "sent")
    committer = (STORAGE / "state/tree_committer/mod.rs").read_text()
    pieces["committer_drop"] = re.sub(r"tracing::error!\([^;]+?\);", "", body(committer, "drop"))
    pieces["session_id"] = re.search(
        r"^pub type SessionId = [^;]+;",
        (COMPONENTS / "spider-core/src/types/id.rs").read_text(),
        re.M,
    )[0]
    pieces["rpc_session"] = body(state, "validate_session")
    pieces["db_session"] = sub(
        body(fence, "ensure_fence_holds"),
        r'DbError::CorruptedDbState\(format!\("storage fence `\{\}` does not exist", self\.fence_id\)\)',
        "DbError::CorruptedDbState",
    )
    # Translate the SQL expression (not the lock manager). The first bind is the
    # candidate session. An older process can arrive late and attempt its bump again.
    bump = body(fence, "bump_fence_on_connection")
    once("".join(bump.split()), "sqlx::query(BUMP_QUERY).bind(session_id).bind(fence_id)")
    update = between(bump, "UPDATE `{table}` SET `session_id` = ", " WHERE `id` = ?;")
    pieces["bump_value"] = sub(
        update,
        r"^GREATEST\(`session_id`, \?\)$",
        "if stored > candidate { stored } else { candidate }",
    )
    guard = body(shutdown.split("impl Drop for PartialMutationGuard", 1)[1], "drop")
    guard = once(guard, ".unzip();")[1]
    guard = re.sub(r"tracing::(?:warn|error)!\([^;]+?\);", "", guard)
    pieces["guard_drop"] = guard.replace("std::thread::panicking()", "panicking")
    monitor = body(state.split("Drop for HandlerBodyJoinGuard", 1)[1], "drop")
    monitor = between(monitor, "self.task_tracker.spawn(async move {", "\n});")
    monitor = re.sub(r"tracing::(?:warn|error)!\([^;]+?\);", "", monitor)
    pieces["abandoned_body"] = monitor.replace("join_handle.await", "outcome").replace(
        "shutdown_handle.shut_down_fatally();", "return true;"
    )

    # Check the production callers that connect the small verified sections. These
    # source checks are not a verification of Tokio, MariaDB, or the surrounding RPC.
    for name in (
        "create_task_instance",
        "succeed_task_instance",
        "fail_task_instance",
        "succeed_commit_task_instance",
        "succeed_cleanup_task_instance",
    ):
        if not body(state, name).startswith("self.validate_session(session_id)?;"):
            raise ValueError(f"{name} no longer gates entry on the request session")
    for name, required in (
        ("regular", "running"),
        ("commit", "commit_ready"),
        ("cleanup", "cleanup_ready"),
    ):
        creator = body(job, f"create_{name}_task_instance")
        if not creator.startswith(f"let job = jcb.job_execution_state.read_{required}().await?;"):
            raise ValueError(f"{name} instance no longer starts with its job-state guard")
        if f"self.validate_and_read(JobExecutionState::ensure_{required})" not in body(
            job, f"read_{required}"
        ):
            raise ValueError(f"read_{required} no longer uses its state predicate")
    for name in ("create", "from_prepared_child"):
        once(body(job, name), "num_incomplete_tasks: AtomicUsize::new(num_tasks)")
    once(body(job, "create"), "let num_tasks = job_submission.task_graph().get_num_tasks();")
    once(
        body(job, "from_prepared_child"),
        "let (task_graph, num_tasks) = prepared_child.into_parts();",
    )
    read = "job.task_graph.read_output_payloads().await?"
    if job.count(read) != 3:
        raise ValueError("review the job-output read sites")
    for name, gate in (
        ("get_outputs", "read_succeeded"),
        ("create_commit_task_instance", "read_commit_ready"),
    ):
        before_read, _ = once(body(job, name), read)
        once(before_read, f"jcb.job_execution_state.{gate}().await?;")
    _, after_read = once(report, read)
    once(after_read, "TreeEventKind::RegularTasksDone { outputs, children }")
    before_flip, after_flip = once(success, "tcb.base.succeed_task_instance(instance_id)?;")
    once(before_flip, "if task_outputs.len() != tcb.outputs.len()")
    once(after_flip, "tcb.write_outputs(task_outputs).await?;")
    before_decrement, _ = once(report, pieces["decrement"])
    if not re.search(
        r"let \(ready_task_indices, partial_mutation_guard\) = tcb\s*\.succeed_task_instance\(.*?\)\s*\.await\?;",
        before_decrement,
        re.S,
    ):
        raise ValueError("job debit is no longer preceded by a successful task report")

    template = (HERE / "proof.rs.in").read_text()
    for name, snippet in pieces.items():
        marker = f"// @source {name}\n"
        left, right = once(template, marker)
        template = left + snippet + "\n" + right
    if "// @source" in template:
        raise ValueError("unexpanded Rust source marker")
    return template
