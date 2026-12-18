//! A clone the person asks for: the addresses allowed, the name it gets, and the clone itself.

use super::*;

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
pub(super) const PERSON_ENV: [&str; 14] = [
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
