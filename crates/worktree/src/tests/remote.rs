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
