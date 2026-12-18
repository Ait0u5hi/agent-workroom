//! A task's worktree and branch: added, checked, set aside, removed and pruned.

use super::*;

/// A new worktree on a new branch, from the base branch's commit. Returns the commit it starts from.
pub fn worktree_add(
    repo: &Path,
    worktree: &Path,
    branch: &str,
    base: &str,
) -> Result<String, String> {
    let base_sha = one_line(
        repo,
        &["rev-parse", "--verify", &format!("refs/heads/{base}")],
    )
    .map_err(|_| format!("the base branch {base} is not in the repository"))?;
    let wt = worktree.to_string_lossy();
    git(repo, &["worktree", "add", "-b", branch, &wt, &base_sha])?;
    Ok(base_sha)
}

pub fn branch_exists(repo: &Path, branch: &str) -> bool {
    run(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    )
    .is_ok_and(|(code, _, _)| code == 0)
}

/// Make `copy` hold exactly the files of `commit`, for a check: what the commit tracks, as it is in the commit, and
/// beside it only what the project's ignore rules ignore and an earlier check left there (its build output, so a
/// check need not start every build again). Nothing comes from the worktree itself: no file an agent or a tool left
/// there and did not commit, no empty folder, no build output the agent made. `index` is the copy's own git index
/// (a file Workroom keeps beside it), so a file that did not change is not written again and keeps its time.
///
/// What this does not promise: that the ignored files an earlier check left are sound. A check runs the project's
/// own commands on the agent's code, and that code can write there; the copy is the task's alone, so what one check
/// leaves reaches only later checks of the same task, and, once the person has merged the task's work, the first
/// check of a later task of the project (Workroom seeds a new copy with the build output of the last merged task's;
/// the code that made it is then in the base that task starts from).
pub fn check_copy(worktree: &Path, commit: &str, copy: &Path, index: &Path) -> Result<(), String> {
    if !copy.is_absolute() || !index.is_absolute() {
        return Err("the check's copy and its index need absolute paths".into());
    }
    let git_dir = one_line(worktree, &["rev-parse", "--absolute-git-dir"])?;
    let commit = one_line(
        worktree,
        &["rev-parse", "--verify", &format!("{commit}^{{commit}}")],
    )?;
    let copy_s = copy.to_string_lossy();
    let in_copy = |args: &[&str]| -> Result<(), String> {
        let mut all = vec!["--git-dir", &git_dir, "--work-tree", &copy_s];
        all.extend_from_slice(args);
        let out = command(worktree, &all)
            .env("GIT_INDEX_FILE", index)
            .output()
            .map_err(|e| format!("git could not be started: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!(
                "git {} failed: {}",
                verb(args),
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    };
    // The commit's files, written where they differ from the copy (a check may have changed one): `--reset`
    // overwrites what is in the way.
    in_copy(&["read-tree", "--reset", "-u", &commit])?;
    // Everything else that is not ignored goes, empty folders and other repositories inside included.
    in_copy(&["clean", "-ffdq"])
}

/// The ignored entries of a check's copy (as [`check_copy`] made it, with its `index`): what the ignore rules of its
/// files leave out, each a path below the copy, a folder that is ignored whole given once with a `/` at its end.
/// These are what an earlier check left there, its build output.
pub fn ignored_in_copy(worktree: &Path, copy: &Path, index: &Path) -> Result<Vec<String>, String> {
    let git_dir = one_line(worktree, &["rev-parse", "--absolute-git-dir"])?;
    let copy_s = copy.to_string_lossy();
    // Run in the copy, so the paths are said from its top.
    let out = command(
        copy,
        &[
            "--git-dir",
            &git_dir,
            "--work-tree",
            &copy_s,
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
        ],
    )
    .env("GIT_INDEX_FILE", index)
    .output()
    .map_err(|e| format!("git could not be started: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git ls-files failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out
        .stdout
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect())
}

/// Take a task's worktree out of the repository again. The branch stays.
pub fn worktree_remove(repo: &Path, worktree: &Path) -> Result<(), String> {
    let wt = worktree.to_string_lossy();
    git(repo, &["worktree", "remove", "--force", &wt]).map(|_| ())
}

/// Forget the worktrees of `repo` whose folder lies in `under` and is gone (removed by hand, or half removed: its
/// `.git` file is gone), so their branches are free again. Only those: `git worktree prune` would forget every
/// worktree of the repository whose folder cannot be found, a person's own on a disk that is not plugged in
/// included. A locked worktree is kept, as git keeps it. Says how many were forgotten.
pub fn prune_under(repo: &Path, under: &Path) -> usize {
    forget_missing(repo, |folder| folder.starts_with(under) && folder != under)
}

/// Forget the worktrees whose folder (as git has it) `which` says, when their `.git` file is not there: what
/// `git worktree prune` does for each, through the same files.
fn forget_missing(repo: &Path, which: impl Fn(&Path) -> bool) -> usize {
    let Ok(common) = one_line(repo, &["rev-parse", "--git-common-dir"]) else {
        return 0;
    };
    let Ok(entries) = std::fs::read_dir(repo.join(common).join("worktrees")) else {
        return 0;
    };
    let mut gone = 0;
    for entry in entries.flatten() {
        let admin = entry.path();
        if std::fs::symlink_metadata(admin.join("locked")).is_ok() {
            continue;
        }
        // "gitdir" holds the path of the worktree's `.git` file.
        let Ok(gitdir) = std::fs::read_to_string(admin.join("gitdir")) else {
            continue;
        };
        let gitfile = PathBuf::from(gitdir.trim_end_matches(['\n', '\r']));
        let Some(folder) = gitfile.parent() else {
            continue;
        };
        if !which(folder) || std::fs::symlink_metadata(&gitfile).is_ok() {
            continue;
        }
        if std::fs::remove_dir_all(&admin).is_ok() {
            gone += 1;
        }
    }
    gone
}

/// Take a task's worktree out of the repository at once, leaving its files to be deleted later: the folder is
/// renamed to `aside` (a name beside it, on the same file system), and git forgets the worktree, as `git worktree
/// remove` would. Deleting a worktree of many files (a `target` or `node_modules` folder of gigabytes) takes long;
/// this takes no longer than a rename. The branch stays.
pub fn worktree_set_aside(repo: &Path, worktree: &Path, aside: &Path) -> Result<(), String> {
    std::fs::rename(worktree, aside).map_err(|e| {
        format!(
            "{} could not be moved aside: {e}",
            worktree.to_string_lossy()
        )
    })?;
    forget_missing(repo, |folder| folder == worktree);
    Ok(())
}

/// Whether `dir` is a working git worktree, at its top: not a folder whose `.git` is gone or points nowhere (one a
/// removal left half done, say), nor a folder inside another repository.
pub fn is_worktree(dir: &Path) -> bool {
    if !dir.join(".git").exists() {
        return false;
    }
    match (
        one_line(dir, &["rev-parse", "--show-toplevel"]),
        dir.canonicalize(),
    ) {
        (Ok(top), Ok(here)) => Path::new(&top).canonicalize().is_ok_and(|t| t == here),
        _ => false,
    }
}

/// The worktree that has `branch` checked out, if one has: the project folder itself or a worktree added to it. Asked
/// of `for-each-ref`'s `worktreepath` (git 2.23), not of `worktree list -z`, which git before 2.36 does not know: Ubuntu
/// 22.04 has git 2.34.
pub fn checked_out_at(repo: &Path, branch: &str) -> Result<Option<PathBuf>, String> {
    let path = one_line(
        repo,
        &[
            "for-each-ref",
            "--count=1",
            "--format=%(worktreepath)",
            &format!("refs/heads/{branch}"),
        ],
    )?;
    Ok((!path.is_empty()).then(|| PathBuf::from(path)))
}

/// Delete a task's branch, but only where nothing is lost by it: the base branch holds its last commit, and no
/// worktree has it checked out. Says whether it was deleted. A branch that is not there is not deleted again.
pub fn remove_branch_if_held(repo: &Path, branch: &str, base: &str) -> Result<bool, String> {
    let name = format!("refs/heads/{branch}");
    let Ok(tip) = one_line(repo, &["rev-parse", "--verify", "--quiet", &name]) else {
        return Ok(false);
    };
    if tip.is_empty() {
        return Ok(false);
    }
    let held = run(
        repo,
        &[
            "merge-base",
            "--is-ancestor",
            &tip,
            &format!("refs/heads/{base}"),
        ],
    )?
    .0 == 0;
    if !held {
        return Ok(false);
    }
    if checked_out_at(repo, branch)?.is_some() {
        return Ok(false);
    }
    // Deleted only if it is still at the commit just looked at.
    git(repo, &["update-ref", "-d", &name, &tip])?;
    Ok(true)
}

/// The commit a merge in progress in this folder is bringing in, if there is one.
pub fn merge_head(dir: &Path) -> Option<String> {
    one_line(dir, &["rev-parse", "--verify", "--quiet", "MERGE_HEAD"])
        .ok()
        .filter(|s| !s.is_empty())
}
