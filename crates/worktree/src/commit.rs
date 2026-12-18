//! Commits of what came back from the sandbox, with build output and clutter left out.

use super::*;

/// Commit everything that changed in the worktree. Returns the new commit, or nothing when nothing changed.
/// When a merge is in progress there, the commit concludes it.
pub fn commit_all(worktree: &Path, message: &str, author: &str) -> Result<Option<String>, String> {
    commit_work(worktree, message, author).map(|c| c.commit)
}

/// Folders that build tools write and nobody means to commit. A task leaves them out of its commits even where the
/// project's ignore rules do not, unless the project already tracks something in them. `target` is the build
/// folder of a Rust project only, so it counts only at the top of one (a `Cargo.toml` beside it).
pub const BUILD_OUTPUT: [&str; 5] = [
    "__pycache__",
    "node_modules",
    ".pytest_cache",
    ".mypy_cache",
    "target",
];

/// What the system, sync programs and office programs leave beside a person's own files, as ignore-file lines: macOS
/// (`.DS_Store`, `._` files, its volume folders), Windows (`Thumbs.db`, `desktop.ini`, the recycle bin), Office's and
/// LibreOffice's lock files of an open document (`~$`, `.~lock.`), iCloud's stand-ins for files not downloaded, and
/// Dropbox's own files. [`start_tracking`] leaves them out of the first commit and every later one.
pub const CLUTTER: [&str; 15] = [
    ".DS_Store",
    "._*",
    ".Spotlight-V100/",
    ".Trashes/",
    ".fseventsd/",
    "Thumbs.db",
    "ehthumbs.db",
    "desktop.ini",
    "$RECYCLE.BIN/",
    "~$*",
    ".~lock.*#",
    ".*.icloud",
    ".dropbox",
    ".dropbox.attr",
    ".dropbox.cache/",
];

/// Whether an entry named `name` (a folder when `dir`) is one of [`CLUTTER`].
pub fn is_clutter(name: &str, dir: bool) -> bool {
    CLUTTER.iter().any(|line| match line.strip_suffix('/') {
        Some(folder) => dir && name == folder,
        None if dir => false,
        None => match line.split_once('*') {
            Some((start, end)) => {
                name.len() >= start.len() + end.len()
                    && name.starts_with(start)
                    && name.ends_with(end)
            }
            None => name == *line,
        },
    })
}

/// The build-output folder a path is in, as the path of that folder, or None.
pub(super) fn build_folder(path: &str, rust: bool) -> Option<String> {
    let parts: Vec<&str> = path.split('/').collect();
    // The last part is the file itself: only the folders above it count.
    for (i, part) in parts[..parts.len().saturating_sub(1)].iter().enumerate() {
        let counts = match *part {
            "target" => rust && i == 0,
            p => BUILD_OUTPUT.contains(&p),
        };
        if counts {
            return Some(parts[..=i].join("/"));
        }
    }
    None
}

/// The build-output folders (see [`BUILD_OUTPUT`]) the last commit of `dir` already holds files in, each with how
/// many. A task does not leave such a folder out of its commits: it is the project's own, and a change there is
/// committed like any other.
pub fn tracked_build_output(dir: &Path) -> Result<Vec<(String, usize)>, String> {
    let rust = dir.join("Cargo.toml").is_file();
    let listed = git(dir, &["ls-tree", "-r", "--name-only", "-z", "HEAD"])?;
    let mut found: std::collections::BTreeMap<String, usize> = Default::default();
    for path in listed.split('\0').filter(|p| !p.is_empty()) {
        if let Some(folder) = build_folder(path, rust) {
            *found.entry(folder).or_default() += 1;
        }
    }
    Ok(found.into_iter().collect())
}

