//! The read-only view of a task's repository that its sandboxes are shown (`worktree::view`): where it is kept, and
//! bringing it to the commit a work copy holds. The agent's sandbox gets it as `GIT_DIR` (`session.rs`); a check's
//! sandbox gets a `.git` file that names it (`check.rs`), so a test that makes a repository of its own is not sent to
//! it.

use super::*;

impl Engine {
    /// Where a session's view is kept, and the repository's object folder it reads from; None for a quick chat (its
    /// repository holds every other chat) and for a worktree whose objects cannot be found.
    pub(super) fn git_view_place(&self, task_id: i64, sid: i64) -> Option<(PathBuf, PathBuf)> {
        if self.is_chat(task_id) {
            return None;
        }
        let task = self.row("tasks", task_id).ok()?;
        let wt = Path::new(task["worktree"].as_str().filter(|w| !w.is_empty())?);
        let objects = worktree::objects_of(wt).ok()?;
        Some((self.home.join("git-views").join(format!("s{sid}")), objects))
    }

    /// Bring the session's view to `head`, the commit its work copy holds, before a turn. A view that cannot be made
    /// leaves git in the sandbox without a repository, which the turn's agent is told by git itself; the record says
    /// why.
    pub(super) fn git_view_to(&self, sid: i64, task: &Value, live: &Live, head: &str) {
        let task_id = task["id"].as_i64().unwrap_or(0);
        if head.is_empty() {
            return;
        }
        let Some((dir, _)) = self.git_view_place(task_id, sid) else {
            return;
        };
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let work = lock(&live.fence).work_copy().to_path_buf();
        let branch = task["branch"].as_str().unwrap_or("");
        if let Err(why) = worktree::view(&dir, wt, &work, branch, head) {
            self.note(
                task_id,
                "workroom",
                "session.git_view",
                json!({"session": sid, "made": false, "why": clip(&why, 600)}),
            );
        }
    }
}
