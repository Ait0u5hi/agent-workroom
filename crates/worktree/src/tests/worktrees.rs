//! Worktrees and branches.

use super::*;

#[test]
fn a_branch_is_deleted_only_when_the_base_holds_it_and_no_worktree_has_it() {
    let (_temp, dir, wt) = repo("branchgone");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("b.txt"), "two\n").unwrap();
    let tip = commit_all(&wt, "work", "agent").unwrap().unwrap();
    assert!(
        !remove_branch_if_held(&dir, "task/t1", "main").unwrap(),
        "not while main lacks its commit"
    );
    merge(&dir, "main", &tip, "Merge task T1").unwrap();
    assert!(
        !remove_branch_if_held(&dir, "task/t1", "main").unwrap(),
        "not while a worktree has it checked out"
    );
    worktree_remove(&dir, &wt).unwrap();
    assert!(remove_branch_if_held(&dir, "task/t1", "main").unwrap());
    assert!(!branch_exists(&dir, "task/t1"));
    assert!(
        !remove_branch_if_held(&dir, "task/t1", "main").unwrap(),
        "a branch that is gone is not deleted again"
    );
    let d = diff_to(&dir, &parent(&dir, &tip).unwrap(), &tip, 1 << 20).unwrap();
    assert_eq!(
        d.files,
        vec![("A".to_string(), "b.txt".to_string())],
        "the change is still read in the project folder"
    );
    // A branch whose last commit main does not hold stays, worktree or not.
    worktree_add(&dir, &wt, "task/t2", "main").unwrap();
    std::fs::write(wt.join("c.txt"), "three\n").unwrap();
    commit_all(&wt, "more", "agent").unwrap().unwrap();
    worktree_remove(&dir, &wt).unwrap();
    assert!(!remove_branch_if_held(&dir, "task/t2", "main").unwrap());
    assert!(branch_exists(&dir, "task/t2"));
}

fn listed(dir: &Path) -> Vec<String> {
    git(dir, &["worktree", "list", "--porcelain"])
        .unwrap()
        .lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .map(str::to_string)
        .collect()
}

/// Only the worktrees in Workroom's own folder whose folder is gone are forgotten: a person's own worktree of the
/// project, on a disk that is not plugged in now, stays listed, as does a locked one of ours.
#[test]
fn only_workroom_s_own_missing_worktrees_are_pruned() {
    let (temp, dir, _wt) = repo("pruneown");
    let ours = temp.join("worktrees");
    let theirs = temp.join("elsewhere");
    std::fs::create_dir_all(&ours).unwrap();
    std::fs::create_dir_all(&theirs).unwrap();
    let (gone, kept, locked, persons) = (
        ours.join("t1"),
        ours.join("t2"),
        ours.join("t3"),
        theirs.join("mine"),
    );
    worktree_add(&dir, &gone, "task/t1", "main").unwrap();
    worktree_add(&dir, &kept, "task/t2", "main").unwrap();
    worktree_add(&dir, &locked, "task/t3", "main").unwrap();
    worktree_add(&dir, &persons, "mine", "main").unwrap();
    git(&dir, &["worktree", "lock", &locked.to_string_lossy()]).unwrap();
    for d in [&gone, &locked, &persons] {
        std::fs::remove_dir_all(d).unwrap();
    }
    assert_eq!(prune_under(&dir, &ours), 1);
    let now = listed(&dir);
    let has = |p: &Path| now.iter().any(|l| Path::new(l) == p);
    assert!(!has(&gone), "{now:?}");
    assert!(has(&kept) && has(&locked) && has(&persons), "{now:?}");
    // The branch of the one forgotten is free again: a worktree can have it.
    worktree_readd(&dir, &gone, "task/t1", "main").unwrap();
    assert!(is_worktree(&gone));
    assert!(
        listed(&dir).iter().any(|l| Path::new(l) == persons),
        "readd prunes only beside it"
    );
}

/// A worktree set aside is out of the repository at once (its branch free, git lists it no more), while its
/// files are still there under the other name, to be deleted after.
#[test]
fn a_worktree_set_aside_is_forgotten_and_its_files_kept_aside() {
    let (temp, dir, wt) = repo("setaside");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::create_dir_all(wt.join("node_modules/x")).unwrap();
    std::fs::write(wt.join("node_modules/x/i.js"), "1").unwrap();
    let aside = temp.join(".t1.removing-1");
    worktree_set_aside(&dir, &wt, &aside).unwrap();
    assert!(!wt.exists());
    assert!(aside.join("node_modules/x/i.js").is_file());
    assert!(!listed(&dir).iter().any(|l| Path::new(l) == wt));
    assert!(!is_worktree(&aside), "its .git points nowhere now");
    worktree_readd(&dir, &wt, "task/t1", "main").unwrap();
    assert!(is_worktree(&wt));
}

