# Standard C6-violating mutants of the production code, as exact text replacements.
# Each one breaks one C6 claim in a way production can reach. Used for two checks:
#   - applied to task.rs (or the file the PR verifies in its place), to see whether the proof notices
#     a change in the real code;
#   - re-implemented by hand in each hand-written model, to see whether the proof catches the bug at all.
MUTANTS = {
    "M1": {
        "claim": "one success per task",
        "what": "succeed_task_instance no longer checks the task state, so a second live instance can succeed an already-succeeded task",
        "old": """        if !self.instance_pool.remove(instance_id) {
            return Err(StaleStateError::InvalidTaskInstanceId.into());
        }
        if self.state.is_terminal() {
            return Err(StaleStateError::TaskAlreadyTerminated(self.state.clone()).into());
        }
        if self.state != TaskState::Running {
            return Err(InternalError::TaskNotRunning.into());
        }
        self.state = TaskState::Succeeded;""",
        "new": """        if !self.instance_pool.remove(instance_id) {
            return Err(StaleStateError::InvalidTaskInstanceId.into());
        }
        self.state = TaskState::Succeeded;""",
    },
    "M2": {
        "claim": "a terminal task accepts no new instance",
        "what": "ensure_registrable lets a terminal task register an instance, which moves it back to Running",
        "old": """        if self.state.is_terminal() {
            return Err(StaleStateError::TaskAlreadyTerminated(self.state.clone()).into());
        }
        if !matches!(self.state, TaskState::Ready | TaskState::Running) {""",
        "new": """        if !matches!(self.state, TaskState::Ready | TaskState::Running) && !self.state.is_terminal() {""",
    },
    "M3": {
        "claim": "an unknown instance is rejected",
        "what": "succeed_task_instance accepts an instance that is not in the pool",
        "old": """        if !self.instance_pool.remove(instance_id) {
            return Err(StaleStateError::InvalidTaskInstanceId.into());
        }
        if self.state.is_terminal() {
            return Err(StaleStateError::TaskAlreadyTerminated(self.state.clone()).into());
        }
        if self.state != TaskState::Running {
            return Err(InternalError::TaskNotRunning.into());
        }
        self.state = TaskState::Succeeded;""",
        "new": """        self.instance_pool.remove(instance_id);
        if self.state.is_terminal() {
            return Err(StaleStateError::TaskAlreadyTerminated(self.state.clone()).into());
        }
        if self.state != TaskState::Running {
            return Err(InternalError::TaskNotRunning.into());
        }
        self.state = TaskState::Succeeded;""",
    },
    "M4": {
        "claim": "terminal states are final",
        "what": "cancel_non_terminal also cancels a terminal task (Succeeded or Failed becomes Cancelled)",
        "old": """        if !self.state.is_terminal() {
            self.state = TaskState::Cancelled;
        }""",
        "new": """        self.state = TaskState::Cancelled;""",
    },
    "M5": {
        "claim": "allowed transitions (Pending must pass through Ready)",
        "what": "ensure_registrable accepts a Pending task, so registration moves Pending straight to Running",
        "old": """        if !matches!(self.state, TaskState::Ready | TaskState::Running) {""",
        "new": """        if !matches!(self.state, TaskState::Pending | TaskState::Ready | TaskState::Running) {""",
    },
    "M6": {
        "claim": "terminal states are final",
        "what": "force_remove_task_instance moves a terminal task with no live instances left back to Ready",
        "old": """        if existed && self.state == TaskState::Running && self.instance_pool.is_empty() {""",
        "new": """        if existed && self.instance_pool.is_empty() {""",
    },
    "W1": {
        "claim": "terminal states are final (async wrapper layer)",
        "what": "the regular task's async cancel wrapper writes Cancelled directly instead of calling the guarded base method",
        "old": """    pub async fn cancel_non_terminal(&self) {
        let mut tcb = self.inner.lock().await;
        tcb.base.cancel_non_terminal();
    }""",
        "new": """    pub async fn cancel_non_terminal(&self) {
        let mut tcb = self.inner.lock().await;
        tcb.base.state = TaskState::Cancelled;
    }""",
        "first_only": True,
    },
}
