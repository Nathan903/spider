//! State of one task while its control block exists. Each operation holds that task's lock.

use vstd::prelude::*;

verus! {

pub enum Phase {
    Pending,
    Ready,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

pub open spec fn terminal(p: Phase) -> bool {
    matches!(p, Phase::Succeeded | Phase::Failed | Phase::Cancelled)
}

pub ghost struct Task {
    pub phase: Phase,
    pub live: Set<u64>,
    pub limit: nat,
    pub retries: nat,
    pub parents: nat,
}

pub enum Op { Register(u64), Admit(u64), Succeed(u64), Fail(u64), Remove(u64), Cancel, ParentDone }

pub enum Reply { Ok, Unknown, Terminal, OtherError }

/// # Returns
/// The state after construction. Roots and termination tasks start with no unfinished parents.
pub open spec fn initial(parents: nat, limit: nat, retries: nat) -> Task {
    Task {
        phase: if parents == 0 { Phase::Ready } else { Phase::Pending },
        live: Set::empty(), limit: if limit == 0 { 1 } else { limit }, retries, parents,
    }
}

/// # Returns
/// The new task and the result of the lock-local operation. `Ok` for `Succeed` counts the
/// assignment to `Succeeded`, even if output publication later fails.
pub open spec fn step(t: Task, op: Op) -> (Task, Reply) {
    match op {
        Op::Register(id) => {
            if terminal(t.phase) { (t, Reply::Terminal) }
            else if t.phase == Phase::Pending || t.live.len() >= t.limit { (t, Reply::OtherError) }
            else { (Task { live: t.live.insert(id), phase: Phase::Running, ..t }, Reply::Ok) }
        },
        Op::Admit(id) | Op::Succeed(id) | Op::Fail(id) => {
            let removed = Task { live: t.live.remove(id), ..t };
            if !t.live.contains(id) { (t, Reply::Unknown) }
            else if terminal(t.phase) { (removed, Reply::Terminal) }
            else if t.phase != Phase::Running {
                (if op is Admit { t } else { removed }, Reply::OtherError)
            } else if op is Admit { (t, Reply::Ok) }
            else if op is Succeed { (Task { phase: Phase::Succeeded, ..removed }, Reply::Ok) }
            else if t.retries == 0 { (Task { phase: Phase::Failed, ..removed }, Reply::Ok) }
            else {
                (Task {
                    phase: if removed.live.len() == 0 { Phase::Ready } else { Phase::Running },
                    retries: (t.retries - 1) as nat, ..removed
                }, Reply::Ok)
            }
        },
        Op::Remove(id) => {
            if !t.live.contains(id) { (t, Reply::Unknown) }
            else {
                let live = t.live.remove(id);
                let phase = if t.phase == Phase::Running && live.len() == 0 {
                    Phase::Ready
                } else { t.phase };
                (Task { live, phase, ..t }, Reply::Ok)
            }
        },
        Op::Cancel => {
            (if terminal(t.phase) { t } else { Task { phase: Phase::Cancelled, ..t } }, Reply::Ok)
        },
        Op::ParentDone => {
            if t.parents == 0 { (t, Reply::OtherError) }
            else {
                let child = Task { parents: (t.parents - 1) as nat, ..t };
                if child.parents != 0 { (child, Reply::Ok) }
                else if terminal(t.phase) { (child, Reply::OtherError) }
                else { (Task { phase: Phase::Ready, ..child }, Reply::Ok) }
            }
        },
    }
}

} // verus!
