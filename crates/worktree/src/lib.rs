//! The git a task needs: a worktree on a branch of its own, commits of what came back from the sandbox, the diff, and
//! the merge into the project.
//!
//! - Every call runs the same careful way: no global or system settings, no hooks, no file-system monitor, no prompt.
//!   The three exceptions read the person's settings on purpose: their name for a merge, their sign-in for a clone
//!   they ask for, and the same sign-in for the fetch of the one remote branch a project's base follows, which writes
//!   only that branch's remote-tracking ref (both still run no hook and ask nothing). The repository's own `.git/config` is read. It belongs to the person, and an agent cannot write it, because git
//!   metadata never goes into a work copy and never comes back from one (`fence`, `copy.rs`).
//! - File names are the agent's choice, so a path is always taken as it is written and never as a pattern.
//! - A merge takes the commit it is given, not whatever the branch is at by then.
//! - The project folder is the person's. A merge there is refused while something of theirs is in progress, and one that
//!   does not go through is taken back.
//! - What this is not: protection from the repository's own settings. A filter or merge driver that `.git/config` defines
//!   does run, and a `.gitattributes` file an agent wrote can choose which files it runs on.

use std::path::{Path, PathBuf};
use std::process::Command;

pub mod wait;

use wait::{wait_bounded, Drain, Waited};

const GIT: &str = "/usr/bin/git";
/// Who commits when it is this program and not the person.
const NAME: &str = "Agent Workroom";
const EMAIL: &str = "workroom@localhost"; // leak-gate: allow a made-up address, no machine
/// The mail address an agent's commits carry.
const AGENT_EMAIL: &str = "agent@workroom.localhost"; // leak-gate: allow a made-up address, no machine

/// The git command, set up the careful way. Every call in this file goes through here but `person_identity`, `clone`
/// and `fetch_upstream`.
fn command(dir: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(GIT);
    c.arg("-C")
        .arg(dir)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "safe.bareRepository=explicit",
            "-c",
            "advice.detachedHead=false",
        ])
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .env("LC_ALL", "C.UTF-8")
        .stdin(std::process::Stdio::null());
    c
}

/// Run git and give its exit code, its output and its errors.
fn run(dir: &Path, args: &[&str]) -> Result<(i32, String, String), String> {
    let out = command(dir, args)
        .output()
        .map_err(|e| format!("git could not be started: {e}"))?;
    Ok((
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

/// Run git with `input` on its standard input, and give its output, or what it said when it failed. A commit message
/// goes this way (`-F -`): a message of any length is text git reads, not an argument the system may refuse as too
/// long.
fn git_with_input(dir: &Path, args: &[&str], input: &str) -> Result<String, String> {
    use std::io::Write;
    let mut child = command(dir, args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("git could not be started: {e}"))?;
    // Written from another thread, so git never waits on a full output while its input waits on it.
    let stdin = child.stdin.take();
    let input = input.as_bytes().to_vec();
    let writer = std::thread::spawn(move || {
        if let Some(mut stdin) = stdin {
            let _ = stdin.write_all(&input);
        }
    });
    let out = child
        .wait_with_output()
        .map_err(|e| format!("git could not be started: {e}"))?;
    let _ = writer.join();
    let (code, out, err) = (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    );
    if code == 0 {
        Ok(out)
    } else {
        let said = if err.trim().is_empty() { out } else { err };
        Err(format!("git {} failed: {}", verb(args), said.trim()))
    }
}

/// Run git and give its output, or what it said when it failed.
fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let (code, out, err) = run(dir, args)?;
    if code == 0 {
        Ok(out)
    } else {
        let said = if err.trim().is_empty() { out } else { err };
        Err(format!("git {} failed: {}", verb(args), said.trim()))
    }
}

/// The git word a call is named by in an error: the first argument that is neither an option nor a `-c` value.
fn verb<'a>(args: &[&'a str]) -> &'a str {
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-c" {
            i += 2;
        } else if args[i].starts_with('-') {
            i += 1;
        } else {
            return args[i];
        }
    }
    ""
}

/// Run git and take at most `max` bytes of what it prints; git is ended once that much has come. Says whether the
/// output was cut (then it ends on a line end). A huge diff is never held in memory whole.
fn git_capped(dir: &Path, args: &[&str], max: usize) -> Result<(String, bool), String> {
    use std::io::Read;
    let mut child = command(dir, args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("git could not be started: {e}"))?;
    let mut out = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let _ = stdout.take(max as u64 + 1).read_to_end(&mut out);
    }
    let cut = out.len() > max;
    if cut {
        let _ = child.kill();
    }
    let status = child
        .wait()
        .map_err(|e| format!("git could not be waited for: {e}"))?;
    if !cut && !status.success() {
        return Err(format!("git {} failed", verb(args)));
    }
    out.truncate(max);
    let mut text = String::from_utf8_lossy(&out).into_owned();
    if cut {
        if let Some(i) = text.rfind('\n') {
            text.truncate(i + 1);
        }
    }
    Ok((text, cut))
}

fn one_line(dir: &Path, args: &[&str]) -> Result<String, String> {
    git(dir, args).map(|s| s.trim().to_string())
}

/// What a folder is as a repository: the branch that is checked out and the commit it is at.
#[derive(Debug)]
pub struct Repo {
    pub branch: String,
    pub head: String,
}

