//! A read-only view of a task's repository, for a sandbox: `git status`, `git diff`, `git log`, `git ls-files` and
//! `git blame` work on the work copy there, and nothing an agent or a check does can change the view or the repository.
//!
//! The view is a git folder of Workroom's own, outside every folder the sandbox can write, which the sandbox is shown
//! read-only at its own path. It holds:
//!
//! - no objects of its own: `objects/info/alternates` names the repository's object folder, which the sandbox is shown
//!   read-only at its own path too (`View::binds`);
//! - the repository's branches, remote-tracking branches and tags, as they are when the view is brought up to date,
//!   with the task's branch at the commit the work copy holds, and `HEAD` on it;
//! - an index of that commit, its files' sizes and times read from the work copy, so `git status` there is quick;
//! - settings of its own, written here and nowhere else: the work tree is the work copy (`core.worktree`), and no hook,
//!   file-system monitor or other program is named. The repository's own settings (its remotes, any sign-in written in
//!   them) are not in it.
//!
//! Inside the sandbox nothing in it can be written: a `git add`, `git commit` or `git config` there fails with "Read-only
//! file system", and the work still comes back the one way it always does, as files (`fence`, `copy.rs`, which never
//! takes a `.git` back). Workroom commits it on the host, as before.
//!
//! Every git call here runs the careful way ([`command`]): no global or system settings, no hook, no monitor. The view is
//! brought up to date in place (the folder itself is never replaced), so a program that holds it open, or a sandbox
//! that was shown it, sees the new state.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::wait::{wait_bounded, Waited};
use crate::{command, git, run};

/// How long the index's sizes and times may take to read from the work copy. Past it the index is left as git wrote it,
/// and `git status` in the sandbox reads every file instead: slower, still right.
const REFRESH: Duration = Duration::from_secs(20);

/// A view, and the repository's object folder it reads from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    /// The view's git folder: `GIT_DIR` inside the sandbox.
    pub dir: PathBuf,
    /// The repository's object folder (its common git folder's `objects`), by its real path.
    pub objects: PathBuf,
}

impl View {
    /// The read-only binds a sandbox needs for the view: the view and the object folder, each at its own path.
    pub fn binds(&self) -> Vec<(String, String)> {
        [&self.dir, &self.objects]
            .iter()
            .map(|p| {
                let p = p.to_string_lossy().into_owned();
                (p.clone(), p)
            })
            .collect()
    }
}

