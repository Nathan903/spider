"""Check the production cache and round control flow with Verus."""

import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
COMPONENTS = HERE.parents[2] / "components"
STORAGE = COMPONENTS / "spider-storage/src"
CACHE = STORAGE / "state/job_cache.rs"
ROUND = STORAGE / "state/tree_committer/round.rs"
JOB = COMPONENTS / "spider-core/src/job.rs"


def body(path, name):
    """Extract the complete rustfmt-formatted method, excluding line comments."""
    text = path.read_text().split("#[cfg(test)]\nmod tests")[0]
    methods = re.findall(rf"^    [^\n]*\bfn {name}\(.*? \{{(.*?)^    \}}", text, re.S | re.M)
    if len(methods) != 1:
        raise ValueError(f"expected one {name} in {path}")
    return re.sub(r"(?m)^\s*//[^\n]*\n", "\n", methods[0])


def project(text, edits):
    """Replace each listed adapter exactly once, ignoring whitespace between Rust tokens."""
    for before, after in edits:
        # Keep punctuation exact; allow rustfmt to break a method chain or argument list.
        tokens = re.findall(r'"(?:\\.|[^"\\])*"|[\w]+|::|=>|->|\S', before)
        pattern = r"\s*".join(map(re.escape, tokens))
        text, count = re.subn(pattern, lambda _: after, text)
        if count != 1:
            raise ValueError(f"expected one adapter for {before!r}, found {count}")
    return text