/// A folder that a removal left half done (its `.git` gone, or pointing nowhere) is no worktree; neither is a
/// folder inside the project.
#[test]
fn a_half_removed_folder_is_not_a_worktree() {
    let (_temp, dir, wt) = repo("halfgone");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    assert!(is_worktree(&wt) && is_worktree(&dir));
    std::fs::create_dir(dir.join("sub")).unwrap();
    assert!(!is_worktree(&dir.join("sub")));
    std::fs::write(wt.join(".git"), "gitdir: /nowhere/at/all\n").unwrap();
    assert!(!is_worktree(&wt));
    std::fs::remove_file(wt.join(".git")).unwrap();
    assert!(!is_worktree(&wt));
}

#[test]
fn a_check_copy_holds_the_commit_and_the_checks_own_build_output() {
    let (temp, dir, wt) = repo("checkcopy");
    std::fs::write(dir.join(".gitignore"), "target/\n").unwrap();
    commit_all(&dir, "ignore", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::create_dir_all(wt.join("src")).unwrap();
    std::fs::write(wt.join("src/lib.txt"), "work\n").unwrap();
    let first = commit_all(&wt, "work", "agent").unwrap().unwrap();
    // Left in the worktree and in no commit: an empty folder a tool made, an ignored build folder the agent
    // made, and a file written after the commit.
    std::fs::create_dir_all(wt.join("crates/.claude/.cc-writes")).unwrap();
    std::fs::create_dir_all(wt.join("target/debug")).unwrap();
    std::fs::write(wt.join("target/debug/planted"), "agent's\n").unwrap();
    std::fs::write(wt.join("late.txt"), "not committed\n").unwrap();
    let (copy, index) = (temp.join("copy"), temp.join("copy.index"));
    std::fs::create_dir(&copy).unwrap();
    check_copy(&wt, &first, &copy, &index).unwrap();
    assert_eq!(
        std::fs::read_to_string(copy.join("src/lib.txt")).unwrap(),
        "work\n"
    );
    assert!(copy.join("a.txt").is_file() && copy.join(".gitignore").is_file());
    for absent in ["crates", "target", "late.txt", ".git"] {
        assert!(!copy.join(absent).exists(), "{absent} came into the copy");
    }
    // The check builds, changes a tracked file and leaves a stray of its own.
    std::fs::create_dir_all(copy.join("target/debug")).unwrap();
    std::fs::write(copy.join("target/debug/built"), "check's\n").unwrap();
    std::fs::write(copy.join("a.txt"), "changed by the check\n").unwrap();
    std::fs::create_dir_all(copy.join("stray/empty")).unwrap();
    std::fs::write(copy.join("notes.txt"), "stray\n").unwrap();
    // The next commit: one file changed, one removed.
    std::fs::write(wt.join("src/lib.txt"), "more work\n").unwrap();
    std::fs::remove_file(wt.join("a.txt")).unwrap();
    std::fs::remove_file(wt.join("late.txt")).unwrap();
    let second = commit_all(&wt, "more", "agent").unwrap().unwrap();
    check_copy(&wt, &second, &copy, &index).unwrap();
    assert_eq!(
        std::fs::read_to_string(copy.join("src/lib.txt")).unwrap(),
        "more work\n"
    );
    assert!(
        !copy.join("a.txt").exists(),
        "a file the commit removed stays"
    );
    assert_eq!(
        std::fs::read_to_string(copy.join("target/debug/built")).unwrap(),
        "check's\n"
    );
    for absent in ["stray", "notes.txt", "late.txt", "target/debug/planted"] {
        assert!(!copy.join(absent).exists(), "{absent} is in the copy");
    }
    // Back to the first commit, as a check of it again would: the changed file is as committed.
    check_copy(&wt, &first, &copy, &index).unwrap();
    assert_eq!(
        std::fs::read_to_string(copy.join("a.txt")).unwrap(),
        "one\n"
    );
    assert!(check_copy(&wt, "no-such-commit", &copy, &index).is_err());
    assert!(check_copy(&wt, &first, Path::new("copy"), &index).is_err());
    // What the copy holds beside the commit's files: its build output, a folder ignored whole said once.
    std::fs::create_dir_all(copy.join("src/target")).unwrap();
    std::fs::write(copy.join("src/target/x"), "nested\n").unwrap();
    std::fs::write(copy.join("untracked.txt"), "not ignored\n").unwrap();
    let mut ignored = ignored_in_copy(&wt, &copy, &index).unwrap();
    ignored.sort();
    assert_eq!(ignored, ["src/target/", "target/"]);
}

/// Where a branch is checked out is asked in a way git 2.34 (Ubuntu 22.04) knows too: the project folder for its own
/// branch, the worktree for a task's, none for a branch no worktree has.
#[test]
fn where_a_branch_is_checked_out() {
    let (_temp, dir, wt) = repo("checkedout");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    git(&dir, &["branch", "spare", "main"]).unwrap();
    let canon = |p: Option<PathBuf>| p.map(|p| p.canonicalize().unwrap());
    assert_eq!(
        canon(checked_out_at(&dir, "main").unwrap()),
        Some(dir.canonicalize().unwrap())
    );
    assert_eq!(
        canon(checked_out_at(&dir, "task/t1").unwrap()),
        Some(wt.canonicalize().unwrap())
    );
    assert_eq!(checked_out_at(&dir, "spare").unwrap(), None);
    assert_eq!(checked_out_at(&dir, "not-there").unwrap(), None);
}
