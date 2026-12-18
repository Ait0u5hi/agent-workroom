//! Update from the base while a turn runs. The person need not wait for the agent, stop it, or start a new task to
//! bring a task up to date: asked for while its turn runs, the update waits for that turn to end and happens then,
//! before a message the person wrote meanwhile goes, so the next turn starts from the updated files.
//!
//! - What waits is kept on the task (`tasks.update_after`, the actor who asked), so it survives a restart of
//!   Workroom: its first look after starting (`actions::status`) makes it.
//! - It is made where a waiting message would go (`send_queued`): when the task is at rest and no workflow acts on it,
//!   however the turn ended (done, failed, stopped). A task that ends (finished or discarded) meanwhile drops it.
//! - Asked for again, it is not asked twice; Update from the base asked for at rest makes it at once.

use super::*;

impl Engine {
    /// Keep an update from the base for when the running turn ends. Gives whether it was not kept already.
    pub(super) fn update_after_turn(&self, task_id: i64, by: &str) -> R<bool> {
        let kept = self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET update_after = ?1 WHERE id = ?2 AND update_after = ''",
                params![by, task_id],
            )
        })?;
        if kept > 0 {
            self.rec(by, "task.update_waits", &subject(task_id), json!({}))
                .map_err(|e| no(500, e))?;
        }
        Ok(kept > 0)
    }

    /// Update from the base, asked for while a turn runs: kept for its end, and the conversation says so.
    pub(super) fn update_when_turn_ends(&self, task_id: i64, task: &Value, by: &str) -> R<Value> {
        if task["worktree"].as_str().unwrap_or("").is_empty() {
            return Err(no(409, "this task has no work copy yet to update"));
        }
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let base = project["base_branch"].as_str().unwrap_or("");
        if self.update_after_turn(task_id, by)? {
            self.emit(task_id, 0, "note", json!({
                "text": format!("Update from {base} waits for this turn to end: the agent finishes on the files it has, then {base} is merged in before anything else goes to it."),
                "update_waits": true,
            }));
        }
        self.task_view(task_id)
    }

    /// Update from the base was made, or is no longer to be made.
    pub(super) fn update_waits_no_more(&self, task_id: i64) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET update_after = '' WHERE id = ?1",
                params![task_id],
            )
        });
    }

    /// Make the update from the base that waited for a turn's end, when the task is at rest now. Called where a
    /// waiting message would go, before it goes.
    pub(super) fn update_waiting(self: &Arc<Self>, task_id: i64) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if task["update_after"].as_str().unwrap_or("").is_empty() {
            return;
        }
        let state = task["state"].as_str().unwrap_or("");
        if TaskState::parse(state).is_some_and(TaskState::closed) {
            self.update_waits_no_more(task_id);
            return;
        }
        if state != TaskState::Idle
            || !matches!(self.running_session(task_id), Ok(None))
            || self.not_while_flowing(task_id).is_err()
        {
            return;
        }
        self.update_waits_no_more(task_id);
        if let Err(e) = self.update(task_id) {
            self.emit(task_id, 0, "note", json!({
                "text": format!("The update that waited for the turn to end was not made: {}. Use Update again when the task is ready.", e.text),
                "warn": true,
            }));
        }
    }
}
