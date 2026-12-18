//! What changed in a worktree, read from git: names, files at a commit, the diff, and a path put back.

use super::*;

/// The paths a git command run with `-z` writes, by their real names (without -z git would quote some of them).
fn names(dir: &Path, args: &[&str]) -> Result<Vec<String>, String> {
    Ok(split_names(&git(dir, args)?))
}

pub(super) fn split_names(out: &str) -> Vec<String> {
    out.split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Files that still have both sides of a merge in the index.
pub fn unmerged(dir: &Path) -> Result<Vec<String>, String> {
    names(dir, &["diff", "--name-only", "--diff-filter=U", "-z"])
}

/// Files changed in the folder since `commit`, renames as a removal and an addition. Ignored files are left out.
pub(super) fn changed_since(dir: &Path, commit: &str) -> Result<Vec<String>, String> {
    names(
        dir,
        &[
            "diff",
            "--name-only",
            "--no-renames",
            "--no-ext-diff",
            "-z",
            commit,
        ],
    )
}

/// New files git does not track and its ignore rules let in.
pub(super) fn untracked_files(dir: &Path) -> Result<Vec<String>, String> {
    names(dir, &["ls-files", "--others", "--exclude-standard", "-z"])
}

/// Files whose content is new here: changed since the last commit or in no commit yet, and, while a merge is in progress,
/// not just taken over from the other side. Ignored files are left out.
pub fn changed(worktree: &Path) -> Result<Vec<String>, String> {
    let mut files = changed_since(worktree, "HEAD")?;
    if let Some(other) = merge_head(worktree) {
        let other = changed_since(worktree, &other)?;
        files.retain(|f| other.contains(f));
    }
    files.extend(untracked_files(worktree)?);
    files.sort();
    files.dedup();
    Ok(files)
}

/// The files of a work copy a person can point an agent at: those git tracks and new ones it does not ignore, at most
/// `max` of them, sorted.
pub fn files(worktree: &Path, max: usize) -> Result<Vec<String>, String> {
    let (listed, _) = git_capped(
        worktree,
        &[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ],
        64 << 20,
    )?;
    let mut files = split_names(&listed);
    files.sort();
    files.dedup();
    files.truncate(max);
    Ok(files)
}

/// The text of a plain file at the top of a commit, up to `max` bytes; nothing when it is not there or is a link.
pub fn file_at(worktree: &Path, commit: &str, name: &str, max: usize) -> Option<String> {
    let listed = git(worktree, &["ls-tree", "-z", commit, name]).ok()?;
    let mut words = listed.split([' ', '\t']);
    let (mode, kind, blob) = (words.next()?, words.next()?, words.next()?);
    if kind != "blob" || !mode.starts_with("100") {
        return None;
    }
    git_capped(worktree, &["cat-file", "blob", blob], max)
        .ok()
        .map(|(text, _)| text)
}

/// The bytes of a plain file at `path` (from the top) in a commit, the first `max` of them, and whether there were
/// more; None when the commit has no plain file there (none at all, a folder, a link, a submodule). For showing a
/// file as it was and as it is (a picture, a table), never for writing it anywhere.
pub fn blob_at(dir: &Path, commit: &str, path: &str, max: usize) -> Option<(Vec<u8>, bool)> {
    use std::io::Read;
    if path.is_empty() || path.starts_with('/') || commit.starts_with('-') {
        return None;
    }
    let listed = git(dir, &["ls-tree", "-z", "--full-tree", commit, "--", path]).ok()?;
    let entry = listed.split('\0').next()?;
    let (head, named) = entry.split_once('\t')?;
    let mut words = head.split(' ');
    let (mode, kind, blob) = (words.next()?, words.next()?, words.next()?);
    if named != path || kind != "blob" || !mode.starts_with("100") {
        return None;
    }
    let mut child = command(dir, &["cat-file", "blob", blob])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut out = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let _ = stdout.take(max as u64 + 1).read_to_end(&mut out);
    }
    let cut = out.len() > max;
    if cut {
        let _ = child.kill();
    }
    let _ = child.wait();
    out.truncate(max);
    Some((out, cut))
}

