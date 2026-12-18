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
//! - The note carries a button, Update BASE ([`Engine::update_base`]): it fetches again and moves the base forward to
//!   the remote branch as a fast-forward (`worktree::fast_forward`: nothing of the person's is lost or rewritten),
//!   or, where the base has commits of its own the remote lacks, merges the remote branch into it with a merge commit
//!   (`worktree::bring_up_to_date`: its own commits stay as they are), then brings the task up to date from it when
//!   its work is at rest. With `base.check_remote = "update"` the fast-forward (never the merge) is done by itself
//!   before the task's worktree is made, and before Update from the base merges, instead of the look; where it cannot
//!   be done, the task says why, with the button.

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
    /// Update from the base found the task already had the project's local base.
    UpdateUpToDate,
}

/// The note a task gets when its project's `base` is `n` commits behind `branch` of `remote`.
fn behind_words(look: Look, base: &str, remote: &str, branch: &str, n: u64) -> String {
    let changes = changes(n);
    let head = format!(
        "This project's {base} is {changes} behind {remote}'s {branch} (fetched just now)."
    );
    match look {
        Look::Start => format!(
            "{head} The work starts from the older copy; Update {base} moves the project's {base} forward and updates this task too."
        ),
        Look::Update => format!(
            "{head} The update brought in the older copy; Update {base} moves the project's {base} forward and updates this task too."
        ),
        Look::UpdateUpToDate => format!(
            "{head} This task already matches this project's older {base}; Update {base} moves the project's {base} forward and updates this task too."
        ),
    }
}

impl Engine {
    /// Look at the remote the base of the task's project follows, on a thread of its own (see the top of this file).
    pub(super) fn look_at_base_remote(&self, task_id: i64, session_id: i64, look: Look) {
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        let Ok(task) = self.task(task_id) else {
            return;
        };
        let Ok(project) = self.row("projects", task.project_id) else {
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
        let project_id = task.project_id;
        std::thread::spawn(move || {
            me.base_remote_now(task_id, session_id, look, project_id, &dir, &base)
        });
    }

    fn base_remote_now(
        &self,
        task_id: i64,
        session_id: i64,
        look: Look,
        project_id: i64,
        dir: &str,
        base: &str,
    ) {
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
            json!({"text": behind_words(look, base, &up.remote, up.branch.strip_prefix("refs/heads/").unwrap_or(&up.branch), behind), "warn": true,
                "base_behind": {"project": project_id, "task": task_id, "base": base, "upstream": upstream, "behind": behind}}),
        );
    }

