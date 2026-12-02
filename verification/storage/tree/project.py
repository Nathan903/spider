"""Check the storage tree contracts against the current Rust source."""

import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
COMPONENTS = HERE.parents[2] / "components"
STORAGE = COMPONENTS / "spider-storage/src"
FILES = {
    "job": COMPONENTS / "spider-core/src/job.rs",
    "structure": STORAGE / "cache/tree/structure.rs",
    "event": STORAGE / "cache/tree/event.rs",
    "planner": STORAGE / "cache/tree/planner.rs",
    "committer": STORAGE / "state/tree_committer/mod.rs",
    "limits": STORAGE / "limits.rs",
    "database": STORAGE / "db/protocol.rs",
}


def one(pattern, text):
    matches = re.findall(pattern, text, re.MULTILINE | re.DOTALL)
    if len(matches) != 1:
        raise ValueError(f"expected one source match for {pattern!r}, got {len(matches)}")
    return matches[0]


def source(alias):
    return FILES[alias].read_text().split("#[cfg(test)]\nmod tests {")[0]


def body(alias, owner, method):
    implementation = one(rf"^impl(?:<'\w+>)? {owner}(?:<'\w+>)? \{{\n(.*?)^\}}", source(alias))
    return one(
        rf"^    (?:pub(?:\([^)]*\))? )?(?:const )?fn {method}\b[^(]*\([^{{]*?\)\s*(?:-> [^{{]*?)?(\{{\n.*?^    \}})",
        implementation,
    )


def replace_fragment(text, original, projection):
    """Refuse changes to the Rust operations represented by a projection."""
    pattern = r"\s*".join(map(re.escape, re.findall(r"\w+|[^\w\s]", original)))
    result, n = re.subn(pattern, lambda _: projection, text)
    if n != 1:
        raise ValueError(f"source no longer matches {original!r}")
    return result