/// Run git on the view itself (`GIT_DIR`), the careful way, and give its output.
fn in_view(view: &Path, args: &[&str]) -> Result<String, String> {
    let out = command(view, args)
        .env("GIT_DIR", view)
        .output()
        .map_err(|e| format!("git could not be started: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!(
            "git {} failed in the view: {}",
            args.first().copied().unwrap_or(""),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Give `git update-ref --stdin` its lines.
fn update_refs(view: &Path, lines: &str) -> Result<(), String> {
    use std::io::Write;
    let mut child = command(view, &["update-ref", "--stdin"])
        .env("GIT_DIR", view)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("git could not be started: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(lines.as_bytes())
            .map_err(|e| format!("git update-ref could not be given its lines: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("git could not be waited for: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "git update-ref failed in the view: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// The refs worth showing, as `(name, object)`: branches, remote-tracking branches and tags.
fn refs_of(dir: &Path, in_a_view: bool) -> Result<Vec<(String, String)>, String> {
    let args = [
        "for-each-ref",
        "--format=%(refname) %(objectname)",
        "refs/heads/",
        "refs/remotes/",
        "refs/tags/",
    ];
    let out = if in_a_view {
        in_view(dir, &args)?
    } else {
        git(dir, &args)?
    };
    Ok(out
        .lines()
        .filter_map(|l| l.split_once(' '))
        // A symbolic ref such as refs/remotes/origin/HEAD is read through to its object; it is shown as a plain ref.
        .filter(|(name, sha)| {
            !name.is_empty() && !sha.is_empty() && !name.contains(char::is_whitespace)
        })
        .map(|(n, s)| (n.to_string(), s.to_string()))
        .collect())
}

/// The object folder of `repo` (a worktree or the project folder), by its real path: what a view reads from.
pub fn objects_of(repo: &Path) -> Result<PathBuf, String> {
    let common = git(
        repo,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let objects = PathBuf::from(common.trim()).join("objects");
    objects
        .canonicalize()
        .map_err(|e| format!("the repository's objects {}: {e}", objects.display()))
}

/// The branch `repo` has checked out, by its short name; None when its `HEAD` is on no branch.
pub fn branch_at(repo: &Path) -> Option<String> {
    git(repo, &["symbolic-ref", "--short", "-q", "HEAD"])
        .ok()
        .map(|b| b.trim().to_string())
        .filter(|b| !b.is_empty())
}

/// Make the view of `repo` (a worktree or the project folder) at `dir`, or bring the one there up to date: the task's
/// branch `branch` at `head`, the commit `work` (the work copy) holds, and an index of it. `dir` is Workroom's and is
/// made if missing; its own folder is never removed or replaced.
pub fn view(
    dir: &Path,
    repo: &Path,
    work: &Path,
    branch: &str,
    head: &str,
) -> Result<View, String> {
    if branch.is_empty() || branch.starts_with('-') || head.is_empty() || head.starts_with('-') {
        return Err("a view needs the task's branch and commit".into());
    }
    let objects = objects_of(repo)?;
    let common = objects
        .parent()
        .map(Path::to_path_buf)
        .ok_or("the repository's objects have no folder around them")?;
    if !dir.join("HEAD").is_file() {
        let format = git(repo, &["rev-parse", "--show-object-format"])?;
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        // No template: no sample hooks, no description, nothing but what git needs.
        let made = format!("--object-format={}", format.trim());
        let (code, _, err) = run(
            dir,
            &["init", "--quiet", "--bare", "--template=", &made, "."],
        )?;
        if code != 0 {
            return Err(format!("git init failed for the view: {}", err.trim()));
        }
    }
    let work_text = work
        .to_str()
        .ok_or_else(|| format!("the work copy's path is not plain text: {}", work.display()))?;
    for (key, value) in [
        ("core.bare", "false"),
        ("core.worktree", work_text),
        ("core.logAllRefUpdates", "false"),
        ("core.fsmonitor", "false"),
        ("core.hooksPath", "/dev/null"),
        ("gc.auto", "0"),
        ("maintenance.auto", "false"),
    ] {
        in_view(dir, &["config", key, value])?;
    }
    let info = dir.join("objects/info");
    std::fs::create_dir_all(&info).map_err(|e| format!("cannot make {}: {e}", info.display()))?;
    let objects_text = objects
        .to_str()
        .ok_or_else(|| format!("the objects' path is not plain text: {}", objects.display()))?;
    std::fs::write(info.join("alternates"), format!("{objects_text}\n"))
        .map_err(|e| format!("cannot write the view's alternates: {e}"))?;
    // What the repository leaves out of `git status` beside its .gitignore files, and the depth of a shallow clone.
    for (from, to) in [("info/exclude", "info/exclude"), ("shallow", "shallow")] {
        let to = dir.join(to);
        match std::fs::read(common.join(from)) {
            Ok(bytes) => {
                if let Some(parent) = to.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(&to, bytes)
                    .map_err(|e| format!("cannot write {}: {e}", to.display()))?;
            }
            Err(_) => {
                let _ = std::fs::remove_file(&to);
            }
        }
    }
    // The refs: the repository's, then the task's branch at the commit the work copy holds. A ref the repository no
    // longer has goes from the view too.
    let want = refs_of(repo, false)?;
    let have = refs_of(dir, true)?;
    let task_ref = format!("refs/heads/{branch}");
    let mut lines = String::new();
    for (name, _) in &have {
        if name != &task_ref && !want.iter().any(|(n, _)| n == name) {
            lines.push_str(&format!("delete {name}\n"));
        }
    }
    for (name, sha) in want.iter().filter(|(n, _)| n != &task_ref) {
        lines.push_str(&format!("update {name} {sha}\n"));
    }
    lines.push_str(&format!("update {task_ref} {head}\n"));
    update_refs(dir, &lines)?;
    in_view(dir, &["symbolic-ref", "HEAD", &task_ref])?;
    in_view(dir, &["read-tree", "--reset", head])?;
    refresh(dir);
    Ok(View {
        dir: dir.to_path_buf(),
        objects,
    })
}

/// Read the work copy's sizes and times into the view's index, so `git status` in the sandbox need not read every
/// file. Only the view's own settings apply (no filter or monitor of anyone's is named in them), and it is ended past
/// [`REFRESH`]; either way the index stays right.
fn refresh(view: &Path) {
    let child = command(view, &["update-index", "-q", "--refresh"])
        .env("GIT_DIR", view)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if let Ok(mut child) = child {
        let _ = matches!(
            wait_bounded(&mut child, REFRESH, None, |_| {}),
            Ok(Waited::Ended(_))
        );
    }
}
