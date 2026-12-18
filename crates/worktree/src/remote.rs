//! The remote branch a base follows: fetched, compared, and the remote a branch is pushed to.

use super::*;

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
