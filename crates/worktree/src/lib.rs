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
    let listed = git(repo, &["worktree", "list", "--porcelain", "-z"])?;
    if listed.split('\0').any(|l| l == format!("branch {name}")) {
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

/// The paths a git command run with `-z` writes, by their real names (without -z git would quote some of them).
fn names(dir: &Path, args: &[&str]) -> Result<Vec<String>, String> {
    Ok(split_names(&git(dir, args)?))
}

fn split_names(out: &str) -> Vec<String> {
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
fn changed_since(dir: &Path, commit: &str) -> Result<Vec<String>, String> {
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
fn untracked_files(dir: &Path) -> Result<Vec<String>, String> {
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
fn build_folder(path: &str, rust: bool) -> Option<String> {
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

/// The remote branch a project's base branch follows: the remote's name, the branch there (`refs/heads/...`), and the
/// remote-tracking ref that holds its copy here (`refs/remotes/...`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upstream {
    pub remote: String,
    pub branch: String,
    pub tracking: String,
}

impl Upstream {
    /// As git says it: `origin/main`.
    pub fn short(&self) -> String {
        self.tracking
            .strip_prefix("refs/remotes/")
            .unwrap_or(&self.tracking)
            .to_string()
    }
}

/// The remote branch `base` follows: the upstream git has for it (`branch.BASE.remote` and `.merge`), else `origin`'s
/// branch of the same name when there is a remote-tracking ref for it. None for a repository with no such remote, for
/// a branch that follows another branch of the same repository, and for anything that would not land under
/// `refs/remotes/`: what [`fetch_upstream`] writes is never one of the person's own branches.
pub fn upstream_of(repo: &Path, base: &str) -> Option<Upstream> {
    let line = one_line(
        repo,
        &[
            "for-each-ref",
            "--count=1",
            "--format=%(upstream:remotename)%00%(upstream:remoteref)%00%(upstream)",
            &format!("refs/heads/{base}"),
        ],
    )
    .ok()?;
    let mut parts = line.split('\0').map(str::to_string);
    let (remote, branch, tracking) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    let found = if !remote.is_empty() && !branch.is_empty() && !tracking.is_empty() {
        Upstream {
            remote,
            branch,
            tracking,
        }
    } else {
        let tracking = format!("refs/remotes/origin/{base}");
        one_line(repo, &["rev-parse", "--verify", "--quiet", &tracking]).ok()?;
        one_line(repo, &["config", "--get", "remote.origin.url"]).ok()?;
        Upstream {
            remote: "origin".into(),
            branch: format!("refs/heads/{base}"),
            tracking,
        }
    };
    let plain = |s: &str| !s.is_empty() && !s.starts_with('-') && !s.chars().any(char::is_control);
    (found.remote != "."
        && plain(&found.remote)
        && found.branch.starts_with("refs/heads/")
        && found.tracking.starts_with("refs/remotes/")
        && plain(&found.branch)
        && plain(&found.tracking))
    .then_some(found)
}

/// Fetch the one branch `up` names into its remote-tracking ref, and nothing else: no tags, no submodules, no other
/// branch, and never a branch of the person's own (the ref written is under `refs/remotes/`, [`upstream_of`]). Like
/// [`clone`] it reaches the remote with the person's own sign-in (their git settings, SSH agent and keys, a credential
/// helper), and like it runs no hook and asks no question: a sign-in that needs one fails instead. It speaks the
/// transports git has of its own (a local path, git, HTTP(S), SSH), none that runs a command. Past `timeout` it is
/// ended.
pub fn fetch_upstream(
    repo: &Path,
    up: &Upstream,
    timeout: std::time::Duration,
) -> Result<(), String> {
    if !up.tracking.starts_with("refs/remotes/") || !up.branch.starts_with("refs/heads/") {
        return Err(format!("{} is not a remote-tracking ref", up.tracking));
    }
    let mut c = Command::new(GIT);
    c.arg("-C")
        .arg(repo)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.file.allow=always",
            "-c",
            "protocol.git.allow=always",
            "-c",
            "protocol.http.allow=always",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "protocol.ssh.allow=always",
            "-c",
            "gc.auto=0",
            "-c",
            "maintenance.auto=false",
            "-c",
            "fetch.writeCommitGraph=false",
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-recurse-submodules",
            "--no-write-fetch-head",
            "--",
            &up.remote,
            &format!("+{}:{}", up.branch, up.tracking),
        ])
        .env_clear()
        .env(
            "PATH",
            std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into()),
        )
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env(
            "GIT_SSH_COMMAND",
            "ssh -o BatchMode=yes -o ConnectTimeout=10",
        )
        .env("LC_ALL", "C.UTF-8")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    for name in PERSON_ENV {
        if let Some(v) = std::env::var_os(name) {
            c.env(name, v);
        }
    }
    let mut child = c
        .spawn()
        .map_err(|e| format!("git could not be started: {e}"))?;
    // A program git started (ssh) may hold the output open after git is ended: it is not waited for (`wait`).
    let err = Drain::start(child.stderr.take(), 16 * 1024);
    match wait_bounded(&mut child, timeout, None, |_| {}) {
        Ok(Waited::Ended(s)) if s.success() => Ok(()),
        Ok(Waited::Ended(_)) => Err(format!(
            "git fetch failed: {}",
            err.text(std::time::Duration::from_secs(1)).trim()
        )),
        Ok(_) => Err(format!(
            "git fetch took longer than {} seconds and was stopped",
            timeout.as_secs()
        )),
        Err(e) => Err(format!("git could not be waited for: {e}")),
    }
}

/// The remote a task's branch would be pushed to, and its address with any sign-in taken out ([`shown_url`]): the
/// remote the base follows ([`upstream_of`]), else `origin` when the repository has one. None for a repository with
/// no remote, or a remote name that could be taken for an option.
pub fn push_remote(repo: &Path, base: &str) -> Option<(String, String)> {
    let remote = match upstream_of(repo, base) {
        Some(up) => up.remote,
        None => "origin".to_string(),
    };
    if remote.is_empty() || remote.starts_with('-') || remote.chars().any(char::is_control) {
        return None;
    }
    let url = one_line(repo, &["config", "--get", &format!("remote.{remote}.url")]).ok()?;
    (!url.is_empty()).then(|| (remote, shown_url(&url)))
}

/// How many commits the remote-tracking ref of `up` has that `base` does not: how far the base is behind it.
pub fn behind_upstream(repo: &Path, base: &str, up: &Upstream) -> Result<u64, String> {
    commits_between(repo, &format!("refs/heads/{base}"), &up.tracking)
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

/// The person's own name and e-mail for git, read with their normal settings (the one call here that reads them:
/// `git config --get` runs nothing). A merge the person asks for carries their name. Falls back to this
/// program's.
fn person_identity(repo: &Path) -> (String, String) {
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
fn in_the_way(repo: &Path, commit: &str) -> Result<Option<String>, String> {
    // What the task's branch changed since it left the base: what the merge writes.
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
    words.push("Then finish again. Nothing was changed".to_string());
    Ok(Some(words.join(". ")))
}

/// Merge a task's commit into the base branch, in the project's own folder, with a merge commit. The base branch must
/// be the one checked out there. `commit` is the full hash of what the person read: work that
/// reached the task's branch after it does not come along. A merge that does not go through is taken back.
pub fn merge(repo: &Path, base: &str, commit: &str, message: &str) -> Result<String, String> {
    if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{commit:?} is not the full hash of a commit"));
    }
    let current = one_line(repo, &["symbolic-ref", "--short", "-q", "HEAD"]).unwrap_or_default();
    if current != base {
        return Err(format!(
            "the project folder has {} checked out, not the base branch {base}; check out {base} there and merge again",
            if current.is_empty() { "no branch" } else { &current }
        ));
    }
    // The project folder is the person's. Whatever they have under way there is not this program's to end.
    if let Some(what) = in_progress(repo) {
        return Err(format!(
            "the project folder has {what} of its own in progress; finish or abort it there, then merge again. Nothing was changed"
        ));
    }
    // So are the edits there that are in no commit. Git would refuse the merge over them in words of its own; the
    // person is told which files, and how to go on, before anything is tried.
    if let Some(why) = in_the_way(repo, commit)? {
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
                    "the task's branch conflicts with {base} in: {}. The merge was taken back; nothing changed in the project folder",
                    files.join(", ")
                ))
            }
        }
    }
}

