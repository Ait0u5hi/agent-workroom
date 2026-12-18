//! What a merged task leaves on disk, taken away where nothing is lost by it.
//!
//! A merged task's work is in its project's base branch. Its worktree, with whatever build output the agent made in
//! it, and its branch are of no more use then, and a Workroom that runs for months would keep every one. So at the
//! merge, and once a day (from the start on) for tasks merged before:
//! - the worktree is removed, unless something in it is not committed (a file a person wrote there by hand, say, or
//!   one the ignore rules leave out of every commit, such as a `.env` copied in) or a merge is in progress in it:
//!   then it stays, and the task says why. Build output that a task's commits leave out (`worktree::BUILD_OUTPUT`:
//!   the `__pycache__` a test run wrote, say) is nobody's work and does not keep it, nor do the folders the project's
//!   check carries in (installed packages);
//! - the task's branch is deleted, but only when the base branch holds its last commit and no worktree has it
//!   checked out.
//!
//! A message to the task makes both again from the base branch (`reopen`), as for a discarded task. The diff of a
//! merged task is read in the project folder, between the commits the task kept. A discarded task keeps its branch:
//! its work is nowhere else.
//!
//! The same daily look forgets the lines that went to and came from an agent's program (`frames`) once they are
//! older than `FRAMES_KEEP_SECS`. Nothing in Workroom reads them back: they are kept to look into a turn by hand.
//! What a turn said is in its events, which stay.

use std::collections::BTreeSet;

use super::*;

/// How often merged tasks are looked at again, after the look at start.
pub const TIDY_EVERY_SECS: i64 = 24 * 3600;

/// How long the lines of an agent's program are kept: 30 days, what Claude Code keeps its own conversation files for
/// unless told otherwise.
pub const FRAMES_KEEP_SECS: i64 = 30 * 24 * 3600;
/// How many of the oldest lines are looked at in one step, so the database is not held for long.
const FRAMES_BATCH: i64 = 5000;

/// What was taken away for one merged task.
#[derive(Default)]
pub(super) struct Tidied {
    pub worktree_removed: bool,
    pub branch_removed: bool,
    /// Why the worktree stays, when it does.
    pub kept: Option<String>,
}

/// Why a worktree stays that holds files the ignore rules leave out: the first few of them.
fn ignored_words(paths: &[String]) -> String {
    const SHOWN: usize = 3;
    let list = paths
        .iter()
        .take(SHOWN)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let more = match paths.len().saturating_sub(SHOWN) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    format!(
        "{list}{more} in it {} left out of every commit by the ignore rules; move {} out, and the next daily look removes it",
        if paths.len() == 1 { "is" } else { "are" },
        if paths.len() == 1 { "it" } else { "them" },
    )
}

impl Tidied {
    /// The words for the task's conversation.
    pub(super) fn words(&self, branch: &str, base: &str) -> String {
        let mut s = String::new();
        if self.worktree_removed {
            s.push_str(" Its worktree is removed");
            if self.branch_removed {
                s.push_str(&format!(
                    " and the branch {branch} is deleted ({base} holds it)"
                ));
            }
            s.push_str("; a message to this task makes them again from the base branch.");
        } else if let Some(why) = &self.kept {
            s.push_str(&format!(" Its worktree stays: {why}."));
        }
        s
    }
}

impl Engine {
    /// Take away a merged task's worktree and branch where nothing is lost by it. The caller holds `starting`.
    pub(super) fn tidy_merged(&self, task: &Value, repo: &Path, base: &str) -> Tidied {
        let mut t = Tidied::default();
        let worktree = task["worktree"].as_str().unwrap_or("");
        let branch = task["branch"].as_str().unwrap_or("");
        let wt = Path::new(worktree);
        if !worktree.is_empty() && wt.is_dir() {
            match worktree::uncommitted_work(wt) {
                Ok(0) if worktree::merge_head(wt).is_some() => {
                    t.kept = Some("a merge is in progress in it".to_string());
                }
                Ok(0) => match worktree::ignored_work(wt, &self.carried_folders(task)) {
                    Ok(left) if !left.is_empty() => t.kept = Some(ignored_words(&left)),
                    Ok(_) => match worktree::worktree_remove(repo, wt) {
                        Ok(()) => t.worktree_removed = true,
                        Err(e) => t.kept = Some(format!("it could not be removed: {e}")),
                    },
                    Err(e) => t.kept = Some(format!("what is in it could not be read: {e}")),
                },
                Ok(1) => t.kept = Some("a file in it is not committed".to_string()),
                Ok(n) => t.kept = Some(format!("{n} files in it are not committed")),
                Err(e) => t.kept = Some(format!("what is in it could not be read: {e}")),
            }
        }
        if t.kept.is_none() && !branch.is_empty() {
            // A task merged before its last commit was kept (`head_sha`) shows its change from the branch: the commit
            // is kept now, so the change is still shown once the branch is gone.
            if task["head_sha"].as_str().unwrap_or("").is_empty() {
                if let Ok(tip) = worktree::head_of(repo, branch) {
                    let id = task["id"].as_i64().unwrap_or(0);
                    let _ = self.db(|c| {
                        db::exec(
                            c,
                            "UPDATE tasks SET head_sha = ?1 WHERE id = ?2 AND head_sha = ''",
                            params![tip, id],
                        )
                    });
                }
            }
            t.branch_removed = worktree::remove_branch_if_held(repo, branch, base).unwrap_or(false);
        }
        t
    }