    /// With `base.check_remote = "update"`: bring the project's base up to date with its remote branch before a task's
    /// worktree is made (`look` Start) or Update from the base merges it (`look` Update), and say in the task what
    /// came of it. Called before the task's session may exist: the note is given back to be said once it does. `None`
    /// when the setting is not `update`, or the project has no base that follows a remote branch: then the look of
    /// [`Engine::look_at_base_remote`] is made as before.
    pub(super) fn base_up_first(&self, task_id: i64, project: &Value, look: Look) -> Option<Value> {
        let by_itself = crate::settings::Settings::load()
            .map(|s| s.base_updates_itself())
            .unwrap_or(false);
        if !by_itself || project["kind"] == chats::CHATS {
            return None;
        }
        let dir = project["path"].as_str().unwrap_or("");
        let base = project["base_branch"].as_str().unwrap_or("");
        if dir.is_empty() || base.is_empty() {
            return None;
        }
        let repo = Path::new(dir);
        let up = worktree::upstream_of(repo, base)?;
        let upstream = up.short();
        let project_id = project["id"].as_i64().unwrap_or(0);
        if let Err(why) = worktree::fetch_upstream(repo, &up, FETCH_TIMEOUT) {
            if let Err(e) = self.rec(
                "workroom",
                "task.base_fetch_failed",
                &subject(task_id),
                json!({"base": base, "upstream": upstream, "why": clip(&why, 500)}),
            ) {
                eprintln!("workroom: NOT RECORDED (task.base_fetch_failed): {e}");
            }
            // Quiet, as the look is: the work goes on from the base as it is.
            return Some(Value::Null);
        }
        let branch = up
            .branch
            .strip_prefix("refs/heads/")
            .unwrap_or(&up.branch)
            .to_string();
        Some(match worktree::fast_forward(repo, base, &up) {
            Ok(worktree::FastForward::UpToDate) => Value::Null,
            Ok(worktree::FastForward::Moved { from, to, count }) => {
                self.base_moved(
                    task_id, project_id, base, &upstream, &from, &to, count, "workroom",
                );
                json!({"text": format!(
                    "Brought the project's {base} up to date with {}'s {branch} first ({}; now at {}).",
                    up.remote, changes(count), &to[..to.len().min(10)]
                )})
            }
            // fast_forward never merges.
            Ok(worktree::FastForward::Merged { .. }) => Value::Null,
            Err(why) => {
                let behind = worktree::behind_upstream(repo, base, &up).unwrap_or(0);
                // By itself Workroom only moves the base forward. Commits of the base's own that the remote lacks
                // (work finished here and not yet pushed) are kept by a merge, which is the person's to ask for.
                let own =
                    worktree::commits_between(repo, &up.tracking, &format!("refs/heads/{base}"))
                        .unwrap_or(0);
                let how = if own > 0 {
                    format!(" Update {base} merges {upstream} into it and keeps its own commits.")
                } else {
                    String::new()
                };
                json!({"text": format!(
                    "{} It could not be brought up to date by itself: {why}.{how}",
                    behind_words(look, base, &up.remote, &branch, behind)
                ), "warn": true,
                    "base_behind": {"project": project_id, "task": task_id, "base": base, "upstream": upstream, "behind": behind}})
            }
        })
    }

    /// The base was moved forward: the record has it, by `actor` (the person's button, or Workroom by the setting).
    #[allow(clippy::too_many_arguments)]
    fn base_moved(
        &self,
        task_id: i64,
        project_id: i64,
        base: &str,
        upstream: &str,
        from: &str,
        to: &str,
        count: u64,
        actor: &str,
    ) {
        let subject = if task_id > 0 {
            subject(task_id)
        } else {
            format!("project/{project_id}")
        };
        if let Err(e) = self.rec(
            actor,
            "project.base_update",
            &subject,
            json!({"project": project_id, "base": base, "upstream": upstream, "from": from, "to": to, "commits": count}),
        ) {
            eprintln!("workroom: NOT RECORDED (project.base_update): {e}");
        }
    }

    /// The base had commits of its own, so the person's Update merged the remote branch into it: the record has it.
    #[allow(clippy::too_many_arguments)]
    fn base_merged(
        &self,
        task_id: i64,
        project_id: i64,
        base: &str,
        upstream: &str,
        from: &str,
        to: &str,
        count: u64,
        own: u64,
    ) {
        let subject = if task_id > 0 {
            subject(task_id)
        } else {
            format!("project/{project_id}")
        };
        if let Err(e) = self.rec(
            "person",
            "project.base_merge",
            &subject,
            json!({"project": project_id, "base": base, "upstream": upstream, "from": from, "to": to, "commits": count, "own": own}),
        ) {
            eprintln!("workroom: NOT RECORDED (project.base_merge): {e}");
        }
    }

