//! The remote branch a base follows.

use super::*;

#[test]
fn a_branch_is_pushed_to_the_remote_the_base_follows_else_origin_and_its_sign_in_is_not_shown() {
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

/// A project, its origin, and a seed that pushes `n` more commits each call (one file each), for the fast-forward tests.
fn behind_by(name: &str) -> (Temp, PathBuf, PathBuf, Upstream, impl Fn(&str)) {
    let (temp, seed, _wt) = repo(name);
    let origin = temp.join("origin.git");
    let o = origin.display().to_string();
    git(&temp, &["init", "-q", "--bare", "-b", "main", &o]).unwrap();
    git(&seed, &["push", "-q", &o, "main"]).unwrap();
    let project = temp.join("clone");
    git(&temp, &["clone", "-q", &o, &project.display().to_string()]).unwrap();
    let up = upstream_of(&project, "main").unwrap();
    let s = seed.clone();
    let push = move |file: &str| {
        std::fs::write(s.join(file), format!("{file} from origin\n")).unwrap();
        commit_all(&s, "more", "test").unwrap().unwrap();
        git(&s, &["push", "-q", &o, "main"]).unwrap();
    };
    (temp, seed, project, up, push)
}

#[test]
fn the_base_moves_forward_to_its_remote_branch_with_its_files() {
    let (_temp, seed, project, up, push) = behind_by("ffcheckedout");
    assert_eq!(
        fast_forward(&project, "main", &up).unwrap(),
        FastForward::UpToDate
    );
    push("a.txt");
    push("b.txt");
    fetch_upstream(&project, &up, std::time::Duration::from_secs(20)).unwrap();
    // A change of the person's that the new commits do not touch stays, as git pull keeps it.
    std::fs::write(project.join("mine.txt"), "mine\n").unwrap();
    let from = head_of(&project, "main").unwrap();
    let to = head_of(&seed, "main").unwrap();
    assert_eq!(
        fast_forward(&project, "main", &up).unwrap(),
        FastForward::Moved {
            from,
            to: to.clone(),
            count: 2
        }
    );
    assert_eq!(head_of(&project, "main").unwrap(), to);
    assert_eq!(
        std::fs::read_to_string(project.join("b.txt")).unwrap(),
        "b.txt from origin\n",
        "the files came along"
    );
    assert_eq!(
        std::fs::read_to_string(project.join("mine.txt")).unwrap(),
        "mine\n"
    );
    assert_eq!(
        git(&project, &["status", "--porcelain"]).unwrap().trim(),
        "?? mine.txt"
    );
}

#[test]
fn a_base_no_worktree_has_moves_as_a_branch() {
    let (_temp, seed, project, up, push) = behind_by("ffbranch");
    git(&project, &["checkout", "-q", "-b", "elsewhere"]).unwrap();
    push("fresh.txt");
    fetch_upstream(&project, &up, std::time::Duration::from_secs(20)).unwrap();
    assert!(matches!(
        fast_forward(&project, "main", &up).unwrap(),
        FastForward::Moved { count: 1, .. }
    ));
    assert_eq!(
        head_of(&project, "main").unwrap(),
        head_of(&seed, "main").unwrap()
    );
    assert!(
        !project.join("fresh.txt").exists(),
        "the checked-out branch's files are not touched"
    );
}

#[test]
fn a_base_is_not_moved_where_something_would_be_lost() {
    let (_temp, _seed, project, up, push) = behind_by("ffrefused");
    push("a.txt");
    fetch_upstream(&project, &up, std::time::Duration::from_secs(20)).unwrap();
    let mine = head_of(&project, "main").unwrap();
    // A change not committed that the new commit would overwrite.
    std::fs::write(project.join("a.txt"), "the person's own\n").unwrap();
    let why = fast_forward(&project, "main", &up).unwrap_err();
    assert!(why.contains("git would not move it"), "{why}");
    assert_eq!(head_of(&project, "main").unwrap(), mine);
    assert_eq!(
        std::fs::read_to_string(project.join("a.txt")).unwrap(),
        "the person's own\n"
    );
    std::fs::remove_file(project.join("a.txt")).unwrap();
    // A rebase on it that is not finished.
    let rebase = project.join(".git/rebase-merge");
    std::fs::create_dir_all(&rebase).unwrap();
    std::fs::write(rebase.join("head-name"), "refs/heads/main\n").unwrap();
    let why = fast_forward(&project, "main", &up).unwrap_err();
    assert!(why.contains("rebase on main is not finished"), "{why}");
    std::fs::remove_dir_all(&rebase).unwrap();
    // Commits of its own the remote lacks.
    std::fs::write(project.join("own.txt"), "own\n").unwrap();
    commit_all(&project, "own", "test").unwrap().unwrap();
    let mine = head_of(&project, "main").unwrap();
    let why = fast_forward(&project, "main", &up).unwrap_err();
    assert!(
        why.contains("main has 1 commit of its own that origin/main does not have"),
        "{why}"
    );
    assert_eq!(head_of(&project, "main").unwrap(), mine);
}

#[test]
fn a_base_ahead_of_its_remote_with_nothing_to_bring_in_is_up_to_date() {
    let (_temp, _seed, project, up, _push) = behind_by("ffahead");
    std::fs::write(project.join("own.txt"), "own\n").unwrap();
    commit_all(&project, "own", "test").unwrap().unwrap();
    let mine = head_of(&project, "main").unwrap();
    assert_eq!(
        fast_forward(&project, "main", &up).unwrap(),
        FastForward::UpToDate
    );
    assert_eq!(
        bring_up_to_date(&project, "main", &up).unwrap(),
        FastForward::UpToDate
    );
    assert_eq!(head_of(&project, "main").unwrap(), mine);
}

#[test]
fn a_base_with_commits_of_its_own_gets_its_remote_merged_in_and_keeps_them() {
    let (_temp, seed, project, up, push) = behind_by("ffmerge");
    // Work finished here (a task merged into main) that the remote has not got yet, and two commits on the remote.
    std::fs::write(project.join("own.txt"), "own\n").unwrap();
    commit_all(&project, "own", "test").unwrap().unwrap();
    push("a.txt");
    push("b.txt");
    fetch_upstream(&project, &up, std::time::Duration::from_secs(20)).unwrap();
    let mine = head_of(&project, "main").unwrap();
    let theirs = head_of(&seed, "main").unwrap();
    let got = bring_up_to_date(&project, "main", &up).unwrap();
    let FastForward::Merged {
        from,
        to,
        count,
        own,
    } = got
    else {
        panic!("not merged: {got:?}");
    };
    assert_eq!((from.as_str(), count, own), (mine.as_str(), 2, 1));
    assert_eq!(head_of(&project, "main").unwrap(), to);
    let parents = git(&project, &["rev-list", "--parents", "-n", "1", &to]).unwrap();
    assert_eq!(
        parents.split_whitespace().skip(1).collect::<Vec<_>>(),
        vec![mine.as_str(), theirs.as_str()],
        "a merge commit: the base's own commit first, the remote's second"
    );
    assert!(git(&project, &["log", "-1", "--format=%s", &to])
        .unwrap()
        .contains("Merge origin/main into main"));
    assert_eq!(behind_upstream(&project, "main", &up).unwrap(), 0);
    assert_eq!(
        std::fs::read_to_string(project.join("b.txt")).unwrap(),
        "b.txt from origin\n"
    );
    assert_eq!(
        std::fs::read_to_string(project.join("own.txt")).unwrap(),
        "own\n"
    );
    assert_eq!(
        git(&project, &["status", "--porcelain"]).unwrap().trim(),
        ""
    );
    assert_eq!(
        bring_up_to_date(&project, "main", &up).unwrap(),
        FastForward::UpToDate
    );
}

#[test]
fn a_merge_of_the_remote_that_conflicts_is_taken_back() {
    let (_temp, _seed, project, up, push) = behind_by("ffconflict");
    std::fs::write(project.join("a.txt"), "the base's own a\n").unwrap();
    commit_all(&project, "own a", "test").unwrap().unwrap();
    push("a.txt");
    fetch_upstream(&project, &up, std::time::Duration::from_secs(20)).unwrap();
    let mine = head_of(&project, "main").unwrap();
    let why = bring_up_to_date(&project, "main", &up).unwrap_err();
    assert!(
        why.contains("main has 1 commit of its own that origin/main does not have"),
        "{why}"
    );
    assert!(
        why.contains("origin/main conflicts with main in: a.txt"),
        "{why}"
    );
    assert_eq!(head_of(&project, "main").unwrap(), mine);
    assert_eq!(
        git(&project, &["status", "--porcelain"]).unwrap().trim(),
        ""
    );
    assert!(
        merge_head(&project).is_none(),
        "no merge is left in progress"
    );
    // A change not committed in the way of the merge is said, and nothing is tried.
    std::fs::write(project.join("a.txt"), "edited, not committed\n").unwrap();
    let why = bring_up_to_date(&project, "main", &up).unwrap_err();
    assert!(
        why.contains("changes that are in no commit") && why.contains("Then press Update again"),
        "{why}"
    );
    assert_eq!(
        std::fs::read_to_string(project.join("a.txt")).unwrap(),
        "edited, not committed\n"
    );
}