/// `path` must be the top folder of a git repository with at least one commit and a branch checked out.
pub fn inspect(path: &Path) -> Result<Repo, String> {
    let top = one_line(path, &["rev-parse", "--show-toplevel"])
        .map_err(|_| format!("{} is not a git repository", path.display()))?;
    let same = std::fs::canonicalize(&top).ok() == std::fs::canonicalize(path).ok();
    if !same {
        return Err(format!(
            "{} is inside a repository, not its top folder ({top})",
            path.display()
        ));
    }
    let head = one_line(path, &["rev-parse", "--verify", "HEAD"])
        .map_err(|_| "the repository has no commit yet; make one first".to_string())?;
    let branch = one_line(path, &["symbolic-ref", "--short", "-q", "HEAD"]).map_err(|_| {
        "no branch is checked out there (detached HEAD); check out a branch first".to_string()
    })?;
    Ok(Repo { branch, head })
}

/// How many paths in the folder differ from its last commit: changed, staged, or not tracked (and not ignored). A
/// task starts from the last commit, so none of these are in its copy.
pub fn uncommitted(dir: &Path) -> Result<usize, String> {
    Ok(status_entries(dir)?.len())
}

/// The entries of `git status` for a folder, one per path, each as git writes it: two letters, a space and the path.
fn status_entries(dir: &Path) -> Result<Vec<String>, String> {
    let out = git(
        dir,
        &["status", "--porcelain=v1", "-z", "--untracked-files=normal"],
    )?;
    // In -z form a rename or copy entry is followed by its old name as an entry of its own.
    let mut found = Vec::new();
    let mut entries = out.split('\0').filter(|e| !e.is_empty());
    while let Some(e) = entries.next() {
        if matches!(e.as_bytes().first(), Some(b'R' | b'C')) {
            entries.next();
        }
        found.push(e.to_string());
    }
    Ok(found)
}

/// How many paths in a worktree hold work that is not committed: what [`uncommitted`] counts, but for build output
/// that [`commit_work`] leaves out of every commit (a `__pycache__` folder a test run wrote, say). That is nobody's
/// work, and the next build makes it again, so it does not keep a worktree that is done with.
pub fn uncommitted_work(dir: &Path) -> Result<usize, String> {
    let mut seen = std::collections::BTreeMap::new();
    Ok(status_entries(dir)?
        .iter()
        // Only a path git does not track can be build output: a changed tracked file is somebody's work wherever it is.
        .filter(|e| {
            !e.strip_prefix("?? ")
                .is_some_and(|path| build_output_of(dir, path, &mut seen).is_some())
        })
        .count())
}

/// The paths in a worktree that the ignore rules leave out of every commit and that are not build output (see
/// [`BUILD_OUTPUT`]) nor below one of the folders of `also` (paths from the top, such as the folders a check carries
/// in): a `.env` or a local settings file copied in by hand, say. [`uncommitted_work`] does not count them, yet they
/// are in no commit, so a worktree that holds one is not done with. A folder an ignore rule names is one entry, and
/// is not looked into.
pub fn ignored_work(dir: &Path, also: &[String]) -> Result<Vec<String>, String> {
    let out = git(
        dir,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=normal",
            "--ignored=matching",
        ],
    )?;
    let rust = dir.join("Cargo.toml").is_file();
    Ok(out
        .split('\0')
        .filter_map(|e| e.strip_prefix("!! "))
        .filter(|path| build_folder(path, rust).is_none())
        .filter(|path| {
            let p = path.trim_end_matches('/');
            !also
                .iter()
                .any(|a| p == a || p.starts_with(&format!("{a}/")))
        })
        .map(str::to_string)
        .collect())
}

/// The files a task's copy starts with, the ones in the commit at HEAD: how many, and their size in bytes.
pub fn committed_size(dir: &Path) -> Result<(u64, u64), String> {
    let out = git(dir, &["ls-tree", "-r", "-l", "-z", "HEAD"])?;
    let (mut files, mut bytes) = (0, 0);
    for entry in out.split('\0').filter(|e| !e.is_empty()) {
        // "<mode> <type> <object> <size>\t<name>"; a submodule's size is "-".
        let head = entry.split('\t').next().unwrap_or("");
        let mut words = head.split_whitespace();
        if words.nth(1) != Some("blob") {
            continue;
        }
        files += 1;
        bytes += words
            .nth(1)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
    }
    Ok((files, bytes))
}

/// Whether the repository's ignore rules (its `.gitignore` files and `.git/info/exclude`) leave `path` out of a
/// commit. The path need not exist.
/// `check-ignore` refuses literal pathspecs, so this call goes without them: it is asked only about names this program
/// chose, never one an agent wrote.
pub fn ignores(dir: &Path, path: &str) -> bool {
    command(dir, &["check-ignore", "-q", "--no-index", "--", path])
        .env_remove("GIT_LITERAL_PATHSPECS")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.code() == Some(0))
}

/// Is `path` (below `dir`) left out by the ignore rules and tracked in no part: something a commit cannot hold, such
/// as installed packages, that a check may be told to carry in from the worktree.
pub fn ignored_untracked(dir: &Path, path: &str) -> bool {
    ignores(dir, path)
        && run(dir, &["ls-files", "-z", "--", path])
            .is_ok_and(|(code, out, _)| code == 0 && out.is_empty())
}

// The parts of the crate, whose items are named as the crate's own.
mod changes;
pub use changes::*;
mod clone;
pub use clone::*;
mod commit;
pub use commit::*;
mod merge;
pub use merge::*;
mod remote;
pub use remote::*;
mod tracking;
pub use tracking::*;
mod view;
pub use view::*;
mod worktrees;
pub use worktrees::*;
#[cfg(test)]
mod tests;