    /// The person's Update BASE, from the note that a project's base is behind its remote branch: fetch that branch
    /// again and move the base forward to it, as a fast-forward where it can be one; where the base has commits of its
    /// own the remote lacks, the remote branch is merged into it instead, keeping them (`worktree::bring_up_to_date`).
    /// With `task` (the task whose note it was), that
    /// task is then brought up to date from the base too, when its work is at rest; else its conversation says how.
    pub fn update_base(self: &Arc<Self>, project_id: i64, body: &Value) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if project["kind"] == chats::CHATS {
            return Err(no(400, "quick chats have no base branch"));
        }
        let task_id = body["task"].as_i64().unwrap_or(0);
        if task_id > 0 && self.task(task_id)?.project_id != project_id {
            return Err(no(400, "that task is not in this project"));
        }
        let dir = project["path"].as_str().unwrap_or("");
        let base = project["base_branch"].as_str().unwrap_or("");
        let repo = Path::new(dir);
        let up = worktree::upstream_of(repo, base).ok_or_else(|| {
            no(409, format!("{base} follows no remote branch, so there is nothing to bring it up to date with"))
        })?;
        let upstream = up.short();
        worktree::fetch_upstream(repo, &up, FETCH_TIMEOUT).map_err(|why| {
            no(
                409,
                format!("{upstream} could not be fetched: {}", clip(&why, 400)),
            )
        })?;
        let branch = up
            .branch
            .strip_prefix("refs/heads/")
            .unwrap_or(&up.branch)
            .to_string();
        let moved = worktree::bring_up_to_date(repo, base, &up)
            .map_err(|why| no(409, format!("{base} was not moved: {why}")))?;
        let mut said = match &moved {
            worktree::FastForward::UpToDate => {
                format!(
                    "The project's {base} already has everything from {}'s {branch}.",
                    up.remote
                )
            }
            worktree::FastForward::Moved { from, to, count } => {
                self.base_moved(
                    task_id, project_id, base, &upstream, from, to, *count, "person",
                );
                format!(
                    "Brought the project's {base} up to date with {}'s {branch}: {}, now at {}.",
                    up.remote,
                    changes(*count),
                    &to[..to.len().min(10)]
                )
            }
            worktree::FastForward::Merged {
                from,
                to,
                count,
                own,
            } => {
                self.base_merged(task_id, project_id, base, &upstream, from, to, *count, *own);
                format!(
                    "Merged {}'s {branch} into the project's {base}, which keeps its {}: {} came in, now at {}.",
                    up.remote,
                    worktree::own_commits(*own),
                    changes(*count),
                    &to[..to.len().min(10)]
                )
            }
        };
        if task_id > 0 {
            let task = self.task(task_id)?;
            let made = !task.worktree.is_empty() && Path::new(&task.worktree).is_dir();
            let at_rest =
                task.state == TaskState::Idle && matches!(self.running_session(task_id), Ok(None));
            let closed = TaskState::parse(&task.state).is_some_and(TaskState::closed);
            if made && at_rest {
                match self.update(task_id) {
                    Ok(_) => said.push_str(&format!(" The task was updated from {base} too.")),
                    Err(e) => {
                        said.push_str(&format!(" The task was not updated from it: {}.", e.text))
                    }
                }
            } else if made && !closed {
                // Its turn runs: the task is updated when it ends, before anything else goes to it.
                match self.update_after_turn(task_id, "person") {
                    Ok(_) => said.push_str(&format!(" The task is updated from {base} when its turn ends, before anything else goes to it.")),
                    Err(e) => said.push_str(&format!(" The task still has the older copy ({}): use Update from {base} once its turn has ended.", e.text)),
                }
            }
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": said, "base_updated": true}),
            );
        }
        Ok(
            json!({"ok": true, "said": said, "moved": !matches!(moved, worktree::FastForward::UpToDate),
                "merged": matches!(moved, worktree::FastForward::Merged { .. })}),
        )
    }
}

/// "1 change", "218 changes".
fn changes(n: u64) -> String {
    if n == 1 {
        "1 change".to_string()
    } else {
        format!("{n} changes")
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
             older copy; Update main moves the project's main forward and updates this task too."
        );
        assert_eq!(
            behind_words(Look::Update, "dev", "up", "release/2", 1),
            "This project's dev is 1 change behind up's release/2 (fetched just now). The update brought in the \
             older copy; Update dev moves the project's dev forward and updates this task too."
        );
        assert_eq!(
            behind_words(Look::UpdateUpToDate, "main", "origin", "main", 9),
            "This project's main is 9 changes behind origin's main (fetched just now). This task already matches \
             this project's older main; Update main moves the project's main forward and updates this task too."
        );
    }
}