def generate():
    proof = (HERE / "tree.rs.in").read_text()
    proof = re.sub(r"@body\((\w+), (\w+), (\w+)\)", lambda m: body(*m.groups()), proof)
    proof = re.sub(
        r"@type\((\w+), (\w+)\)",
        lambda m: one(rf"^pub ((?:enum|struct) {m[2]} \{{\n.*?^\}})", source(m[1])),
        proof,
    )
    proof = re.sub(
        r"@constant\((\w+)\)",
        lambda m: one(rf"^pub (const {m[1]}:[^;]*;)", source("limits")),
        proof,
    )

    # Project every JobStateUpdate constructor to its (from, to) pair. Each site must
    # occur once; new sites have no contract until they are added to the template.
    planner = source("planner")
    sites = re.findall(r"@edge\((\w+)\)", proof)
    if planner.count("JobStateUpdate::new(") != len(set(sites)):
        raise ValueError("the set of planner update constructors changed")
    for name in set(sites):
        function = body("planner", "EventPlan", name)
        args = one(r"JobStateUpdate::new\(\s*\w+,\s*([\w:.]+),\s*([\w:.]+),?\s*\)", function)
        bindings = re.findall(r"let to = [\w.]+\(\);", function)
        proof = proof.replace(
            f"@edge({name})", "{ " + " ".join(bindings) + f" ({args[0]}, {args[1]}) }}"
        )
    # A struct update may add outputs or an error, but must not override either state.
    for literal in re.findall(r"JobStateUpdate \{(.*?)\}", planner, re.DOTALL):
        if not re.fullmatch(
            r"\s*(?:outputs|error_message): [^,]+,\s*\.\.JobStateUpdate::new\([^)]*\)\s*,?\s*",
            literal,
        ):
            raise ValueError(f"unhandled update literal: {literal}")

    # The state projection starts after lookup and the root-id check. It ignores payload-limit
    # errors and secondary updates; those cannot add a new primary edge.
    dispatch = body("planner", "EventPlan", "of")
    dispatch = replace_fragment(
        dispatch,
        "let job_id = event.job_id; let Some(node) = overlay.node(job_id) else { return Ok(Self::untracked()); }; if matches!(event.kind, TreeEventKind::CancelRoot) && job_id != overlay.structure.root_id() { return Err(InternalError::NonRootCancelled(job_id)); }",
        "",
    )
    dispatch = replace_fragment(
        dispatch,
        "if let Err(error) = event.kind.ensure_accepts(node.state) { return Ok(Self::stale(error)); } let event_plan = match &event.kind {",
        "if !kind.accepted(node.state) { None } else { Some(match kind {",
    )
    projections = [
        ("Self::start_root(job_id, ready_task_indices.clone())", "start_root()"),
        ("children.is_empty()", "children@.len() == 0"),
        (
            "let mut event_plan = Self::complete_regular_tasks(job_id, &node, outputs.clone()); if node.completion_target() == JobState::Succeeded { event_plan.climb_after_success(overlay, job_id)?; } event_plan",
            "complete_regular_tasks(node)",
        ),
        (
            "let children = ChildJobUsage::of(children); if !children.is_within_job_limits() { return Err(InternalError::ChildrenOverJobLimits { job_id, count: children.count, size: children.size, }); } Self::register_children(job_id, outputs.clone(), children)",
            "register_children()",
        ),
        (
            "let mut event_plan = Self::complete_commit(job_id); event_plan.climb_after_success(overlay, job_id)?; event_plan",
            "complete_commit()",
        ),
        ("Self::complete_cleanup(job_id)", "complete_cleanup()"),
        ("Self::fail_and_abort(job_id, &node, message, overlay)?", "fail_job(node.state)"),
        ("Self::abort_from_root(job_id, &node, overlay)", "deactivate(node)"),
        ("}; Ok(event_plan)", "}) }"),
    ]
    for original, projected in projections:
        dispatch = replace_fragment(dispatch, original, projected)
    replace_fragment(
        body("planner", "EventPlan", "fail_and_abort"),
        "let mut event_plan = Self::fail_job(job_id, node.state, message);",
        "",
    )
    replace_fragment(
        body("planner", "EventPlan", "abort_from_root"), "event_plan.deactivate(root_id, root);", ""
    )
    proof = proof.replace("@primary", dispatch)

    # VecDeque::drain and Vec::extend lack vstd contracts. Keep their length effects.
    take = body("committer", "PendingQueue", "take_events")
    take = replace_fragment(
        take,
        "let (mut cancels, mut failures): (VecDeque<Pending>, VecDeque<Pending>) = std::mem::take(&mut self.fast_forward).into_iter().partition(|pending| matches!(pending.event.kind, TreeEventKind::CancelRoot));",
        "",
    )
    take = replace_fragment(take, "let mut events = Vec::new();", "let mut events = 0usize;")
    take = replace_fragment(
        take,
        "for queue in [&mut cancels, &mut failures, &mut self.regular] {",
        "let queues = [cancels, failures, regular];\nfor i in 0..3usize\n invariant events <= MAX_EVENTS_PER_ROUND\n { let queue = queues[i];",
    )
    take = replace_fragment(take, "queue.len()", "queue")
    take = replace_fragment(take, "events.len()", "events")
    take = replace_fragment(
        take,
        "events.extend(queue.drain(..num_taken));",
        "assert(num_taken <= queue); events += num_taken;",
    )
    take = replace_fragment(take, "cancels.append(&mut failures); self.fast_forward = cancels;", "")
    proof = proof.replace("@take_events", take)

    admission = body("planner", "Plan", "admission")
    admission = replace_fragment(
        admission,
        "if let Some(update) = event_plan.updates.iter().find(|update| { self.updates.iter().any(|planned_update| planned_update.job_id == update.job_id) }) { return Admission::JobConflict(update.job_id); }",
        "if conflict { return false; }",
    )
    admission = replace_fragment(admission, "let payload_size = event_plan.payload_size();", "")
    admission = replace_fragment(admission, "Admission::Admitted", "true")
    admission = replace_fragment(admission, "Admission::PayloadBudgetExceeded", "false")
    proof = proof.replace("@admission", admission.replace("self.payload_size", "planned"))

    planned = body("planner", "Overlay", "planned")
    for field, overlay_field in [
        ("state", "planned_states"),
        ("num_active_children", "planned_num_active_children"),
    ]:
        lookup = f"self.{overlay_field}.get(&job_id)"
        planned = replace_fragment(
            planned,
            f"{lookup}.copied().unwrap_or(node.{field})",
            f"match {lookup} {{ Some(x) => *x, None => node.{field} }}",
        )
    proof = proof.replace("@planned", planned)

    root = body("structure", "TreeStructure", "new_root")
    root = replace_fragment(
        root,
        "HashMap::from([(root_id, root)])",
        "{ let mut nodes = HashMap::new(); nodes.insert(root_id, root); nodes }",
    )
    proof = proof.replace("@new_root", root)

    apply = body("structure", "TreeStructure", "apply_state")
    # vstd specifies get and insert but not HashMap::get_mut.
    apply = replace_fragment(
        apply,
        'self.nodes.get_mut(&job_id).expect("a job whose state is applied should be in the tree").state = state;',
        'let node = *self.nodes.get(&job_id).expect("a job whose state is applied should be in the tree"); self.nodes.insert(job_id, TreeNode { state, ..node });',
    )
    proof = proof.replace("@apply_state", apply)

    climb = body("planner", "EventPlan", "climb_after_success")
    decrement = one(
        r"let num_active_children = (parent\s*\.num_active_children\s*\.checked_sub\(\d+\))\s*\.ok_or\(InternalError::BlockingJobWithoutActiveChild\(parent_id\)\)\?;\s*self.num_active_children\s*\.insert\(parent_id, num_active_children\);\s*if num_active_children > 0 \{\s*return Ok\(\(\)\);\s*\}",
        climb,
    )
    proof = proof.replace("@decrement", decrement)
    registration = body("structure", "TreeStructure", "insert_children")
    registration = replace_fragment(
        registration,
        "for (child_id, _) in &children {",
        """for i in 0..children.len()
            invariant
                self.nodes@ == old(self).nodes@,
                child_ids@ == registered_ids(children@, i as nat),
                child_ids@.finite(),
                child_ids@.len() == i,
                forall|j: int| 0 <= j < i ==> !self.nodes@.contains_key(#[trigger] children@[j].0),
            { let child_id = &children[i].0;""",
    )
    registration = replace_fragment(
        registration,
        "let parent = self.nodes.get_mut(&parent_id).ok_or(InternalError::JobNotFound(parent_id))?;",
        "let mut parent = *self.nodes.get(&parent_id).ok_or(InternalError::JobNotFound(parent_id))?;",
    )
    registration = replace_fragment(
        registration,
        "self.nodes.extend(children);",
        """self.nodes.insert(parent_id, parent);
        let ghost base = self.nodes@;
        for i in 0..children.len()
            invariant
                self.nodes@ == extend_nodes(base, children@, i as nat),
                self.nodes@.contains_key(parent_id),
                self.nodes@[parent_id] == parent,
                forall|j: int| 0 <= j < children.len() ==> parent_id != #[trigger] children@[j].0,
            { let (id, child) = children[i]; self.nodes.insert(id, child); }
        proof {
            if agrees(base, cache) && (forall|i: int| 0 <= i < children.len() ==> !(#[trigger] children@[i].1.state).terminal()) {
                registration_agrees(base, cache, children@, children@.len());
            }
        }""",
    )
    return proof.replace("@insert_children", registration)
