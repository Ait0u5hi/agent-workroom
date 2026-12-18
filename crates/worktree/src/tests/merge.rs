//! The merge into the project and the base into a task branch.

use super::*;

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