def generate():
    insert = project(
        body(CACHE, "insert"),
        [
            ("match self.jobs.write().await.entry(job_id)", "match job_map.contains_key(&job_id)"),
            ("Entry::Vacant(e)", "false"),
            ("e.insert(jcb);", "job_map.insert(job_id, jcb);"),
            ("Entry::Occupied(_)", "true"),
            (
                "StorageServerError::Cache(CacheError::Internal(InternalError::JobAlreadyExists(job_id),))",
                "job_id",
            ),
        ],
    )
    insert_many = project(
        body(CACHE, "insert_many"),
        [
            ("let mut job_map = self.jobs.write().await;", ""),
            (
                "for jcb in jcbs {",
                """for i in 0..jcbs.len()
        invariant
            forall|id| #[trigger] old(job_map)@.contains_key(id) ==> job_map@.contains_pair(id, old(job_map)@[id]),
            forall|id| #[trigger] job_map@.contains_key(id) ==> old(job_map)@.contains_key(id)
                || exists|j: int| 0 <= j < i && (#[trigger] jcbs@[j]).id == id,
            forall|j: int| 0 <= j < i ==> job_map@.contains_pair((#[trigger] jcbs@[j]).id, jcbs@[j]),
        { let jcb = jcbs[i];""",
            ),
            ("match job_map.entry(jcb.id())", "match job_map.contains_key(&jcb.id())"),
            ("Entry::Vacant(entry)", "false"),
            ("entry.insert(jcb);", "job_map.insert(jcb.id(), jcb);"),
            ("Entry::Occupied(entry)", "true"),
            ("InternalError::JobAlreadyExists(*entry.key())", "jcb.id()"),
            ("drop(job_map);", ""),
        ],
    )
    remove_batch = project(
        body(CACHE, "remove_batch"),
        [
            ("let mut jobs = self.jobs.write().await;", ""),
            (
                "job_ids.iter().filter(|job_id| jobs.remove(job_id).is_some()).count()",
                """let mut count = 0usize;
        for i in 0..job_ids.len()
            invariant
                count <= i,
                forall|id| #[trigger] job_map@.contains_key(id) == (old(job_map)@.contains_key(id)
                    && !job_ids@.take(i as int).contains(id)),
                forall|id| job_map@.contains_key(id) ==> #[trigger] job_map@[id] == old(job_map)@[id],
        {
            if job_map.remove(&job_ids[i]).is_some() { count += 1; }
            assert(job_ids@.take(i+1) =~= job_ids@.take(i as int).push(job_ids@[i as int]));
        }
        assert(job_ids@.take(job_ids.len() as int) =~= job_ids@);
        count""",
            ),
        ],
    )
    expired_ids = project(
        body(STORAGE / "state/job_cache_gc.rs", "run_gc_cycle_at"),
        [
            (
                "while let Some(terminated_job) = self.terminated_jobs.front() {",
                """while terminated_jobs.len() != 0
        invariant
            retention > 0,
            expired_job_ids.len() + terminated_jobs.len() == old(terminated_jobs)@.len(),
            terminated_jobs@ == old(terminated_jobs)@.skip(expired_job_ids.len() as int),
            expired_prefix(old(terminated_jobs)@, expired_job_ids@, now, retention),
        ensures
            terminated_jobs@.len() != 0 ==> terminated_jobs@[0].enqueued_at + retention > now,
        decreases terminated_jobs.len(),
        { let terminated_job = &terminated_jobs[0];
          assert(*terminated_job == old(terminated_jobs)@[expired_job_ids.len() as int]);""",
            ),
            (
                "now.duration_since(terminated_job.enqueued_at)",
                "now.saturating_sub(terminated_job.enqueued_at)",
            ),
            ("self.terminated_job_retention", "retention"),
            (
                'tracing::info!(job_id = % terminated_job.job_id, "Terminated job expired, removing from cache.");',
                "",
            ),
            (
                "self.terminated_jobs.pop_front();",
                """terminated_jobs.pop_front();
            assert(terminated_jobs@ =~= old(terminated_jobs)@.skip(expired_job_ids.len() as int));""",
            ),
            ("return 0;", "return expired_job_ids;"),
            (
                "let num_expired_jobs = expired_job_ids.len(); self.job_cache.remove_batch(&expired_job_ids).await; num_expired_jobs",
                "expired_job_ids",
            ),
        ],
    )
    job_state = re.search(r"pub enum JobState \{[^}]+\}", JOB.read_text())[0]
    apply_tree_state = project(
        body(STORAGE / "cache/job.rs", "apply_tree_state"),
        [
            (
                """let jcb = &self.inner;
            let mut job = if let Some(job) = jcb.job_execution_state.try_write() { job } else {
                let _ = jcb.hooks.hit(HookPoint::TreeStateApplyLockContended, || { jcb.hook_context(None) }).await;
                jcb.job_execution_state.write().await
            };""",
                "",
            ),
            (
                "InternalError::CacheDbDivergence { job_id: jcb.id, expected: from, actual: job.state, }.into()",
                "()",
            ),
            ("job.task_graph.cancel_non_terminal().await;", ""),
            ("job.task_graph.clear_prepared_children().await;", ""),
            ("job.task_graph.finalize();", ""),
            ("drop(job);", ""),
        ],
    )
    apply_to_cache = project(
        body(ROUND, "apply_to_cache"),
        [
            (
                "self.jcb(job_id).apply_tree_state(from, to).await?;",
                "apply_tree_state(job, from, to)?;",
            ),
            ("self.structure.apply_state(job_id, to);", "let mut enqueued = false;"),
            ("self.jcbs.remove(&job_id);", ""),
            ("self.env.job_cache_gc_handle.enqueue_terminated_job(job_id);", "enqueued = true;"),
            ("Ok(())", "Ok(enqueued)"),
        ],
    )
    run_round = project(
        body(ROUND, "run_round"),
        [
            (
                """let Plan { updates, mut publications, num_active_children, outcomes, .. } = self.structure
               .plan_events(in_flight.iter().map(|pending| &pending.event))?;
            let mut round = PlannedRound::new(in_flight, outcomes)?;""",
                "",
            ),
            # The input order is arbitrary; sorting by depth only permutes a batch of distinct IDs.
            (
                "let mut transitions: Vec<Transition> = updates.iter().map(Transition::from).collect();",
                "let transitions = updates;",
            ),
            (
                "transitions.sort_by_key(|transition| Reverse(self.jcb(transition.job_id).depth()));",
                "",
            ),
            (
                "self.env.db.apply_tree_transition(TreeTransition { updates, child_insertions: self.child_insertions(&round), }).await",
                "write_result",
            ),
            (
                "Ok(child_ids) => child_ids",
                "Ok(()) => { *db = committed_state(updates, id, *db); committed = true; }",
            ),
            ("return round.fail_job_with_oversized_payload(error);", "return on_write_error;"),
            ("self.hit_hook(HookPoint::CommitterRoundAfterDbWrite, &transitions).await;", ""),
            (
                "for (job_id, new_num_active_children) in num_active_children { self.structure.apply_num_active_children(job_id, new_num_active_children)?; }",
                "",
            ),
            (
                "for transition in transitions {",
                """for i in 0..transitions.len()
            invariant
                applied == i, committed, write_result.is_ok(), transitions == updates,
                updates.len() > 0, !registered,
                forall|k: int| 0 <= k < updates.len() && #[trigger] updates@[k].job_id == id ==> *db == updates@[k].to,
                !updated(updates@, id, updates.len() as int) ==> *db == old(job).state,
                job.state == old(job).state || job.state == *db,
                updated(updates@, id, i as int) ==> job.state == *db,
            { let transition = transitions[i];""",
            ),
            (
                "self.apply_to_cache(transition).await?;",
                """assert(committed);
                if i == stop_at { return Err(()); }
                if transition.job_id == id {
                    assert(transition.to == *db);
                    apply_to_cache(job, transition)?;
                }
                assert(updated(updates@, id, i+1) ==> updated(updates@, id, i as int) || transition.job_id == id);
                applied += 1;""",
            ),
            ("round.has_child_registration()", "has_children"),
            (
                "let publications_of_registered_child_jobs = self.insert_registered_children_into_tree(&mut round, &child_ids).await?;",
                "assert(committed && applied == updates.len()); registration_result?; registered = true;",
            ),
            ("publications.extend(publications_of_registered_child_jobs);", ""),
            (
                "round.answer();",
                "assert(applied == updates.len() && (!committed || !has_children || registered)); let answered = true;",
            ),
            (
                "for publication in publications { self.publish(publication).await?; }",
                """assert(answered && applied == updates.len() && job.state == *db);
            assert(updates.len() == 0 || committed && (!has_children || registered)); publish_result?;""",
            ),
            ("#[cfg(any(test, debug_assertions))] self.assert_invariants().await;", ""),
        ],
    )
    query = body(STORAGE / "db/mariadb/job.rs", "get_recoverable_jobs")
    names = re.search(r"`state` IN\s*\\\s*\(([^)]+)\);", query)[1].split(",")
    bindings = dict(re.findall(r"(\w+) = JobState::(\w+)\.as_str\(\)", query))
    states = [bindings[re.fullmatch(r"'\{(\w+)\}'", name)[1]] for name in names]
    sections = {
        "recovery_filter": "matches!(state, " + " | ".join(f"JobState::{s}" for s in states) + ")",
        "insert": insert,
        "insert_many": insert_many,
        "remove_batch": remove_batch,
        "expired_ids": expired_ids,
        "job_state": "#[derive(Clone, Copy, Structural, PartialEq, Eq)]\n" + job_state,
        "is_terminal": body(JOB, "is_terminal"),
        "from_update": body(ROUND, "from"),
        "apply_tree_state": apply_tree_state,
        "apply_to_cache": apply_to_cache,
        "run_round": run_round,
    }
    template = (HERE / "cache.rs.in").read_text()
    output = re.sub(r"^// @(\w+)$", lambda m: sections.pop(m[1]), template, flags=re.M)
    if sections:
        raise ValueError(f"missing template markers for: {sorted(sections)}")
    return output
