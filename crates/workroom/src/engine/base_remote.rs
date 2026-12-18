//! Is the project's base behind its remote? When a task's worktree is made from the base branch, and when Update from
//! the base brings the base in, Workroom fetches the one remote branch the base follows (`origin/main` for `main`) and
//! counts the commits the base lacks. When there are some, the task says so in its conversation, so nobody spends an
//! evening on an old copy without knowing.
//!
//! - It only reads, but for the remote-tracking ref of that one branch, which the fetch writes (`worktree::
//!   fetch_upstream`): no branch of the person's is merged, reset or moved.
//! - It runs on a thread of its own, after the worktree is made, so a slow or unreachable remote never holds up a turn;
//!   the fetch ends after [`FETCH_TIMEOUT`]. A fetch that fails is a quiet record entry, not a note.
//! - A project whose base follows no remote branch and a quick chat do nothing, and nothing does with
//!   `base.check_remote` off.

use super::*;

/// How long the fetch may take before it is ended.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);

/// When the look is made: the words of the note differ.
#[derive(Clone, Copy)]
pub(super) enum Look {
    /// The task's worktree was just made from the base.
    Start,
    /// Update from the base just brought the base into the task's branch.
    Update,
}

/// The note a task gets when its project's `base` is `n` commits behind `branch` of `remote`.
fn behind_words(look: Look, base: &str, remote: &str, branch: &str, n: u64) -> String {
    let changes = if n == 1 {
        "1 change".to_string()
    } else {
        format!("{n} changes")
    };
    let head = format!(
        "This project's {base} is {changes} behind {remote}'s {branch} (fetched just now)."
    );
    match look {
        Look::Start => format!(
            "{head} The work starts from the older copy; update the project's {base} to start from the newest."
        ),
        Look::Update => format!(
            "{head} The update brought in the older copy; update the project's {base}, then update the task again for the newest."
        ),
    }
}

impl Engine {
    /// Look at the remote the base of the task's project follows, on a thread of its own (see the top of this file).
    pub(super) fn look_at_base_remote(&self, task_id: i64, session_id: i64, look: Look) {
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        let Ok(project) = self.row("projects", task["project_id"].as_i64().unwrap_or(0)) else {
            return;
        };
        if project["kind"] == chats::CHATS {
            return;
        }
        let dir = project["path"].as_str().unwrap_or("").to_string();
        let base = project["base_branch"].as_str().unwrap_or("").to_string();
        if dir.is_empty() || base.is_empty() {
            return;
        }
        let on = crate::settings::Settings::load()
            .map(|s| s.base_check_remote())
            .unwrap_or(true);
        if !on {
            return;
        }
        std::thread::spawn(move || me.base_remote_now(task_id, session_id, look, &dir, &base));
    }

    fn base_remote_now(&self, task_id: i64, session_id: i64, look: Look, dir: &str, base: &str) {
        let repo = Path::new(dir);
        let Some(up) = worktree::upstream_of(repo, base) else {
            return;
        };
        let upstream = up.short();
        if let Err(why) = worktree::fetch_upstream(repo, &up, FETCH_TIMEOUT) {
            // Quiet: offline, a sign-in that needs a question, a remote moved away. The work goes on as before.
            if let Err(e) = self.rec(
                "workroom",
                "task.base_fetch_failed",
                &subject(task_id),
                json!({"base": base, "upstream": upstream, "why": clip(&why, 500)}),
            ) {
                eprintln!("workroom: NOT RECORDED (task.base_fetch_failed): {e}");
            }
            return;
        }
        let behind = match worktree::behind_upstream(repo, base, &up) {
            Ok(n) if n > 0 => n,
            _ => return,
        };
        self.note(
            task_id,
            "workroom",
            "task.base_behind",
            json!({"base": base, "upstream": upstream, "behind": behind}),
        );
        self.emit(
            task_id,
            session_id,
            "note",
            json!({"text": behind_words(look, base, &up.remote, up.branch.strip_prefix("refs/heads/").unwrap_or(&up.branch), behind), "warn": true}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_names_the_branches_and_how_far_behind() {
        assert_eq!(
            behind_words(Look::Start, "main", "origin", "main", 753),
            "This project's main is 753 changes behind origin's main (fetched just now). The work starts from the \
             older copy; update the project's main to start from the newest."
        );
        assert!(behind_words(Look::Update, "dev", "up", "release/2", 1)
            .starts_with("This project's dev is 1 change behind up's release/2 (fetched just now). The update"));
    }
}