/// What the person has under way in this folder that a merge must not walk into, in words.
pub fn in_progress(dir: &Path) -> Option<&'static str> {
    if merge_head(dir).is_some() {
        return Some("a merge");
    }
    for (file, what) in [
        ("CHERRY_PICK_HEAD", "a cherry-pick"),
        ("REVERT_HEAD", "a revert"),
        ("rebase-merge", "a rebase"),
        ("rebase-apply", "a rebase"),
        ("BISECT_LOG", "a bisect"),
    ] {
        if let Ok(path) = one_line(dir, &["rev-parse", "--git-path", file]) {
            let path = Path::new(&path);
            let full = if path.is_absolute() {
                path.to_path_buf()
            } else {
                dir.join(path)
            };
            if full.exists() {
                return Some(what);
            }
        }
    }
    match unmerged(dir) {
        Ok(files) if files.is_empty() => None,
        Ok(_) => Some("unmerged files"),
        Err(_) => Some("something git cannot read"),
    }
}

/// Put one path of a worktree back as it is in the last commit; a path that commit does not have is removed. An error
/// means the file may still be there, so a caller that must not keep it must not commit.
pub fn restore_path(worktree: &Path, path: &str) -> Result<(), String> {
    let plain = Path::new(path)
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)));
    if path.is_empty() || !plain {
        return Err(format!("{path:?} is not a path inside the worktree"));
    }
    let listed = git(worktree, &["ls-tree", "--name-only", "-z", "HEAD", path])?;
    if !listed.is_empty() {
        return git(worktree, &["checkout", "-q", "HEAD", "--", path]).map(|_| ());
    }
    // Removed on disk, so no folder on the way may be a link that leads out of the worktree.
    let mut at = worktree.to_path_buf();
    for part in Path::new(path)
        .parent()
        .into_iter()
        .flat_map(Path::components)
    {
        at.push(part);
        if std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_symlink()) {
            return Err(format!("{path:?} leads through a link"));
        }
    }
    match std::fs::remove_file(worktree.join(path)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("{path:?} could not be removed: {e}"))
        }
        _ => Ok(()),
    }
}

/// The change on the task's branch since it left the base: a summary, the changed files and the patch text
/// (cut at `max_bytes`, on a line end). `cut` says that the patch or the list of files is not whole.
pub struct Diff {
    pub stat: String,
    /// What happened to each file (git's letter) and its name. A renamed file is one removed and one added.
    pub files: Vec<(String, String)>,
    pub patch: String,
    pub cut: bool,
}

pub fn diff(worktree: &Path, base_sha: &str, max_bytes: usize) -> Result<Diff, String> {
    diff_to(worktree, base_sha, "HEAD", max_bytes)
}

/// The change from `base_sha` to `head`, read in `dir`: a task's worktree, or the project folder once a merged task's
/// worktree is gone (the commits are the project's own then).
pub fn diff_to(dir: &Path, base_sha: &str, head: &str, max_bytes: usize) -> Result<Diff, String> {
    let range = format!("{base_sha}..{head}");
    let common = [
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
    ];
    let args = |first: &[&'static str]| -> Vec<String> {
        first
            .iter()
            .chain(common.iter())
            .map(|a| a.to_string())
            .chain(std::iter::once(range.clone()))
            .collect()
    };
    let capped = |first: &[&'static str], max: usize| {
        let owned = args(first);
        let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
        git_capped(dir, &refs, max)
    };
    let (stat, _) = capped(&["diff", "--stat"], 64_000)?;
    let (names, names_cut) = capped(&["diff", "--name-status", "-z"], 1 << 20)?;
    // The letter and the name by turns, each ended by a zero byte. What follows the last one is a name that was cut.
    let ended = names.rfind('\0').map_or("", |i| &names[..i]);
    let parts: Vec<&str> = ended.split('\0').collect();
    let files = parts
        .chunks_exact(2)
        .map(|p| (p[0].to_string(), p[1].to_string()))
        .collect();
    let (patch, patch_cut) = capped(&["diff"], max_bytes)?;
    let cut = names_cut || patch_cut;
    Ok(Diff {
        stat,
        files,
        patch,
        cut,
    })
}
