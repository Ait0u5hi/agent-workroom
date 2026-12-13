//! Starting Workroom again from the page, so that saved settings are used without going to the terminal.
//!
//! A restart is the same program started again in the same process (`exec`), with the same command line and the same
//! environment: what a person would get from Ctrl+C and `workroom start` in the terminal it runs in. It is refused
//! while an agent or a check is at work, because the restart would end it; a person waits for it or stops it first.
//! Idle sessions' sandboxes are ended first, as a stop would end them, and their work is already on the task's branch.

use super::*;

impl Engine {
    /// What stops a restart now, in words, or None. Turns that run or start, and checks that run, are work a restart
    /// would end.
    pub fn restart_blocked(&self) -> R<Option<String>> {
        let busy = self.db(|c| {
            db::rows(
                c,
                "SELECT DISTINCT s.task_id FROM turns t JOIN sessions s ON s.id = t.session_id WHERE t.state = 'running' \
                 ORDER BY s.task_id",
                [],
            )
        })?;
        let tasks: Vec<String> = busy
            .iter()
            .map(|r| format!("T{}", r["task_id"].as_i64().unwrap_or(0)))
            .collect();
        if !tasks.is_empty() {
            return Ok(Some(format!(
                "an agent is working in {}. Restart when it is done, or stop it first",
                tasks.join(", ")
            )));
        }
        let checks: Vec<String> = lock(&self.checking)
            .keys()
            .map(|id| format!("T{id}"))
            .collect();
        if !checks.is_empty() {
            return Ok(Some(format!(
                "a check is running in {}. Restart when it is done",
                checks.join(", ")
            )));
        }
        Ok(None)
    }

    /// Write the restart to the record and end every sandbox, under the lock a turn starts under, which is then never
    /// let go: no turn starts between this and the new start. Gives the lock's guard to the caller, which replaces
    /// the process while holding it. Refused when work started meanwhile.
    pub fn prepare_restart(&self, why: &str) -> R<MutexGuard<'_, ()>> {
        let guard = lock(&self.starting);
        if let Some(busy) = self.restart_blocked()? {
            return Err(no(409, format!("Not restarted: {busy}.")));
        }
        self.rec(
            "person",
            "workroom.restart",
            "workroom",
            json!({"via": "page", "why": why}),
        )
        .map_err(|e| {
            no(
                500,
                format!("Not restarted: the record could not be written ({e})"),
            )
        })?;
        let sessions: Vec<i64> = lock(&self.live).keys().copied().collect();
        let pending = self
            .db(|c| db::rows(c, "SELECT id, work_pending FROM sessions", []))
            .unwrap_or_default();
        for sid in sessions {
            let kept = pending
                .iter()
                .any(|s| s["id"].as_i64() == Some(sid) && s["work_pending"] != "");
            self.drop_live(sid, !kept);
        }
        Ok(guard)
    }
}
