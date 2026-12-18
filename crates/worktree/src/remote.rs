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

/// What [`fast_forward`] did to the base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FastForward {
    /// The base already had every commit of the remote-tracking ref.
    UpToDate,
    /// The base moved from `from` to `to`, `count` commits further on.
    Moved {
        from: String,
        to: String,
        count: u64,
    },
    /// The base had `own` commits the remote lacks, so the remote branch was merged into it ([`bring_up_to_date`]):
    /// `to` is the merge commit, which brought in `count` commits.
    Merged {
        from: String,
        to: String,
        count: u64,
        own: u64,
    },
}

/// Bring `base` up to the commit the remote-tracking ref of `up` holds, the way `git pull --ff-only` does: only when
/// that adds commits and takes none away, so nothing of the person's is lost or rewritten. Refused, with words to act
/// on, when the base has commits of its own the remote lacks, and while a rebase or bisect in any worktree is on it.
/// Where a worktree (the project folder, usually) has the base checked out, it is moved there by `git merge
/// --ff-only`, which brings the files along and refuses when a change not committed would be overwritten; changes
/// it does not touch stay as they are. Elsewhere only the branch moves, and only from the commit just read. No hook
/// runs. Fetch first ([`fetch_upstream`]).
pub fn fast_forward(repo: &Path, base: &str, up: &Upstream) -> Result<FastForward, String> {
    if !up.tracking.starts_with("refs/remotes/") {
        return Err(format!("{} is not a remote-tracking ref", up.tracking));
    }
    let name = format!("refs/heads/{base}");
    let from = head_of(repo, base)?;
    let to = one_line(
        repo,
        &[
            "rev-parse",
            "--verify",
            &format!("{}^{{commit}}", up.tracking),
        ],
    )?;
    if from == to {
        return Ok(FastForward::UpToDate);
    }
    let count = commits_between(repo, &from, &to)?;
    if count == 0 {
        // Ahead of the remote, and nothing of it missing: there is nothing to bring in.
        return Ok(FastForward::UpToDate);
    }
    let own = commits_between(repo, &to, &from)?;
    if own > 0 {
        return Err(format!(
            "{base} has {} that {} does not have, so it cannot just move forward",
            own_commits(own),
            up.short()
        ));
    }
    if let Some(what) = busy_on(repo, &name)? {
        return Err(format!(
            "a {what} on {base} is not finished in one of the project's worktrees; finish or abort it first"
        ));
    }
    match checked_out_at(repo, base)? {
        None => {
            git(
                repo,
                &[
                    "update-ref",
                    "-m",
                    &format!("fast-forward to {}", up.short()),
                    &name,
                    &to,
                    &from,
                ],
            )?;
        }
        Some(wt) => {
            // Still the base, at the commit read above: a checkout or commit since then is not moved over.
            if one_line(&wt, &["symbolic-ref", "-q", "HEAD"])
                .ok()
                .as_deref()
                != Some(name.as_str())
                || one_line(&wt, &["rev-parse", "--verify", "HEAD"])
                    .ok()
                    .as_deref()
                    != Some(from.as_str())
            {
                return Err(format!(
                    "{base} changed in {} while it was being brought up to date; try again",
                    wt.display()
                ));
            }
            let (code, out, err) = run(
                &wt,
                &[
                    "-c",
                    "core.hooksPath=/dev/null",
                    "merge",
                    "--ff-only",
                    "--no-stat",
                    "--quiet",
                    &to,
                ],
            )?;
            if code != 0 {
                let said = if err.trim().is_empty() { out } else { err };
                return Err(format!(
                    "{base} is checked out in {}, and git would not move it there: {}",
                    wt.display(),
                    said.trim()
                ));
            }
        }
    }
    Ok(FastForward::Moved { from, to, count })
}

/// "1 commit of its own", "12 commits of its own".
pub fn own_commits(n: u64) -> String {
    if n == 1 {
        "1 commit of its own".to_string()
    } else {
        format!("{n} commits of its own")
    }
}

/// [`fast_forward`] where it can be one. Where the base has commits of its own that the remote lacks (work merged into
/// it here and not yet on the remote, say), the remote branch is merged into the base instead, with a merge commit in
/// the project folder `repo`, which must have the base checked out: the way `git pull --no-rebase` does it, so the
/// base's own commits stay as they are and the remote's come in beside them. A change not committed that the merge
/// would write over, a merge or rebase of the person's own under way, and a conflict refuse it with words to act on;
/// a merge that does not go through is taken back, and the base is where it was. No hook runs. Fetch first.
pub fn bring_up_to_date(repo: &Path, base: &str, up: &Upstream) -> Result<FastForward, String> {
    if !up.tracking.starts_with("refs/remotes/") {
        return Err(format!("{} is not a remote-tracking ref", up.tracking));
    }
    let from = head_of(repo, base)?;
    let to = one_line(
        repo,
        &[
            "rev-parse",
            "--verify",
            &format!("{}^{{commit}}", up.tracking),
        ],
    )?;
    let count = commits_between(repo, &from, &to)?;
    let own = commits_between(repo, &to, &from)?;
    if count == 0 || own == 0 {
        return fast_forward(repo, base, up);
    }
    if let Some(what) = busy_on(repo, &format!("refs/heads/{base}"))? {
        return Err(format!(
            "a {what} on {base} is not finished in one of the project's worktrees; finish or abort it first"
        ));
    }
    let short = up.short();
    let merged = merge_in(
        repo,
        base,
        &to,
        &format!("Merge {short} into {base}"),
        &short,
        "press Update again",
    )
    .map_err(|why| {
        format!(
            "{base} has {} that {short} does not have, so {short} was to be merged into it: {why}",
            own_commits(own)
        )
    })?;
    Ok(FastForward::Merged {
        from,
        to: merged,
        count,
        own,
    })
}

/// A rebase or a bisect on `branch` (a full ref name) in any worktree of the repository: what it is, if there is one.
/// The branch is not checked out then, but the end of either would set it again.
fn busy_on(repo: &Path, branch: &str) -> Result<Option<&'static str>, String> {
    let common = one_line(repo, &["rev-parse", "--git-common-dir"])?;
    let common = repo.join(common);
    let mut dirs = vec![common.clone()];
    if let Ok(entries) = std::fs::read_dir(common.join("worktrees")) {
        dirs.extend(entries.flatten().map(|e| e.path()));
    }
    let names = |path: PathBuf| {
        std::fs::read_to_string(path).is_ok_and(|s| {
            let s = s.trim();
            s == branch || s == branch.trim_start_matches("refs/heads/")
        })
    };
    for d in dirs {
        if names(d.join("rebase-merge/head-name")) || names(d.join("rebase-apply/head-name")) {
            return Ok(Some("rebase"));
        }
        if names(d.join("BISECT_START")) {
            return Ok(Some("bisect"));
        }
    }
    Ok(None)
}