/// The build-output folder that [`commit_work`] leaves `path` out of a commit as, or None when the path would be
/// committed with the rest. Asks git once per folder; `seen` keeps the answers.
pub fn build_output_of(
    worktree: &Path,
    path: &str,
    seen: &mut std::collections::BTreeMap<String, bool>,
) -> Option<String> {
    let folder = build_folder(path, worktree.join("Cargo.toml").is_file())?;
    if let Some(&left_out) = seen.get(&folder) {
        return left_out.then_some(folder);
    }
    // A folder the project tracks something in is the project's own, as in `commit_work`. A failed question counts
    // as tracked, so the file is looked at as one that would be committed.
    let left_out = tracks_any(worktree, &folder).is_ok_and(|t| !t);
    seen.insert(folder.clone(), left_out);
    left_out.then_some(folder)
}

/// Whether the last commit holds any file in `folder`.
fn tracks_any(dir: &Path, folder: &str) -> Result<bool, String> {
    git(
        dir,
        &["ls-tree", "-r", "--name-only", "-z", "HEAD", "--", folder],
    )
    .map(|t| !t.is_empty())
}

/// What [`commit_work`] did: the commit, when there was anything to commit, and the build-output folders it left
/// out of it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Committed {
    pub commit: Option<String>,
    pub left_out: Vec<String>,
}

/// Commit everything in the worktree but build output (see [`BUILD_OUTPUT`]). What is left out stays in the
/// worktree, not committed, so it is in no diff and no merge.
pub fn commit_work(worktree: &Path, message: &str, author: &str) -> Result<Committed, String> {
    git(worktree, &["add", "-A"])?;
    let added = git(
        worktree,
        &["diff", "--cached", "--name-only", "--diff-filter=A", "-z"],
    )?;
    let rust = worktree.join("Cargo.toml").is_file();
    let folders: std::collections::BTreeSet<String> = split_names(&added)
        .iter()
        .filter_map(|p| build_folder(p, rust))
        .collect();
    let mut left_out = Vec::new();
    for folder in folders {
        // A folder the project tracks something in is the project's own, whatever its name.
        if !tracks_any(worktree, &folder)? {
            git(worktree, &["reset", "-q", "--", &folder])?;
            left_out.push(folder);
        }
    }
    let (code, _, err) = run(worktree, &["diff", "--cached", "--quiet"])?;
    match code {
        0 if merge_head(worktree).is_none() => {
            return Ok(Committed {
                commit: None,
                left_out,
            })
        }
        0 | 1 => {}
        _ => return Err(format!("git diff failed: {}", err.trim())),
    }
    // The message is read from the standard input: one as long as a task's title may make it is never an argument.
    git_with_input(
        worktree,
        &[
            "-c",
            &format!("user.name={NAME}"),
            "-c",
            &format!("user.email={EMAIL}"),
            "commit",
            "-q",
            "--no-verify",
            &format!("--author={author} <{AGENT_EMAIL}>"),
            "-F",
            "-",
        ],
        message,
    )?;
    let commit = one_line(worktree, &["rev-parse", "HEAD"])?;
    Ok(Committed {
        commit: Some(commit),
        left_out,
    })
}

pub fn head(worktree: &Path) -> Result<String, String> {
    one_line(worktree, &["rev-parse", "HEAD"])
}

/// How many commits `head` has that `base` does not: what a merge of `head` brings.
pub fn commits_between(dir: &Path, base: &str, head: &str) -> Result<u64, String> {
    one_line(dir, &["rev-list", "--count", &format!("{base}..{head}")])?
        .parse()
        .map_err(|e| format!("git rev-list gave no count: {e}"))
}

/// The commit a commit was made on: its first parent. `None` for a first commit, and for a name that is no commit.
pub fn parent(worktree: &Path, commit: &str) -> Option<String> {
    one_line(
        worktree,
        &["rev-parse", "--verify", "--quiet", &format!("{commit}^1")],
    )
    .ok()
    .filter(|sha| !sha.is_empty())
}

/// The commit a branch is at.
pub fn head_of(repo: &Path, branch: &str) -> Result<String, String> {
    one_line(
        repo,
        &["rev-parse", "--verify", &format!("refs/heads/{branch}")],
    )
    .map_err(|_| format!("the branch {branch} is not in the repository"))
}