    /// The folders the task's project's check carries in from the worktree (installed packages): what the check
    /// needs, made again by an install, so they do not keep a worktree.
    fn carried_folders(&self, task: &Value) -> Vec<String> {
        self.row("projects", task["project_id"].as_i64().unwrap_or(0))
            .ok()
            .and_then(|p| check::carry_paths(p["check_carry"].as_str().unwrap_or("")).ok())
            .unwrap_or_default()
    }

    /// Once a day, and at the first look after a start: the merged tasks whose worktree or branch is still there
    /// (merged by an earlier version, or kept at the merge for something not committed that is gone since).
    pub(super) fn tidy_tick(&self, now: i64) {
        {
            let mut last = lock(&self.tidied);
            if *last != 0 && now - *last < TIDY_EVERY_SECS {
                return;
            }
            *last = now;
        }
        let frames = self.forget_old_frames(now);
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT t.id, p.path, p.base_branch FROM tasks t JOIN projects p ON p.id = t.project_id \
                     WHERE t.state = 'merged' ORDER BY t.id",
                    [],
                )
            })
            .unwrap_or_default();
        let mut done = Vec::new();
        let mut repos = BTreeSet::new();
        for r in rows {
            let task_id = r["id"].as_i64().unwrap_or(0);
            let repo = PathBuf::from(r["path"].as_str().unwrap_or(""));
            let base = r["base_branch"].as_str().unwrap_or("");
            if !repo.is_dir() {
                continue;
            }
            repos.insert(repo.clone());
            let _one_at_a_time = lock(&self.starting);
            // Looked at again under the lock: a message may have reopened it meanwhile.
            let Ok(task) = self.row("tasks", task_id) else {
                continue;
            };
            let worktree = task["worktree"].as_str().unwrap_or("");
            let branch = task["branch"].as_str().unwrap_or("");
            if task["state"] != TaskState::Merged
                || !matches!(self.running_session(task_id), Ok(None))
                || ((worktree.is_empty() || !Path::new(worktree).is_dir())
                    && (branch.is_empty() || !worktree::branch_exists(&repo, branch)))
            {
                continue;
            }
            self.drop_task_lives(task_id);
            self.drop_task_copies(task_id);
            let t = self.tidy_merged(&task, &repo, base);
            if t.worktree_removed || t.branch_removed {
                done.push(json!({"task": task_id, "worktree_removed": t.worktree_removed, "branch_removed": t.branch_removed}));
                let text = t.words(branch, base);
                self.emit(task_id, 0, "note", json!({"text": text.trim()}));
            }
        }
        // Only the worktrees in Workroom's own folder whose folder is gone: the person's others stay listed.
        let ours = self.home.join("worktrees");
        for repo in &repos {
            worktree::prune_under(repo, &ours);
        }
        if !done.is_empty() || frames > 0 {
            let _ = self.rec(
                "workroom",
                "workroom.tidy",
                "workroom",
                json!({"tasks": done, "frames_removed": frames}),
            );
        }
    }

    /// Forget the lines of agents' programs older than `FRAMES_KEEP_SECS`, oldest first, a batch at a time; they
    /// are in the order they were written, so it stops at the first batch that is not all old. Says how many went.
    fn forget_old_frames(&self, now: i64) -> usize {
        let before = now - FRAMES_KEEP_SECS;
        let mut gone = 0;
        loop {
            let n = self
                .db(|c| {
                    db::exec(
                        c,
                        "DELETE FROM frames WHERE id IN (SELECT id FROM frames ORDER BY id LIMIT ?2) AND ts < ?1",
                        params![before, FRAMES_BATCH],
                    )
                })
                .unwrap_or(0);
            gone += n;
            if (n as i64) < FRAMES_BATCH {
                return gone;
            }
        }
    }
}
