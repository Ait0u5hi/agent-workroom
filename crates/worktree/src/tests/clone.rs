//! Clones.

use super::*;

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
