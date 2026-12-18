//! The merge into the project, and the base brought into a task's branch.

use super::*;

/// The person's own name and e-mail for git, read with their normal settings (the one call here that reads them:
/// `git config --get` runs nothing). A merge the person asks for carries their name. Falls back to this
/// program's.
pub(super) fn person_identity(repo: &Path) -> (String, String) {
    let get = |key: &str| {
        let mut c = Command::new(GIT);
        c.arg("-C")
            .arg(repo)
            .args(["config", "--get", key])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        for name in ["HOME", "XDG_CONFIG_HOME"] {
            if let Some(v) = std::env::var_os(name) {
                c.env(name, v);
            }
        }
        c.output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty() && !s.contains(['\n', '<', '>']))
    };
    (
        get("user.name").unwrap_or_else(|| NAME.to_string()),
        get("user.email").unwrap_or_else(|| EMAIL.to_string()),
    )
}

/// How bringing the base branch into a task's branch ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Updated {
    UpToDate,
    /// Merged cleanly: the new commit.
    Merged(String),
    /// The merge is left in progress in the worktree, with both sides marked in these files.
    Conflicts(Vec<String>),
}

/// Merge the base branch into the task's branch, in the task's worktree. A conflict is left in place for the
/// author to resolve; the next commit there concludes the merge.
pub fn merge_base_in(worktree: &Path, base: &str, message: &str) -> Result<Updated, String> {
    if let Some(what) = in_progress(worktree) {
        return Err(format!("the task's worktree has {what} in progress"));
    }
    let before = head(worktree)?;
    let (code, out, err) = run(
        worktree,
        &[
            "-c",
            &format!("user.name={NAME}"),
            "-c",
            &format!("user.email={EMAIL}"),
            "merge",
            "--no-ff",
            "--no-edit",
            "-m",
            message,
            &format!("refs/heads/{base}"),
        ],
    )?;
    if code == 0 {
        let after = head(worktree)?;
        return Ok(if after == before {
            Updated::UpToDate
        } else {
            Updated::Merged(after)
        });
    }
    let files = unmerged(worktree)?;
    if merge_head(worktree).is_some() && !files.is_empty() {
        return Ok(Updated::Conflicts(files));
    }
    if merge_head(worktree).is_some() {
        let _ = run(worktree, &["merge", "--abort"]);
    }
    let said = if err.trim().is_empty() { out } else { err };
    Err(format!("git merge failed: {}", said.trim()))
}

/// Start a finished task's branch again from the tip of the base branch, for more work after its merge. A branch the
/// base already holds (the usual case: it was merged) moves forward to the base's tip with no commit of its own; one
/// the base does not hold (the base was rewritten, say) gets the base merged in, as [`merge_base_in`] does.
pub fn restart_from_base(worktree: &Path, base: &str, message: &str) -> Result<Updated, String> {
    if let Some(what) = in_progress(worktree) {
        return Err(format!("the task's worktree has {what} in progress"));
    }
    let tip = format!("refs/heads/{base}");
    let held = run(worktree, &["merge-base", "--is-ancestor", "HEAD", &tip])?.0 == 0;
    if !held {
        return merge_base_in(worktree, base, message);
    }
    let before = head(worktree)?;
    git(worktree, &["merge", "--ff-only", "--no-edit", &tip])?;
    let after = head(worktree)?;
    Ok(if after == before {
        Updated::UpToDate
    } else {
        Updated::Merged(after)
    })
}

/// Make a task's worktree again where it was removed (the task was discarded), on the branch it had, with the work
/// that branch holds. A branch that is gone is made again from the base branch. Returns the commit it is at.
pub fn worktree_readd(
    repo: &Path,
    worktree: &Path,
    branch: &str,
    base: &str,
) -> Result<String, String> {
    // A worktree whose folder was removed by hand is still listed until it is pruned, and blocks its branch. Only
    // those beside this one are forgotten (`prune_under`): the others of the repository are the person's.
    if let Some(beside) = worktree.parent() {
        prune_under(repo, beside);
    }
    if !branch_exists(repo, branch) {
        worktree_add(repo, worktree, branch, base)?;
        return head(worktree);
    }
    let wt = worktree.to_string_lossy();
    git(repo, &["worktree", "add", &wt, branch])?;
    head(worktree)
}

