use super::*;

/// Git as an agent's command runs it in the sandbox: the view as `GIT_DIR`, from a folder of the work copy, with none
/// of the person's settings.
fn in_sandbox(view: &View, cwd: &Path, args: &[&str]) -> (i32, String, String) {
    let out = std::process::Command::new(GIT)
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", "/nonexistent")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_DIR", &view.dir)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Make every file under `dir` read-only, as the sandbox shows the view (a test that runs as root would still write).
fn read_only(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            read_only(&path);
        }
        let mut p = std::fs::metadata(&path).unwrap().permissions();
        p.set_mode(p.mode() & !0o222);
        std::fs::set_permissions(&path, p).unwrap();
    }
    let mut p = std::fs::metadata(dir).unwrap().permissions();
    p.set_mode(p.mode() & !0o222);
    std::fs::set_permissions(dir, p).unwrap();
}

fn writable(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut p = std::fs::metadata(dir).unwrap().permissions();
    p.set_mode(p.mode() | 0o700);
    std::fs::set_permissions(dir, p).unwrap();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let mut p = std::fs::metadata(&path).unwrap().permissions();
        p.set_mode(p.mode() | 0o600);
        std::fs::set_permissions(&path, p).unwrap();
        if path.is_dir() {
            writable(&path);
        }
    }
}

/// A copy of a commit's files, as the sandbox's work copy is one.
fn copy_of(repo: &Path, head: &str, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    let files = git(repo, &["ls-tree", "-r", "--name-only", head]).unwrap();
    for f in files.lines() {
        let bytes = command(repo, &["show", &format!("{head}:{f}")])
            .output()
            .unwrap()
            .stdout;
        let path = to.join(f);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

/// In the view, git tells the agent's change from the commit it started on, the history and the base branch are
/// there, and nothing of the repository's own settings is.
#[test]
fn a_view_shows_status_diff_log_and_branches_of_the_work_copy() {
    let (temp, dir, wt) = repo("view");
    git(
        &dir,
        &[
            "config",
            "remote.origin.url",
            "https://x:secret@example.invalid/r.git",
        ],
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/b.txt"), "b\n").unwrap();
    std::fs::write(dir.join(".gitignore"), "out/\n").unwrap();
    commit_all(&dir, "second", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("a.txt"), "one\ntwo\n").unwrap();
    let head = commit_all(&wt, "task's work", "test").unwrap().unwrap();

    let work = temp.join("work");
    copy_of(&wt, &head, &work);
    let made = view(&temp.join("view"), &wt, &work, "task/t1", &head).unwrap();
    assert_eq!(
        made.objects,
        dir.join(".git/objects").canonicalize().unwrap()
    );
    assert_eq!(made.binds().len(), 2);

    // The agent changes a file and adds one, and builds something the project ignores.
    std::fs::write(work.join("src/b.txt"), "b\nmore\n").unwrap();
    std::fs::write(work.join("new.txt"), "new\n").unwrap();
    std::fs::create_dir_all(work.join("out")).unwrap();
    std::fs::write(work.join("out/x"), "x").unwrap();
    read_only(&made.dir);

    let sub = work.join("src");
    let (code, out, err) = in_sandbox(&made, &sub, &["status", "--short"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, " M b.txt\n?? ../new.txt\n");
    let (_, out, _) = in_sandbox(&made, &work, &["diff", "--stat"]);
    assert!(out.contains("src/b.txt | 1 +"), "{out}");
    let (_, out, _) = in_sandbox(&made, &work, &["log", "--format=%s"]);
    assert_eq!(out, "task's work\nsecond\nfirst\n");
    let (_, out, _) = in_sandbox(&made, &work, &["rev-parse", "--abbrev-ref", "HEAD"]);
    assert_eq!(out.trim(), "task/t1");
    let (code, out, _) = in_sandbox(&made, &work, &["diff", "--name-only", "main"]);
    assert_eq!((code, out.as_str()), (0, "a.txt\nsrc/b.txt\n"));
    let (_, out, _) = in_sandbox(&made, &work, &["ls-files"]);
    assert_eq!(out, ".gitignore\na.txt\nsrc/b.txt\n");
    let (_, out, _) = in_sandbox(&made, &work, &["rev-parse", "--show-toplevel"]);
    assert_eq!(Path::new(out.trim()), work.canonicalize().unwrap());
    // The repository's remote, and the sign-in written in it, are not in the view's settings.
    let (code, out, _) = in_sandbox(&made, &work, &["config", "--get", "remote.origin.url"]);
    assert_eq!((code, out.as_str()), (1, ""));
    let config = std::fs::read_to_string(made.dir.join("config")).unwrap();
    assert!(
        !config.contains("secret") && !config.contains("remote"),
        "{config}"
    );
    assert!(!made.dir.join("hooks").exists());

    // The repository is as it was: the agent's change is in no commit, the branch did not move.
    assert_eq!(super::head(&wt).unwrap(), head);
    writable(&made.dir);
}

/// Brought up to date after the task's next commit, the view moves its branch and index in place: the same folder,
/// the new commit, and nothing left of the change that is now committed.
#[test]
fn a_view_brought_up_to_date_follows_the_next_commit_in_the_same_folder() {
    let (temp, dir, wt) = repo("view-next");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("a.txt"), "two\n").unwrap();
    let first = commit_all(&wt, "turn one", "test").unwrap().unwrap();
    let work = temp.join("work");
    copy_of(&wt, &first, &work);
    let at = temp.join("view");
    let made = view(&at, &wt, &work, "task/t1", &first).unwrap();
    use std::os::unix::fs::MetadataExt;
    let inode = std::fs::metadata(&at).unwrap().ino();

    // The next turn writes a file, Workroom commits it on the host, and the view follows.
    std::fs::write(work.join("c.txt"), "c\n").unwrap();
    std::fs::write(wt.join("c.txt"), "c\n").unwrap();
    let second = commit_all(&wt, "turn two", "test").unwrap().unwrap();
    // A branch the repository dropped goes from the view too.
    git(&dir, &["branch", "gone", "main"]).unwrap();
    view(&at, &wt, &work, "task/t1", &first).unwrap();
    assert!(
        in_sandbox(
            &made,
            &work,
            &["rev-parse", "--verify", "-q", "refs/heads/gone"]
        )
        .0 == 0
    );
    git(&dir, &["branch", "-D", "gone"]).unwrap();
    let again = view(&at, &wt, &work, "task/t1", &second).unwrap();
    assert_eq!(again, made);
    assert_eq!(std::fs::metadata(&at).unwrap().ino(), inode);
    let (_, out, _) = in_sandbox(&made, &work, &["status", "--porcelain"]);
    assert_eq!(out, "");
    let (_, out, _) = in_sandbox(&made, &work, &["rev-parse", "HEAD"]);
    assert_eq!(out.trim(), second);
    assert!(
        in_sandbox(
            &made,
            &work,
            &["rev-parse", "--verify", "-q", "refs/heads/gone"]
        )
        .0 != 0
    );
}

/// Odd names are refused before git is asked anything.
#[test]
fn a_view_needs_a_branch_and_a_commit_that_are_no_options() {
    let (temp, dir, _) = repo("view-names");
    let work = temp.join("work");
    for (branch, head) in [("", "abc"), ("-x", "abc"), ("main", ""), ("main", "--all")] {
        assert!(view(&temp.join("v"), &dir, &work, branch, head).is_err());
    }
    assert!(!temp.join("v").exists());
}
