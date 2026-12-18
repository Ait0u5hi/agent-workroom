//! What a merged task leaves on disk, taken away where nothing is lost by it.
//!
//! A merged task's work is in its project's base branch. Its worktree, with whatever build output the agent made in
//! it, and its branch are of no more use then, and a Workroom that runs for months would keep every one. So at the
//! merge, and once a day (from the start on) for tasks merged before:
//! - the worktree is removed, unless something in it is not committed (a file a person wrote there by hand, say, or
//!   one the ignore rules leave out of every commit, such as a `.env` copied in) or a merge is in progress in it:
//!   then it stays, and the task says why. Build output that a task's commits leave out (`worktree::BUILD_OUTPUT`:
//!   the `__pycache__` a test run wrote, say) is nobody's work and does not keep it, nor do the folders the project's
//!   check carries in (installed packages). The worktree is taken out of the repository at once and its folder
//!   moved aside (`worktree::worktree_set_aside`); its files, gigabytes of build output maybe, are deleted after, on
//!   a thread of their own, so nothing else waits for that (`delete_aside`);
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

/// What a worktree's folder is renamed to while its files are deleted (`delete_aside`): beside it, `.t12` then this
/// and a number. One left by a Workroom that stopped meanwhile is deleted at the next daily look.
const ASIDE: &str = ".removing-";

/// The name a worktree's folder is moved aside to, beside it.
fn aside_of(wt: &Path) -> PathBuf {
    let name = wt
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    wt.with_file_name(format!(".{name}{ASIDE}{nanos}"))
}

/// Delete a folder moved aside, on a thread of its own: no lock is held while its files go. A folder an agent left
/// without permission bits is taken too (`fence::remove`). What cannot be deleted stays until the next daily look.
fn delete_aside(aside: PathBuf) {
    std::thread::spawn(move || {
        test_slow::wait();
        let emptied = fence::sys::open_dir_readable(&aside)
            .map_err(|e| e.to_string())
            .and_then(|top| fence::remove::empty_dir(&top).map_err(|e| e.to_string()));
        if let Err(e) = emptied.and_then(|_| std::fs::remove_dir(&aside).map_err(|e| e.to_string()))
        {
            eprintln!(
                "workroom: {} could not be deleted ({e}); the next daily look tries again",
                aside.to_string_lossy()
            );
        }
    });
}

/// A flow check can make the deleting of a folder moved aside slow, to see that nothing waits for it:
/// `WORKROOM_TEST_SLOW_REMOVE` is the milliseconds it waits first. In debug builds only, as the schedules' test clock
/// is (`intake.rs`): a release build is compiled without it, and `make dist` refuses one that holds the name.
#[cfg(debug_assertions)]
mod test_slow {
    pub(super) fn wait() {
        if let Some(ms) = std::env::var("WORKROOM_TEST_SLOW_REMOVE")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
        {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
    }
}

#[cfg(not(debug_assertions))]
mod test_slow {
    pub(super) fn wait() {}
}

impl Engine {
    /// Take a task's worktree away: out of the repository at once, its files deleted after, with no lock held
    /// (`delete_aside`). Where it cannot be moved aside, it is removed as git removes it, here and now.
    pub(super) fn remove_worktree(&self, repo: &Path, wt: &Path) -> Result<(), String> {
        let aside = aside_of(wt);
        match worktree::worktree_set_aside(repo, wt, &aside) {
            Ok(()) => {
                delete_aside(aside);
                Ok(())
            }
            Err(_) => worktree::worktree_remove(repo, wt),
        }
    }

    /// The folders moved aside that are still there (Workroom stopped while they were deleted, or one could not
    /// be): deleted now, each on its own thread.
    fn delete_left_aside(&self) {
        let Ok(entries) = std::fs::read_dir(self.home.join("worktrees")) else {
            return;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.')
                && name.contains(ASIDE)
                && e.file_type().is_ok_and(|t| t.is_dir())
            {
                delete_aside(e.path());
            }
        }
    }
}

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
    /// Take away a merged task's worktree and branch where nothing is lost by it. The caller holds `starting`; only
    /// the moving aside happens under it, the deleting of the files after (`remove_worktree`).
    pub(super) fn tidy_merged(&self, task: &Value, repo: &Path, base: &str) -> Tidied {
        let mut t = Tidied::default();
        let worktree = task["worktree"].as_str().unwrap_or("");
        let branch = task["branch"].as_str().unwrap_or("");
        let wt = Path::new(worktree);
        if !worktree.is_empty() && wt.is_dir() && !worktree::is_worktree(wt) {
            // A folder a removal left half done: no worktree any more, and nothing in it a commit can hold.
            match self.remove_worktree(repo, wt) {
                Ok(()) => t.worktree_removed = true,
                Err(e) => t.kept = Some(format!("it could not be removed: {e}")),
            }
        } else if !worktree.is_empty() && wt.is_dir() {
            match worktree::uncommitted_work(wt) {
                Ok(0) if worktree::merge_head(wt).is_some() => {
                    t.kept = Some("a merge is in progress in it".to_string());
                }
                Ok(0) => match worktree::ignored_work(wt, &self.kept_out_by_workroom(task)) {
                    Ok(left) if !left.is_empty() => t.kept = Some(ignored_words(&left)),
                    Ok(_) => match self.remove_worktree(repo, wt) {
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

    /// The ignored folders that do not keep a merged task's worktree: those its check carries in, and the one
    /// files attached to messages are saved in (copies of what the person sent).
    fn kept_out_by_workroom(&self, task: &Value) -> Vec<String> {
        let mut folders = self.carried_folders(task);
        folders.push(composer::SAVED_DIR.join("/"));
        folders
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
        self.delete_left_aside();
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