/// A path as it is typed after a command in a shell: as it is when it needs no quoting, else in single quotes. Put
/// it after `--` in a git command, or a path that starts with `-` is read as an option.
pub fn shell_word(path: &str) -> String {
    if !path.is_empty()
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-/+=:@,".contains(&b))
    {
        path.to_string()
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

/// A list of paths in words, the first few of them, and how many more.
fn some_paths(paths: &[String]) -> String {
    const SHOWN: usize = 8;
    let mut words: Vec<String> = paths.iter().take(SHOWN).cloned().collect();
    if paths.len() > SHOWN {
        words.push(format!("{} more", paths.len() - SHOWN));
    }
    match words.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Why a merge of `commit` into what `repo` has checked out would walk over work of the person's that is in no
/// commit: the files the merge would write that are changed there (or new there, not ignored), in words that say
/// what to do. None when nothing is in the way.
fn in_the_way(repo: &Path, commit: &str, again: &str) -> Result<Option<String>, String> {
    // What the incoming side changed since it left the base: what the merge writes.
    let writes = changed_since(repo, &format!("HEAD...{commit}"))?;
    if writes.is_empty() {
        return Ok(None);
    }
    let changed = changed_since(repo, "HEAD")?;
    let new = untracked_files(repo)?;
    let changed: Vec<String> = changed.into_iter().filter(|f| writes.contains(f)).collect();
    let new: Vec<String> = new.into_iter().filter(|f| writes.contains(f)).collect();
    if changed.is_empty() && new.is_empty() {
        return Ok(None);
    }
    let mut words = vec![
        "Not merged: the project folder has changes that are in no commit, to files this merge would change"
            .to_string(),
    ];
    if !changed.is_empty() {
        let quoted: Vec<String> = changed.iter().map(|f| shell_word(f)).collect();
        words.push(format!(
            "Changed there: {}. Put them back as they were committed with `git restore --staged --worktree -- {}` in the project folder, or commit them",
            some_paths(&changed),
            quoted.join(" ")
        ));
    }
    if !new.is_empty() {
        words.push(format!(
            "New there, not committed: {}. Move them out of the project folder, or commit them",
            some_paths(&new)
        ));
    }
    words.push(format!("Then {again}. Nothing was changed"));
    Ok(Some(words.join(". ")))
}

/// Merge a task's commit into the base branch, in the project's own folder, with a merge commit. The base branch must
/// be the one checked out there. `commit` is the full hash of what the person read: work that
/// reached the task's branch after it does not come along. A merge that does not go through is taken back.
pub fn merge(repo: &Path, base: &str, commit: &str, message: &str) -> Result<String, String> {
    merge_in(
        repo,
        base,
        commit,
        message,
        "the task's branch",
        "finish again",
    )
}

/// [`merge`], with the words for what comes in (`theirs`, "the task's branch") and for what to do once the way is
/// clear (`again`, "finish again").
pub(crate) fn merge_in(
    repo: &Path,
    base: &str,
    commit: &str,
    message: &str,
    theirs: &str,
    again: &str,
) -> Result<String, String> {
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{commit:?} is not the full hash of a commit"));
    }
    let current = one_line(repo, &["symbolic-ref", "--short", "-q", "HEAD"]).unwrap_or_default();
    if current != base {
        return Err(format!(
            "the project folder has {} checked out, not the base branch {base}; check out {base} there and {again}",
            if current.is_empty() { "no branch" } else { &current }
        ));
    }
    // The project folder is the person's. Whatever they have under way there is not this program's to end.
    if let Some(what) = in_progress(repo) {
        return Err(format!(
            "the project folder has {what} of its own in progress; finish or abort it there, then {again}. Nothing was changed"
        ));
    }
    // So are the edits there that are in no commit. Git would refuse the merge over them in words of its own; the
    // person is told which files, and how to go on, before anything is tried.
    if let Some(why) = in_the_way(repo, commit, again)? {
        return Err(why);
    }
    let (name, email) = person_identity(repo);
    let result = git(
        repo,
        &[
            "-c",
            &format!("user.name={name}"),
            "-c",
            &format!("user.email={email}"),
            "merge",
            "--no-ff",
            "--no-edit",
            "-m",
            message,
            commit,
        ],
    );
    match result {
        Ok(_) => one_line(repo, &["rev-parse", "HEAD"]),
        Err(why) => {
            // No merge was in progress before this call, so one that is in progress now is this call's own.
            let files = unmerged(repo).unwrap_or_default();
            if merge_head(repo).is_some() {
                let _ = run(repo, &["merge", "--abort"]);
            }
            if files.is_empty() {
                Err(format!(
                    "the merge did not go through and was taken back: {why}"
                ))
            } else {
                Err(format!(
                    "{theirs} conflicts with {base} in: {}. The merge was taken back; nothing changed in the project folder",
                    files.join(", ")
                ))
            }
        }
    }
}
