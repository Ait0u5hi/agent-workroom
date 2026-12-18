//! A plain folder that starts tracking with git.

use super::*;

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