/// Whether a folder that is not yet a project's repository can become one by [`start_tracking`]: a folder git does
/// not track, or the top folder of a repository with no commit yet. A folder inside another repository cannot: that
/// repository's top folder is the project, and the error names it.
pub fn can_start_tracking(dir: &Path) -> Result<(), String> {
    match one_line(dir, &["rev-parse", "--show-toplevel"]) {
        Err(_) => Ok(()),
        Ok(top) if std::fs::canonicalize(&top).ok() != std::fs::canonicalize(dir).ok() => Err(
            format!("it is inside the git repository {top}; add that folder instead"),
        ),
        Ok(_) => match one_line(dir, &["rev-parse", "--verify", "-q", "HEAD"]) {
            Err(_) => Ok(()),
            Ok(_) => Err("it is a git repository already".into()),
        },
    }
}

/// The lines [`start_tracking`] puts in the repository's own exclude file (`.git/info/exclude`, which is never
/// committed): the build-output folders a task leaves out of its commits anyway (`target` only at the top, as a Rust
/// project's), and the system's and office programs' leftovers ([`CLUTTER`]).
fn tracking_excludes() -> Vec<String> {
    BUILD_OUTPUT
        .iter()
        .map(|f| ignore_line(f))
        .chain(CLUTTER.iter().map(|l| l.to_string()))
        .collect()
}

/// The ignore-file line that leaves a build-output folder (one named in [`BUILD_OUTPUT`]) out wherever it is: `target`
/// only at the top, as a Rust project's.
pub fn ignore_line(name: &str) -> String {
    if name == "target" {
        "/target/".to_string()
    } else {
        format!("{name}/")
    }
}

/// Make a folder a repository a project can use: `git init` on a branch `main` (unless it is the top of a repository
/// with no commit yet), and a first commit of every file the ignore rules let in, with the person's own name. The
/// build-output folders of [`BUILD_OUTPUT`] are left out through the repository's own exclude file, which stays on this
/// machine. Nothing is sent anywhere. An empty folder gets an empty first commit, since a task starts from a commit.
pub fn start_tracking(dir: &Path, message: &str) -> Result<Repo, String> {
    can_start_tracking(dir)?;
    if one_line(dir, &["rev-parse", "--show-toplevel"]).is_err() {
        git(dir, &["init", "-q", "-b", "main"])?;
    }
    let exclude = one_line(dir, &["rev-parse", "--git-path", "info/exclude"])?;
    let exclude = dir.join(exclude);
    if let Some(parent) = exclude.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let had = std::fs::read_to_string(&exclude).unwrap_or_default();
    let missing: Vec<String> = tracking_excludes()
        .into_iter()
        .filter(|l| !had.lines().any(|h| h.trim() == l))
        .collect();
    if !missing.is_empty() {
        let mut text = had.clone();
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str("# Build output, and what the system and office programs leave beside your files: Workroom leaves them out of commits\n");
        for line in missing {
            text.push_str(&line);
            text.push('\n');
        }
        std::fs::write(&exclude, text).map_err(|e| format!("{}: {e}", exclude.display()))?;
    }
    git(dir, &["add", "-A"])?;
    let (name, email) = person_identity(dir);
    git(
        dir,
        &[
            "-c",
            &format!("user.name={name}"),
            "-c",
            &format!("user.email={email}"),
            "commit",
            "-q",
            "--no-verify",
            "--allow-empty",
            "-m",
            message,
        ],
    )?;
    inspect(dir)
}

/// Is `url` a place [`clone`] takes: `https://`, `ssh://`, or the short `user@host:path` form of SSH. Nothing else (no <!-- leak-gate: allow the user@host address form -->
/// local paths, no `file://`, no `ext::`, no plain `http://` or `git://`), no spaces, and never something git would read
/// as an option.
pub fn clone_url_ok(url: &str) -> Result<(), String> {
    let bad = || {
        Err(format!(
            "{} is not a repository address Workroom clones: give an https:// or ssh:// address, or user@host:path", // leak-gate: allow the user@host address form
            shown_url(url)
        ))
    };
    if url.is_empty()
        || url.len() > 2048
        || url.starts_with('-')
        || url.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return bad();
    }
    let lower = url.to_ascii_lowercase();
    if let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("ssh://"))
    {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = host.rsplit('@').next().unwrap_or("");
        return if host.is_empty() || !rest.contains('/') {
            bad()
        } else {
            Ok(())
        };
    }
    // user@host:path, which git reads as SSH: a user, a host with no slash, then the path. leak-gate: allow the user@host address form
    if !url.contains("://") {
        if let Some((user_host, path)) = url.split_once(':') {
            if let Some((user, host)) = user_host.split_once('@') {
                let word = |s: &str| {
                    !s.is_empty()
                        && s.chars()
                            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
                };
                if word(user) && word(host) && !path.is_empty() && !path.starts_with('-') {
                    return Ok(());
                }
            }
        }
    }
    bad()
}

/// An address as it may be shown and recorded: a user name and password or token written into an `https://` or
/// `ssh://` address are taken out.
pub fn shown_url(url: &str) -> String {
    let Some(i) = url.find("://") else {
        return url.to_string();
    };
    let (scheme, rest) = (&url[..i + 3], &url[i + 3..]);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    match rest[..end].rfind('@') {
        Some(at) => format!("{scheme}{}", &rest[at + 1..]),
        None => url.to_string(),
    }
}

/// The folder name a clone of `url` gets by default: the address's last part without `.git`, in letters, digits, dots,
/// dashes and underscores. None when nothing is left.
pub fn clone_name(url: &str) -> Option<String> {
    let path = url.trim_end_matches('/');
    let last = path.rsplit(['/', ':']).next()?;
    let last = last.strip_suffix(".git").unwrap_or(last);
    let name: String = last
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    let name = name.trim_matches(['.', '-']).to_string();
    (!name.is_empty()).then_some(name)
}

/// What to do about a clone that failed, from what git said, for the cases a person can fix.
fn clone_hint(said: &str) -> &'static str {
    if said.contains("could not read Username") || said.contains("Authentication failed") {
        " (The repository is private or is not there. Sign this machine's git in to its host, with a credential helper or an SSH address and key, then try again.)"
    } else if said.contains("Host key verification failed") {
        " (This machine has not met that SSH host yet. Connect to it once with ssh in a terminal to accept its key, then try again.)"
    } else if said.contains("Permission denied (publickey)") {
        " (The host accepts no SSH key that this machine has. Add this machine's key to your account there, then try again.)"
    } else {
        ""
    }
}

/// Where the person's git finds its settings and keys, and how this machine reaches the network: what [`clone`] and
/// [`fetch_upstream`] take from Workroom's own environment, and nothing else.
const PERSON_ENV: [&str; 14] = [
    "HOME",
    "XDG_CONFIG_HOME",
    "SSH_AUTH_SOCK",
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
    "ALL_PROXY",
    "all_proxy",
    "NO_PROXY",
    "no_proxy",
    "GIT_SSL_CAINFO",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
];

/// Clone the repository at `url` into `into`, which must not exist yet. The one call here, besides
/// [`person_identity`], that reads the person's own git settings and environment: the point is to reach their
/// repositories with their own sign-in (SSH keys and agent, a credential helper). It still runs no hook, asks no
/// question (a sign-in that needs one fails instead), takes no submodule, and speaks only HTTPS and SSH, whatever the
/// settings rewrite the address to. Past `timeout` it is ended. When it does not go through, what it left is removed.
pub fn clone(url: &str, into: &Path, timeout: std::time::Duration) -> Result<Repo, String> {
    clone_url_ok(url)?;
    if into.exists() {
        return Err(format!("{} is there already", into.display()));
    }
    let mut c = Command::new(GIT);
    c.args([
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "protocol.allow=never",
        "-c",
        "protocol.https.allow=always",
        "-c",
        "protocol.ssh.allow=always",
        "clone",
        "-q",
        "--no-recurse-submodules",
        "--",
        url,
    ])
    .arg(into)
    .env_clear()
    .env(
        "PATH",
        std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into()),
    )
    .env("GIT_TERMINAL_PROMPT", "0")
    .env("GCM_INTERACTIVE", "never")
    .env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes")
    .env("LC_ALL", "C.UTF-8")
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::piped());
    for name in PERSON_ENV {
        if let Some(v) = std::env::var_os(name) {
            c.env(name, v);
        }
    }
    let mut child = c
        .spawn()
        .map_err(|e| format!("git could not be started: {e}"))?;
    // As in a fetch: what ssh, or a connection it keeps for later, holds open after git has ended is not waited for.
    let err = Drain::start(child.stderr.take(), 64 * 1024);
    let status = match wait_bounded(&mut child, timeout, None, |_| {}) {
        Ok(Waited::Ended(s)) => Some(s),
        Ok(_) => None,
        Err(e) => return Err(format!("git could not be waited for: {e}")),
    };
    let said = err.text(std::time::Duration::from_secs(1));
    let failed = match status {
        Some(s) if s.success() => None,
        Some(_) => Some(format!(
            "git clone failed: {}{}",
            said.trim().replace(url, &shown_url(url)),
            clone_hint(&said)
        )),
        None => Some(format!(
            "git clone took longer than {} minutes and was stopped",
            timeout.as_secs() / 60
        )),
    };
    if let Some(why) = failed {
        let _ = std::fs::remove_dir_all(into);
        return Err(why);
    }
    inspect(into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    use testdir::TestDir as Temp;

    fn temp(name: &str) -> Temp {
        Temp::new("workroom-worktree", name)
    }

    /// A repository with one commit, and the place for a task's worktree beside it.
    fn repo(name: &str) -> (Temp, PathBuf, PathBuf) {
        let temp = temp(name);
        let dir = temp.join("project");
        std::fs::create_dir(&dir).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]).unwrap();
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        commit_all(&dir, "first", "test").unwrap().unwrap();
        let wt = temp.join("t1");
        (temp, dir, wt)
    }

    #[test]
    fn a_files_bytes_are_read_from_a_commit_and_only_a_plain_file_s() {
        let (_temp, dir, _wt) = repo("blobat");
        std::fs::create_dir(dir.join("pics")).unwrap();
        std::fs::write(
            dir.join("pics/dot.png"),
            [0x89u8, b'P', b'N', b'G', 0, 1, 2],
        )
        .unwrap();
        let head = commit_all(&dir, "pic", "test").unwrap().unwrap();
        assert_eq!(
            blob_at(&dir, &head, "pics/dot.png", 100),
            Some((vec![0x89, b'P', b'N', b'G', 0, 1, 2], false))
        );
        assert_eq!(
            blob_at(&dir, &head, "pics/dot.png", 3),
            Some((vec![0x89, b'P', b'N'], true))
        );
        assert_eq!(
            blob_at(&dir, &head, "pics", 100),
            None,
            "a folder is no file"
        );
        assert_eq!(blob_at(&dir, &head, "gone.txt", 100), None);
        assert_eq!(blob_at(&dir, &head, "../a.txt", 100), None);
        assert_eq!(
            blob_at(&dir, &head, "a.txt", 100),
            Some((b"one\n".to_vec(), false))
        );
    }

    #[test]
    fn a_folder_tracked_from_scratch_leaves_the_systems_and_office_programs_leftovers_out() {
        let t = temp("clutter");
        let dir = t.join("notes");
        std::fs::create_dir(&dir).unwrap();
        for f in [
            "chapter.md",
            ".DS_Store",
            "._chapter.md",
            "Thumbs.db",
            "~$draft.docx",
            ".~lock.sheet.ods#",
            ".scan.pdf.icloud",
            "draft.docx",
        ] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        std::fs::create_dir(dir.join(".Trashes")).unwrap();
        std::fs::write(dir.join(".Trashes/old"), "x").unwrap();
        start_tracking(&dir, "first").unwrap();
        let files = git(&dir, &["ls-files"]).unwrap();
        assert_eq!(
            files.lines().collect::<Vec<_>>(),
            vec!["chapter.md", "draft.docx"],
            "{files}"
        );
        assert!(
            is_clutter("~$report.xlsx", false)
                && is_clutter(".Trashes", true)
                && !is_clutter(".Trashes", false)
        );
        assert!(
            !is_clutter("Thumbs.db.txt", false)
                && !is_clutter("$money.txt", false)
                && !is_clutter("._", true)
        );
    }

    #[test]
    fn a_branch_is_pushed_to_the_remote_the_base_follows_else_origin_and_its_sign_in_is_not_shown()
    {
        let (_temp, dir, _wt) = repo("pushremote");
        assert_eq!(
            push_remote(&dir, "main"),
            None,
            "no remote: nothing to push to"
        );
        git(
            &dir,
            &[
                "remote",
                "add",
                "origin",
                "https://someone:secret@example.invalid/o/r.git",
            ],
        )
        .unwrap();
        assert_eq!(
            push_remote(&dir, "main"),
            Some(("origin".into(), "https://example.invalid/o/r.git".into()))
        );
        git(&dir, &["remote", "add", "up", "/srv/elsewhere.git"]).unwrap();
        git(&dir, &["config", "branch.main.remote", "up"]).unwrap();
        git(&dir, &["config", "branch.main.merge", "refs/heads/main"]).unwrap();
        git(&dir, &["update-ref", "refs/remotes/up/main", "HEAD"]).unwrap();
        assert_eq!(
            push_remote(&dir, "main"),
            Some(("up".into(), "/srv/elsewhere.git".into()))
        );
    }

    #[test]
    fn a_branch_is_deleted_only_when_the_base_holds_it_and_no_worktree_has_it() {
        let (_temp, dir, wt) = repo("branchgone");
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        std::fs::write(wt.join("b.txt"), "two\n").unwrap();
        let tip = commit_all(&wt, "work", "agent").unwrap().unwrap();
        assert!(
            !remove_branch_if_held(&dir, "task/t1", "main").unwrap(),
            "not while main lacks its commit"
        );
        merge(&dir, "main", &tip, "Merge task T1").unwrap();
        assert!(
            !remove_branch_if_held(&dir, "task/t1", "main").unwrap(),
            "not while a worktree has it checked out"
        );
        worktree_remove(&dir, &wt).unwrap();
        assert!(remove_branch_if_held(&dir, "task/t1", "main").unwrap());
        assert!(!branch_exists(&dir, "task/t1"));
        assert!(
            !remove_branch_if_held(&dir, "task/t1", "main").unwrap(),
            "a branch that is gone is not deleted again"
        );
        let d = diff_to(&dir, &parent(&dir, &tip).unwrap(), &tip, 1 << 20).unwrap();
        assert_eq!(
            d.files,
            vec![("A".to_string(), "b.txt".to_string())],
            "the change is still read in the project folder"
        );
        // A branch whose last commit main does not hold stays, worktree or not.
        worktree_add(&dir, &wt, "task/t2", "main").unwrap();
        std::fs::write(wt.join("c.txt"), "three\n").unwrap();
        commit_all(&wt, "more", "agent").unwrap().unwrap();
        worktree_remove(&dir, &wt).unwrap();
        assert!(!remove_branch_if_held(&dir, "task/t2", "main").unwrap());
        assert!(branch_exists(&dir, "task/t2"));
    }

    fn listed(dir: &Path) -> Vec<String> {
        git(dir, &["worktree", "list", "--porcelain"])
            .unwrap()
            .lines()
            .filter_map(|l| l.strip_prefix("worktree "))
            .map(str::to_string)
            .collect()
    }

    /// Only the worktrees in Workroom's own folder whose folder is gone are forgotten: a person's own worktree of the
    /// project, on a disk that is not plugged in now, stays listed, as does a locked one of ours.
    #[test]
    fn only_workroom_s_own_missing_worktrees_are_pruned() {
        let (temp, dir, _wt) = repo("pruneown");
        let ours = temp.join("worktrees");
        let theirs = temp.join("elsewhere");
        std::fs::create_dir_all(&ours).unwrap();
        std::fs::create_dir_all(&theirs).unwrap();
        let (gone, kept, locked, persons) = (
            ours.join("t1"),
            ours.join("t2"),
            ours.join("t3"),
            theirs.join("mine"),
        );
        worktree_add(&dir, &gone, "task/t1", "main").unwrap();
        worktree_add(&dir, &kept, "task/t2", "main").unwrap();
        worktree_add(&dir, &locked, "task/t3", "main").unwrap();
        worktree_add(&dir, &persons, "mine", "main").unwrap();
        git(&dir, &["worktree", "lock", &locked.to_string_lossy()]).unwrap();
        for d in [&gone, &locked, &persons] {
            std::fs::remove_dir_all(d).unwrap();
        }
        assert_eq!(prune_under(&dir, &ours), 1);
        let now = listed(&dir);
        let has = |p: &Path| now.iter().any(|l| Path::new(l) == p);
        assert!(!has(&gone), "{now:?}");
        assert!(has(&kept) && has(&locked) && has(&persons), "{now:?}");
        // The branch of the one forgotten is free again: a worktree can have it.
        worktree_readd(&dir, &gone, "task/t1", "main").unwrap();
        assert!(is_worktree(&gone));
        assert!(
            listed(&dir).iter().any(|l| Path::new(l) == persons),
            "readd prunes only beside it"
        );
    }

    /// A worktree set aside is out of the repository at once (its branch free, git lists it no more), while its
    /// files are still there under the other name, to be deleted after.
    #[test]
    fn a_worktree_set_aside_is_forgotten_and_its_files_kept_aside() {
        let (temp, dir, wt) = repo("setaside");
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        std::fs::create_dir_all(wt.join("node_modules/x")).unwrap();
        std::fs::write(wt.join("node_modules/x/i.js"), "1").unwrap();
        let aside = temp.join(".t1.removing-1");
        worktree_set_aside(&dir, &wt, &aside).unwrap();
        assert!(!wt.exists());
        assert!(aside.join("node_modules/x/i.js").is_file());
        assert!(!listed(&dir).iter().any(|l| Path::new(l) == wt));
        assert!(!is_worktree(&aside), "its .git points nowhere now");
        worktree_readd(&dir, &wt, "task/t1", "main").unwrap();
        assert!(is_worktree(&wt));
    }

    /// A folder that a removal left half done (its `.git` gone, or pointing nowhere) is no worktree; neither is a
    /// folder inside the project.
    #[test]
    fn a_half_removed_folder_is_not_a_worktree() {
        let (_temp, dir, wt) = repo("halfgone");
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        assert!(is_worktree(&wt) && is_worktree(&dir));
        std::fs::create_dir(dir.join("sub")).unwrap();
        assert!(!is_worktree(&dir.join("sub")));
        std::fs::write(wt.join(".git"), "gitdir: /nowhere/at/all\n").unwrap();
        assert!(!is_worktree(&wt));
        std::fs::remove_file(wt.join(".git")).unwrap();
        assert!(!is_worktree(&wt));
    }

    /// Ignored files are in no commit: one a person copied in (`.env`) is named, build output and the folders the
    /// check carries in are not.
    #[test]
    fn ignored_work_names_what_no_commit_holds_but_build_output_and_carried_folders() {
        let (_temp, dir, wt) = repo("ignored");
        std::fs::write(dir.join(".gitignore"), ".env\nvendor/\n*.log\n").unwrap();
        commit_all(&dir, "ignore", "test").unwrap().unwrap();
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        assert_eq!(ignored_work(&wt, &[]).unwrap(), Vec::<String>::new());
        for f in [
            "__pycache__/a.pyc",
            "web/node_modules/p/i.js",
            "vendor/lib/a.rb",
            "logs/run.log",
        ] {
            let path = wt.join(f);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        assert_eq!(
            ignored_work(&wt, &["vendor".to_string()]).unwrap(),
            vec!["logs/run.log".to_string()]
        );
        std::fs::write(wt.join(".env"), "KEY=1").unwrap();
        assert_eq!(
            ignored_work(&wt, &["vendor".to_string()]).unwrap(),
            vec![".env".to_string(), "logs/run.log".to_string()]
        );
        assert_eq!(
            ignored_work(&wt, &[]).unwrap(),
            vec![
                ".env".to_string(),
                "logs/run.log".to_string(),
                "vendor/".to_string()
            ]
        );
    }

    #[test]
    fn a_commits_parent_is_the_commit_it_was_made_on() {
        let (_temp, dir, _wt) = repo("parent");
        let first = head(&dir).unwrap();
        assert_eq!(parent(&dir, &first), None, "a first commit has none");
        std::fs::write(dir.join("b.txt"), "two\n").unwrap();
        let second = commit_all(&dir, "second", "test").unwrap().unwrap();
        assert_eq!(parent(&dir, &second), Some(first));
        assert_eq!(
            parent(&dir, "0000000000000000000000000000000000000000"),
            None
        );
        assert_eq!(parent(&dir, "not a commit"), None);
    }

    #[test]
    fn a_commit_message_of_any_length_is_committed_whole() {
        let (_temp, dir, _wt) = repo("longmessage");
        // Longer than the one argument Linux takes (128 KiB): as `-m` it was refused, and the work stayed staged.
        let title = "a long title ".repeat(20_000).trim_end().to_string();
        let message = format!("Short subject\n\n{title}\n\nWorkroom item T1, turn 1.");
        std::fs::write(dir.join("b.txt"), "two\n").unwrap();
        let sha = commit_all(&dir, &message, "agent").unwrap().unwrap();
        let body = git(&dir, &["log", "-1", "--format=%B", &sha]).unwrap();
        assert_eq!(body.trim_end(), message.trim_end());
        assert_eq!(
            git(&dir, &["status", "--porcelain"]).unwrap(),
            "",
            "the work is committed"
        );
    }

    #[test]
    fn a_check_copy_holds_the_commit_and_the_checks_own_build_output() {
        let (temp, dir, wt) = repo("checkcopy");
        std::fs::write(dir.join(".gitignore"), "target/\n").unwrap();
        commit_all(&dir, "ignore", "test").unwrap().unwrap();
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        std::fs::create_dir_all(wt.join("src")).unwrap();
        std::fs::write(wt.join("src/lib.txt"), "work\n").unwrap();
        let first = commit_all(&wt, "work", "agent").unwrap().unwrap();
        // Left in the worktree and in no commit: an empty folder a tool made, an ignored build folder the agent
        // made, and a file written after the commit.
        std::fs::create_dir_all(wt.join("crates/.claude/.cc-writes")).unwrap();
        std::fs::create_dir_all(wt.join("target/debug")).unwrap();
        std::fs::write(wt.join("target/debug/planted"), "agent's\n").unwrap();
        std::fs::write(wt.join("late.txt"), "not committed\n").unwrap();
        let (copy, index) = (temp.join("copy"), temp.join("copy.index"));
        std::fs::create_dir(&copy).unwrap();
        check_copy(&wt, &first, &copy, &index).unwrap();
        assert_eq!(
            std::fs::read_to_string(copy.join("src/lib.txt")).unwrap(),
            "work\n"
        );
        assert!(copy.join("a.txt").is_file() && copy.join(".gitignore").is_file());
        for absent in ["crates", "target", "late.txt", ".git"] {
            assert!(!copy.join(absent).exists(), "{absent} came into the copy");
        }
        // The check builds, changes a tracked file and leaves a stray of its own.
        std::fs::create_dir_all(copy.join("target/debug")).unwrap();
        std::fs::write(copy.join("target/debug/built"), "check's\n").unwrap();
        std::fs::write(copy.join("a.txt"), "changed by the check\n").unwrap();
        std::fs::create_dir_all(copy.join("stray/empty")).unwrap();
        std::fs::write(copy.join("notes.txt"), "stray\n").unwrap();
        // The next commit: one file changed, one removed.
        std::fs::write(wt.join("src/lib.txt"), "more work\n").unwrap();
        std::fs::remove_file(wt.join("a.txt")).unwrap();
        std::fs::remove_file(wt.join("late.txt")).unwrap();
        let second = commit_all(&wt, "more", "agent").unwrap().unwrap();
        check_copy(&wt, &second, &copy, &index).unwrap();
        assert_eq!(
            std::fs::read_to_string(copy.join("src/lib.txt")).unwrap(),
            "more work\n"
        );
        assert!(
            !copy.join("a.txt").exists(),
            "a file the commit removed stays"
        );
        assert_eq!(
            std::fs::read_to_string(copy.join("target/debug/built")).unwrap(),
            "check's\n"
        );
        for absent in ["stray", "notes.txt", "late.txt", "target/debug/planted"] {
            assert!(!copy.join(absent).exists(), "{absent} is in the copy");
        }
        // Back to the first commit, as a check of it again would: the changed file is as committed.
        check_copy(&wt, &first, &copy, &index).unwrap();
        assert_eq!(
            std::fs::read_to_string(copy.join("a.txt")).unwrap(),
            "one\n"
        );
        assert!(check_copy(&wt, "no-such-commit", &copy, &index).is_err());
        assert!(check_copy(&wt, &first, Path::new("copy"), &index).is_err());
        // What the copy holds beside the commit's files: its build output, a folder ignored whole said once.
        std::fs::create_dir_all(copy.join("src/target")).unwrap();
        std::fs::write(copy.join("src/target/x"), "nested\n").unwrap();
        std::fs::write(copy.join("untracked.txt"), "not ignored\n").unwrap();
        let mut ignored = ignored_in_copy(&wt, &copy, &index).unwrap();
        ignored.sort();
        assert_eq!(ignored, ["src/target/", "target/"]);
    }

    #[test]
    fn a_worktree_a_commit_a_diff_and_a_merge() {
        let (_temp, dir, wt) = repo("flow");
        let found = inspect(&dir).unwrap();
        assert_eq!(found.branch, "main");
        let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        assert_eq!(base, found.head);
        assert_eq!(commit_all(&wt, "nothing", "agent").unwrap(), None);
        std::fs::write(wt.join("b.txt"), "two\n").unwrap();
        let sha = commit_all(&wt, "add b", "agent").unwrap().unwrap();
        let d = diff(&wt, &base, 1 << 20).unwrap();
        assert_eq!(d.files, vec![("A".to_string(), "b.txt".to_string())]);
        assert!(d.patch.contains("+two"));
        assert!(
            !dir.join("b.txt").exists(),
            "the project folder is untouched before the merge"
        );
        let merged = merge(&dir, "main", &sha, "Merge task 1").unwrap();
        assert_ne!(merged, sha);
        assert!(dir.join("b.txt").exists());
    }

    #[test]
    fn a_merge_that_conflicts_is_taken_back() {
        let (_temp, dir, wt) = repo("conflict");
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        std::fs::write(wt.join("a.txt"), "theirs\n").unwrap();
        let sha = commit_all(&wt, "theirs", "agent").unwrap().unwrap();
        std::fs::write(dir.join("a.txt"), "ours\n").unwrap();
        let before = commit_all(&dir, "ours", "person").unwrap().unwrap();
        // an edit of the person's that is in no commit yet
        std::fs::write(dir.join("notes.txt"), "committed\n").unwrap();
        let before = commit_all(&dir, "notes", "person")
            .unwrap()
            .unwrap_or(before);
        std::fs::write(dir.join("notes.txt"), "not committed\n").unwrap();
        let why = merge(&dir, "main", &sha, "Merge").unwrap_err();
        assert!(why.contains("taken back"), "{why}");
        assert_eq!(head(&dir).unwrap(), before);
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "ours\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("notes.txt")).unwrap(),
            "not committed\n",
            "the person's edit was lost"
        );
        assert_eq!(
            git(&dir, &["status", "--porcelain"]).unwrap(),
            " M notes.txt\n"
        );
    }

    #[test]
    fn a_merge_over_the_persons_uncommitted_edits_names_them_and_says_what_to_do() {
        let (_temp, dir, wt) = repo("in-the-way");
        // Compiled files the project tracks, as a first commit can hold them.
        std::fs::create_dir(dir.join("__pycache__")).unwrap();
        std::fs::write(dir.join("__pycache__/app.pyc"), "one").unwrap();
        std::fs::write(dir.join("__pycache__/my app.pyc"), "one").unwrap();
        // A task's own commit leaves new build output out; the person's first commit did not.
        git(&dir, &["add", "-A"]).unwrap();
        git(
            &dir,
            &[
                "-c",
                "user.name=person",
                "-c",
                &format!("user.email={EMAIL}"),
                "commit",
                "-q",
                "-m",
                "with pyc",
            ],
        )
        .unwrap();
        let before = head(&dir).unwrap();
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        std::fs::write(wt.join("__pycache__/app.pyc"), "task").unwrap();
        std::fs::write(wt.join("__pycache__/my app.pyc"), "task").unwrap();
        std::fs::write(wt.join("new.txt"), "task").unwrap();
        let sha = commit_all(&wt, "task", "agent").unwrap().unwrap();
        // The person runs the tests in the project folder: the compiled files change there, and one is staged.
        std::fs::write(dir.join("__pycache__/app.pyc"), "mine").unwrap();
        std::fs::write(dir.join("__pycache__/my app.pyc"), "mine").unwrap();
        git(&dir, &["add", "--", "__pycache__/my app.pyc"]).unwrap();
        std::fs::write(dir.join("new.txt"), "mine").unwrap();
        // An edit the merge does not touch is not named.
        std::fs::write(dir.join("a.txt"), "mine\n").unwrap();

        let why = merge(&dir, "main", &sha, "Merge").unwrap_err();
        assert!(
            !why.contains("Please commit your changes"),
            "git's own words: {why}"
        );
        assert!(
            why.starts_with("Not merged: the project folder has changes that are in no commit"),
            "{why}"
        );
        assert!(
            why.contains(
                "Changed there: __pycache__/app.pyc and __pycache__/my app.pyc. Put them back as they were committed with \
                 `git restore --staged --worktree -- __pycache__/app.pyc '__pycache__/my app.pyc'` in the project folder, or commit them"
            ),
            "{why}"
        );
        assert!(
            why.contains("New there, not committed: new.txt. Move them out of the project folder, or commit them"),
            "{why}"
        );
        assert!(!why.contains("a.txt"), "{why}");
        assert!(
            why.ends_with("Then finish again. Nothing was changed"),
            "{why}"
        );
        assert_eq!(head(&dir).unwrap(), before, "nothing was merged");
        assert_eq!(
            std::fs::read_to_string(dir.join("__pycache__/app.pyc")).unwrap(),
            "mine"
        );

        // Done as it says, the merge goes through.
        git(
            &dir,
            &[
                "restore",
                "--staged",
                "--worktree",
                "--",
                "__pycache__/app.pyc",
                "__pycache__/my app.pyc",
            ],
        )
        .unwrap();
        std::fs::remove_file(dir.join("new.txt")).unwrap();
        merge(&dir, "main", &sha, "Merge").unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("__pycache__/app.pyc")).unwrap(),
            "task"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "mine\n",
            "the other edit stays"
        );
    }

    #[test]
    fn the_persons_own_merge_in_progress_is_left_alone() {
        let (_temp, dir, wt) = repo("own-merge");
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        std::fs::write(wt.join("b.txt"), "task\n").unwrap();
        let sha = commit_all(&wt, "task", "agent").unwrap().unwrap();
        // the person starts a conflicting merge of their own and resolves it, without committing yet
        git(&dir, &["checkout", "-q", "-b", "side"]).unwrap();
        std::fs::write(dir.join("a.txt"), "side\n").unwrap();
        commit_all(&dir, "side", "person").unwrap().unwrap();
        git(&dir, &["checkout", "-q", "main"]).unwrap();
        std::fs::write(dir.join("a.txt"), "main\n").unwrap();
        commit_all(&dir, "main", "person").unwrap().unwrap();
        let (code, out, _) = run(
            &dir,
            &[
                "-c",
                "user.name=person",
                "-c",
                &format!("user.email={EMAIL}"),
                "merge",
                "side",
            ],
        )
        .unwrap();
        assert!(
            code != 0 && out.contains("CONFLICT"),
            "the person's merge must conflict for this test: {out}"
        );
        std::fs::write(dir.join("a.txt"), "resolved by hand\n").unwrap();
        git(&dir, &["add", "a.txt"]).unwrap();
        let theirs = merge_head(&dir).expect("the person's merge is in progress");

        let why = merge(&dir, "main", &sha, "Merge").unwrap_err();
        assert!(why.contains("a merge of its own in progress"), "{why}");
        assert_eq!(
            merge_head(&dir),
            Some(theirs),
            "the person's merge was ended"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "resolved by hand\n",
            "the person's resolution was lost"
        );
    }

    #[test]
    fn a_merged_task_branch_starts_again_from_the_base_and_a_removed_worktree_comes_back() {
        let (_temp, dir, wt) = repo("restart");
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        std::fs::write(wt.join("b.txt"), "task\n").unwrap();
        let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
        let merged = merge(&dir, "main", &work, "Merge task").unwrap();
        // The branch is held by the base: it moves forward with no commit of its own.
        assert_eq!(
            restart_from_base(&wt, "main", "Restart").unwrap(),
            Updated::Merged(merged.clone())
        );
        assert_eq!(head(&wt).unwrap(), merged);
        assert_eq!(
            restart_from_base(&wt, "main", "Restart").unwrap(),
            Updated::UpToDate
        );

        // Removed (the task was discarded) and made again: on its branch, with the work the branch holds.
        std::fs::write(wt.join("c.txt"), "more\n").unwrap();
        let more = commit_all(&wt, "more", "agent").unwrap().unwrap();
        worktree_remove(&dir, &wt).unwrap();
        assert!(!wt.exists());
        assert_eq!(worktree_readd(&dir, &wt, "task/t1", "main").unwrap(), more);
        assert!(wt.join("c.txt").exists());

        // A branch the base does not hold gets the base merged in instead.
        std::fs::write(dir.join("d.txt"), "main moves\n").unwrap();
        commit_all(&dir, "main moves", "person").unwrap().unwrap();
        assert!(matches!(
            restart_from_base(&wt, "main", "Restart").unwrap(),
            Updated::Merged(_)
        ));
        assert!(wt.join("d.txt").exists() && wt.join("c.txt").exists());
    }

    #[test]
    fn the_base_comes_into_a_task_branch_cleanly_or_with_marked_conflicts() {
        let (_temp, dir, wt) = repo("update");
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        assert_eq!(
            merge_base_in(&wt, "main", "Update").unwrap(),
            Updated::UpToDate
        );
        std::fs::write(dir.join("new.txt"), "from main\n").unwrap();
        commit_all(&dir, "main moves", "person").unwrap().unwrap();
        std::fs::write(wt.join("b.txt"), "task\n").unwrap();
        commit_all(&wt, "task", "agent").unwrap().unwrap();
        assert!(matches!(
            merge_base_in(&wt, "main", "Update").unwrap(),
            Updated::Merged(_)
        ));
        assert!(wt.join("new.txt").exists());

        std::fs::write(dir.join("a.txt"), "main says\n").unwrap();
        commit_all(&dir, "main edits a", "person").unwrap().unwrap();
        std::fs::write(wt.join("a.txt"), "task says\n").unwrap();
        commit_all(&wt, "task edits a", "agent").unwrap().unwrap();
        assert_eq!(
            merge_base_in(&wt, "main", "Update").unwrap(),
            Updated::Conflicts(vec!["a.txt".to_string()])
        );
        assert!(std::fs::read_to_string(wt.join("a.txt"))
            .unwrap()
            .contains("<<<<<<<"));
        // the author resolves; the next commit concludes the merge, and the task then merges into the base
        std::fs::write(wt.join("a.txt"), "both say\n").unwrap();
        let sha = commit_all(&wt, "resolved", "agent").unwrap().unwrap();
        assert_eq!(merge_head(&wt), None);
        merge(&dir, "main", &sha, "Merge task").unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "both say\n"
        );
    }

    #[test]
    fn a_long_diff_is_cut_on_a_line_and_an_error_names_the_git_word() {
        let (_temp, dir, wt) = repo("capped");
        let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        let big: String = (0..20_000).map(|i| format!("line {i}\n")).collect();
        std::fs::write(wt.join("big.txt"), big).unwrap();
        commit_all(&wt, "big", "agent").unwrap().unwrap();
        let d = diff(&wt, &base, 5_000).unwrap();
        assert!(d.cut && d.patch.len() <= 5_000 && d.patch.ends_with('\n'));
        assert_eq!(d.files.len(), 1);
        let why = git(&dir, &["-c", "user.name=x", "merge", "no-such-branch"]).unwrap_err();
        assert!(why.starts_with("git merge failed"), "{why}");
        assert!(branch_exists(&dir, "task/t1") && !branch_exists(&dir, "task/t2"));
    }

    #[test]
    fn a_hook_in_the_repository_does_not_run() {
        let (_temp, dir, _) = repo("hook");
        let marker = dir.join("hook-ran");
        // not pre-commit, which the commit skips anyway
        let hook = dir.join(".git/hooks/post-commit");
        std::fs::write(&hook, format!("#!/bin/sh\ntouch {}\n", marker.display())).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(dir.join("c.txt"), "three\n").unwrap();
        commit_all(&dir, "with a hook present", "agent")
            .unwrap()
            .unwrap();
        assert!(!marker.exists(), "the post-commit hook ran");
    }

    #[test]
    fn a_merge_takes_the_commit_that_was_read_and_nothing_after_it() {
        let (_temp, dir, wt) = repo("read");
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        std::fs::write(wt.join("read.txt"), "read\n").unwrap();
        let read = commit_all(&wt, "read", "agent").unwrap().unwrap();
        std::fs::write(wt.join("later.txt"), "later\n").unwrap();
        commit_all(&wt, "later", "agent").unwrap().unwrap();
        for name in ["task/t1", "--abort", ""] {
            let why = merge(&dir, "main", name, "Merge").unwrap_err();
            assert!(why.contains("not the full hash"), "{why}");
        }
        merge(&dir, "main", &read, "Merge").unwrap();
        assert!(dir.join("read.txt").exists() && !dir.join("later.txt").exists());
    }

    #[test]
    fn a_path_is_put_back_by_its_name_and_not_as_a_pattern() {
        let (_temp, dir, _) = repo("restore");
        // To git, the second name is a pattern that means the file a.txt, unless it is told to take names as they are.
        for name in ["b.txt", ":(top)a.txt"] {
            std::fs::write(dir.join(name), "from the agent\n").unwrap();
        }
        std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
        restore_path(&dir, ":(top)a.txt").unwrap();
        let text = std::fs::read_to_string(dir.join("a.txt")).unwrap();
        assert_eq!(text, "changed\n", "another file was put back");
        assert!(!dir.join(":(top)a.txt").exists(), "the new file was kept");
        restore_path(&dir, "a.txt").unwrap();
        let text = std::fs::read_to_string(dir.join("a.txt")).unwrap();
        assert_eq!(text, "one\n");
        assert!(dir.join("b.txt").exists());
    }

    #[test]
    fn a_path_that_leaves_the_worktree_is_not_removed() {
        let (temp, dir, _) = repo("leave");
        let outside = temp.join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("mine.txt"), "mine\n").unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("link")).unwrap();
        let full = outside.join("mine.txt");
        let up = format!(
            "../{}/mine.txt",
            outside.file_name().unwrap().to_string_lossy()
        );
        for path in ["link/mine.txt", &up, full.to_str().unwrap(), ""] {
            assert!(restore_path(&dir, path).is_err(), "{path:?} was taken");
        }
        assert!(full.exists());
    }

    #[test]
    fn names_git_would_quote_come_as_they_are() {
        let (_temp, dir, wt) = repo("names");
        let odd = "caf\u{e9} \"one\"\ttwo.txt";
        std::fs::write(dir.join(odd), "first\n").unwrap();
        commit_all(&dir, "odd", "person").unwrap().unwrap();
        let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        std::fs::write(wt.join(odd), "task\n").unwrap();
        std::fs::rename(wt.join("a.txt"), wt.join("moved.txt")).unwrap();
        commit_all(&wt, "task", "agent").unwrap().unwrap();
        let mut files = diff(&wt, &base, 1 << 20).unwrap().files;
        files.sort();
        let want = [("A", "moved.txt"), ("D", "a.txt"), ("M", odd)];
        assert_eq!(files, want.map(|(s, f)| (s.to_string(), f.to_string())));
        std::fs::write(dir.join(odd), "main\n").unwrap();
        commit_all(&dir, "main", "person").unwrap().unwrap();
        assert_eq!(
            merge_base_in(&wt, "main", "Update").unwrap(),
            Updated::Conflicts(vec![odd.to_string()])
        );
    }

    #[test]
    fn new_content_is_listed_and_what_a_merge_brought_is_not() {
        let (_temp, dir, wt) = repo("changed");
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        assert!(changed(&wt).unwrap().is_empty());
        std::fs::write(wt.join("a.txt"), "task\n").unwrap();
        commit_all(&wt, "task", "agent").unwrap().unwrap();
        for (name, text) in [("a.txt", "main\n"), ("main.txt", "from main\n")] {
            std::fs::write(dir.join(name), text).unwrap();
        }
        commit_all(&dir, "main", "person").unwrap().unwrap();
        assert!(matches!(
            merge_base_in(&wt, "main", "Update").unwrap(),
            Updated::Conflicts(_)
        ));
        std::fs::write(wt.join("a.txt"), "both\n").unwrap();
        std::fs::write(wt.join("caf\u{e9}.txt"), "new\n").unwrap();
        assert_eq!(changed(&wt).unwrap(), ["a.txt", "caf\u{e9}.txt"]);
    }

    #[test]
    fn a_file_is_read_as_it_was_in_a_commit() {
        let (_temp, dir, _) = repo("at");
        std::os::unix::fs::symlink("a.txt", dir.join("link")).unwrap();
        let first = commit_all(&dir, "link", "person").unwrap().unwrap();
        std::fs::write(dir.join("a.txt"), "two\n").unwrap();
        commit_all(&dir, "two", "person").unwrap().unwrap();
        assert_eq!(file_at(&dir, &first, "a.txt", 100).unwrap(), "one\n");
        assert_eq!(file_at(&dir, &first, "link", 100), None);
        assert_eq!(file_at(&dir, &first, "gone", 100), None);
    }

    #[test]
    fn a_folder_that_is_no_repository_is_refused() {
        let temp = temp("none");
        assert!(inspect(temp.path())
            .unwrap_err()
            .contains("not a git repository"));
    }

    #[test]
    fn what_a_first_project_check_reads_uncommitted_size_and_ignores() {
        let (_temp, dir, _wt) = repo("first");
        assert_eq!(committed_size(&dir).unwrap(), (1, 4));
        assert_eq!(uncommitted(&dir).unwrap(), 0);
        std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
        std::fs::write(dir.join("new.txt"), "x").unwrap();
        assert_eq!(uncommitted(&dir).unwrap(), 2);
        // What is not committed is not counted in the size: the copy starts from the commit.
        assert_eq!(committed_size(&dir).unwrap(), (1, 4));
        assert!(!ignores(&dir, "__pycache__/m.pyc"));
        std::fs::write(dir.join(".gitignore"), "__pycache__/\n").unwrap();
        assert!(ignores(&dir, "__pycache__/m.pyc"));
        assert!(ignores(&dir, "pkg/__pycache__/m.pyc"));
        assert!(!ignores(&dir, "target/debug/x"));
    }

    #[test]
    fn build_output_is_left_out_of_a_commit_unless_the_project_tracks_it() {
        let (_temp, dir, _wt) = repo("build");
        std::fs::create_dir_all(dir.join("pkg/__pycache__")).unwrap();
        std::fs::write(dir.join("pkg/m.py"), "x = 1\n").unwrap();
        std::fs::write(dir.join("pkg/__pycache__/m.cpython-312.pyc"), "bytes").unwrap();
        std::fs::create_dir_all(dir.join("node_modules/left")).unwrap();
        std::fs::write(dir.join("node_modules/left/index.js"), "x").unwrap();
        // Not a Rust project: a top folder named target is the project's own.
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::write(dir.join("target/notes.txt"), "kept").unwrap();
        let done = commit_work(&dir, "work", "agent").unwrap();
        assert_eq!(done.left_out, vec!["node_modules", "pkg/__pycache__"]);
        let files = git(&dir, &["ls-tree", "-r", "--name-only", "HEAD"]).unwrap();
        assert!(
            files.contains("pkg/m.py") && files.contains("target/notes.txt"),
            "{files}"
        );
        assert!(
            !files.contains("__pycache__") && !files.contains("node_modules"),
            "{files}"
        );
        // What was left out is still in the worktree.
        assert!(dir.join("pkg/__pycache__/m.cpython-312.pyc").is_file());

        // In a Rust project the top target folder is build output.
        std::fs::write(dir.join("Cargo.toml"), "[package]\n").unwrap();
        std::fs::create_dir_all(dir.join("target/debug")).unwrap();
        std::fs::write(dir.join("target/debug/app"), "bin").unwrap();
        let done = commit_work(&dir, "rust", "agent").unwrap();
        // target/ already holds a tracked file, so it is the project's own and stays.
        assert!(
            done.left_out.iter().all(|f| f != "target"),
            "{:?}",
            done.left_out
        );
        assert!(git(&dir, &["ls-tree", "-r", "--name-only", "HEAD"])
            .unwrap()
            .contains("target/debug/app"));
    }

    #[test]
    fn build_output_left_out_of_commits_is_not_work_left_in_a_worktree() {
        let (_temp, dir, _wt) = repo("leftover");
        std::fs::create_dir_all(dir.join("pkg/__pycache__")).unwrap();
        std::fs::write(dir.join("pkg/m.py"), "x = 1\n").unwrap();
        commit_all(&dir, "pkg", "test").unwrap().unwrap();
        // What a test run leaves: never committed, and made again by the next one.
        std::fs::write(dir.join("pkg/__pycache__/m.cpython-312.pyc"), "b").unwrap();
        std::fs::create_dir_all(dir.join(".pytest_cache/v")).unwrap();
        std::fs::write(dir.join(".pytest_cache/v/x"), "b").unwrap();
        assert_eq!(uncommitted(&dir).unwrap(), 2);
        assert_eq!(uncommitted_work(&dir).unwrap(), 0);
        // A file of anyone's is work, beside the build output.
        std::fs::write(dir.join("by-hand.txt"), "mine").unwrap();
        assert_eq!(uncommitted_work(&dir).unwrap(), 1);
        std::fs::remove_file(dir.join("by-hand.txt")).unwrap();
        // A build folder the project tracks is its own: a change in it is work.
        std::fs::create_dir_all(dir.join("node_modules")).unwrap();
        std::fs::write(dir.join("node_modules/vendored.js"), "one").unwrap();
        git(&dir, &["add", "node_modules"]).unwrap();
        git(
            &dir,
            &[
                "-c",
                "user.name=p",
                "-c",
                "user.email=p@example.invalid",
                "commit",
                "-q",
                "-m",
                "vendor",
            ],
        )
        .unwrap();
        std::fs::write(dir.join("node_modules/vendored.js"), "two").unwrap();
        std::fs::write(dir.join("node_modules/new.js"), "new").unwrap();
        assert_eq!(uncommitted_work(&dir).unwrap(), 2);
    }

    #[test]
    fn a_tracked_build_folder_is_the_projects_own_and_is_committed() {
        let (_temp, dir, _wt) = repo("tracked");
        std::fs::create_dir_all(dir.join("node_modules")).unwrap();
        std::fs::write(dir.join("node_modules/vendored.js"), "one").unwrap();
        // The person vendors it on purpose, with git of their own.
        git(&dir, &["add", "-A"]).unwrap();
        git(
            &dir,
            &[
                "-c",
                "user.name=p",
                "-c",
                "user.email=p@example.invalid",
                "commit",
                "-q",
                "-m",
                "vendor",
            ],
        )
        .unwrap();
        std::fs::write(dir.join("node_modules/more.js"), "two").unwrap();
        let done = commit_work(&dir, "more", "agent").unwrap();
        assert!(done.left_out.is_empty() && done.commit.is_some());
        assert!(git(&dir, &["ls-tree", "-r", "--name-only", "HEAD"])
            .unwrap()
            .contains("node_modules/more.js"));
        // Nothing but build output: no commit, and the folder is named.
        std::fs::create_dir_all(dir.join("__pycache__")).unwrap();
        std::fs::write(dir.join("__pycache__/x.pyc"), "b").unwrap();
        assert_eq!(
            commit_work(&dir, "only cache", "agent").unwrap(),
            Committed {
                commit: None,
                left_out: vec!["__pycache__".into()]
            }
        );
    }

    #[test]
    fn a_plain_folder_starts_tracking_with_one_commit_and_build_output_left_out() {
        let temp = temp("track");
        let dir = temp.join("notes");
        std::fs::create_dir_all(dir.join("node_modules/x")).unwrap();
        std::fs::write(dir.join("draft.md"), "words\n").unwrap();
        std::fs::write(dir.join("node_modules/x/i.js"), "1\n").unwrap();
        assert!(inspect(&dir).is_err());
        assert_eq!(can_start_tracking(&dir), Ok(()));
        let repo = start_tracking(&dir, "Start tracking").unwrap();
        assert_eq!(repo.branch, "main");
        let files = git(&dir, &["ls-tree", "-r", "--name-only", "HEAD"]).unwrap();
        assert_eq!(files.trim(), "draft.md");
        assert_eq!(
            uncommitted(&dir).unwrap(),
            0,
            "build output is excluded, not left over"
        );
        // Once it has a commit, it is a repository already and is not started again.
        assert!(can_start_tracking(&dir).unwrap_err().contains("already"));
        // An empty folder gets an empty first commit, so a task has one to start from.
        let empty = temp.join("empty");
        std::fs::create_dir(&empty).unwrap();
        assert_eq!(start_tracking(&empty, "Start").unwrap().branch, "main");
    }

    #[test]
    fn a_folder_inside_a_repository_is_not_tracked_on_its_own() {
        let (_temp, dir, _) = repo("inside");
        let sub = dir.join("sub");
        std::fs::create_dir(&sub).unwrap();
        let why = can_start_tracking(&sub).unwrap_err();
        assert!(why.contains("inside the git repository"), "{why}");
        assert!(start_tracking(&sub, "x").is_err());
        assert!(!sub.join(".git").exists());
    }

    #[test]
    fn only_https_and_ssh_addresses_are_cloned_and_a_token_is_never_shown() {
        for ok in [
            "https://example.com/team/repo.git",
            "ssh://git@example.com/team/repo",
            "git@example.com:team/repo.git",
            "https://user:secret@example.com/team/repo",
        ] {
            assert_eq!(clone_url_ok(ok), Ok(()), "{ok}");
        }
        for bad in [
            "",
            "/srv/repo",
            "file:///tmp/repo",
            "ext::sh -c touch% /tmp/pwned",
            "http://example.com/repo",
            "git://example.com/repo",
            "--upload-pack=touch /tmp/x",
            "https://example.com",
            "git@example.com:-oProxyCommand=x",
            "https://example.com/a b",
        ] {
            assert!(clone_url_ok(bad).is_err(), "{bad}");
        }
        assert_eq!(
            shown_url("https://user:secret@example.com/team/repo"),
            "https://example.com/team/repo"
        );
        assert!(!clone_url_ok("http://user:secret@example.com/r")
            .unwrap_err()
            .contains("secret"));
        assert_eq!(
            clone_name("git@example.com:team/My Repo.git").as_deref(),
            Some("My-Repo")
        );
        assert_eq!(
            clone_name("https://example.com/team/repo/").as_deref(),
            Some("repo")
        );
        assert_eq!(clone_name("https://example.com/.git"), None);
    }

    #[test]
    fn a_clone_that_fails_leaves_nothing_behind() {
        let temp = temp("clone");
        let into = temp.join("there");
        // A local path is refused before git runs.
        let why = clone(
            &temp.display().to_string(),
            &into,
            std::time::Duration::from_secs(5),
        )
        .unwrap_err();
        assert!(why.contains("not a repository address"), "{why}");
        // An address nobody answers at fails, and the folder is not left half made.
        let why = clone(
            "https://127.0.0.1:9/nobody/here.git",
            &into,
            std::time::Duration::from_secs(20),
        )
        .unwrap_err();
        assert!(why.starts_with("git clone failed"), "{why}");
        assert!(!into.exists());
    }

    /// The clone of [`a_clone_does_not_wait_for_what_ssh_left_running`], run in a process of its own: the stand-in
    /// `ssh` is found on PATH, which a test may not change for the other tests running beside it.
    #[test]
    fn clone_with_the_ssh_on_path() {
        let Some(into) = std::env::var_os("WORKTREE_TEST_CLONE_INTO") else {
            return;
        };
        let into = PathBuf::from(into);
        let why = clone(
            "ssh://git@example.invalid/someone/thing.git",
            &into,
            std::time::Duration::from_secs(60),
        )
        .unwrap_err();
        assert!(why.contains("the stand-in ssh refused"), "{why}");
        assert!(!into.exists());
    }

    #[test]
    fn a_clone_does_not_wait_for_what_ssh_left_running() {
        // An ssh that fails at once but leaves a process behind that holds its error output open, as a connection
        // kept for later (ControlPersist) does. The clone's answer is not held up until that one ends.
        let temp = temp("clone-ssh-left");
        let bin = temp.join("bin");
        std::fs::create_dir(&bin).unwrap();
        let ssh = bin.join("ssh");
        std::fs::write(
            &ssh,
            "#!/bin/sh\nfor a in \"$@\"; do [ \"$a\" = -G ] && exit 0; done\n\
             echo 'the stand-in ssh refused' >&2\nsleep 40 </dev/null >/dev/null &\nexit 255\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let started = std::time::Instant::now();
        let out = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::clone_with_the_ssh_on_path",
                "--nocapture",
            ])
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("HOME", temp.path())
            .env("WORKTREE_TEST_CLONE_INTO", temp.join("there"))
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let took = started.elapsed();
        assert!(
            out.status.success(),
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(took < std::time::Duration::from_secs(20), "took {took:?}");
    }

    #[test]
    fn the_base_is_compared_with_the_remote_branch_it_follows_and_stays_where_it_is() {
        let (temp, seed, _wt) = repo("upstream");
        let origin = temp.join("origin.git");
        let o = origin.display().to_string();
        git(&temp, &["init", "-q", "--bare", "-b", "main", &o]).unwrap();
        git(&seed, &["push", "-q", &o, "main"]).unwrap();
        let project = temp.join("clone");
        git(&temp, &["clone", "-q", &o, &project.display().to_string()]).unwrap();
        let up = upstream_of(&project, "main").expect("a clone's main follows origin's");
        assert_eq!(
            (up.remote.as_str(), up.branch.as_str(), up.short()),
            ("origin", "refs/heads/main", "origin/main".to_string())
        );
        for n in 0..2 {
            std::fs::write(seed.join(format!("n{n}.txt")), "x\n").unwrap();
            commit_all(&seed, "more", "test").unwrap().unwrap();
        }
        git(&seed, &["push", "-q", &o, "main"]).unwrap();
        let mine = head_of(&project, "main").unwrap();
        assert_eq!(
            behind_upstream(&project, "main", &up).unwrap(),
            0,
            "not fetched yet"
        );
        fetch_upstream(&project, &up, std::time::Duration::from_secs(20)).unwrap();
        assert_eq!(behind_upstream(&project, "main", &up).unwrap(), 2);
        assert_eq!(
            head_of(&project, "main").unwrap(),
            mine,
            "the person's main is not moved"
        );
        assert_eq!(
            one_line(&project, &["rev-parse", "refs/remotes/origin/main"]).unwrap(),
            head_of(&seed, "main").unwrap()
        );

        // No upstream set, but origin's branch of that name is there: that one.
        git(&project, &["branch", "--unset-upstream", "main"]).unwrap();
        assert_eq!(upstream_of(&project, "main"), Some(up.clone()));
        // A branch that follows another branch of the same repository, and a repository with no remote: none.
        git(&project, &["branch", "-q", "other"]).unwrap();
        git(
            &project,
            &["branch", "-q", "--set-upstream-to=main", "other"],
        )
        .unwrap();
        assert_eq!(upstream_of(&project, "other"), None);
        assert_eq!(upstream_of(&seed, "main"), None);

        // A remote that is not there fails, and moves nothing.
        let gone = temp.join("not-there.git").display().to_string();
        git(&project, &["remote", "set-url", "origin", &gone]).unwrap();
        let why = fetch_upstream(&project, &up, std::time::Duration::from_secs(20)).unwrap_err();
        assert!(why.starts_with("git fetch failed"), "{why}");
        assert_eq!(head_of(&project, "main").unwrap(), mine);
        // A ref outside refs/remotes is never written.
        let mine_too = Upstream {
            tracking: "refs/heads/main".into(),
            ..up
        };
        assert!(fetch_upstream(&project, &mine_too, std::time::Duration::from_secs(5)).is_err());
    }
}
