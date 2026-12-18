//! Commits, and the build output left out of them.

use super::*;

#[test]
fn a_commits_parent_is_the_commit_it_was_made_on() {
    let (_temp, dir, _wt) = repo("parent");
    let first = head(&dir).unwrap();
    assert_eq!(parent(&dir, &first), None, "a first commit has none");
    std::fs::write(dir.join("b.txt"), "two\n").unwrap();
    let second = commit_all(&dir, "second", "test").unwrap().unwrap();
    assert_eq!(parent(&dir, &second), Some(first));
    assert_eq!(
        parent(&dir, "0000000000000000000000000000000000000000"),
        None
    );
    assert_eq!(parent(&dir, "not a commit"), None);
}

#[test]
fn a_commit_message_of_any_length_is_committed_whole() {
    let (_temp, dir, _wt) = repo("longmessage");
    // Longer than the one argument Linux takes (128 KiB): as `-m` it was refused, and the work stayed staged.
    let title = "a long title ".repeat(20_000).trim_end().to_string();
    let message = format!("Short subject\n\n{title}\n\nWorkroom item T1, turn 1.");
    std::fs::write(dir.join("b.txt"), "two\n").unwrap();
    let sha = commit_all(&dir, &message, "agent").unwrap().unwrap();
    let body = git(&dir, &["log", "-1", "--format=%B", &sha]).unwrap();
    assert_eq!(body.trim_end(), message.trim_end());
    assert_eq!(
        git(&dir, &["status", "--porcelain"]).unwrap(),
        "",
        "the work is committed"
    );
}

#[test]
fn build_output_is_left_out_of_a_commit_unless_the_project_tracks_it() {
    let (_temp, dir, _wt) = repo("build");
    std::fs::create_dir_all(dir.join("pkg/__pycache__")).unwrap();
    std::fs::write(dir.join("pkg/m.py"), "x = 1\n").unwrap();
    std::fs::write(dir.join("pkg/__pycache__/m.cpython-312.pyc"), "bytes").unwrap();
    std::fs::create_dir_all(dir.join("node_modules/left")).unwrap();
    std::fs::write(dir.join("node_modules/left/index.js"), "x").unwrap();
    // Not a Rust project: a top folder named target is the project's own.
    std::fs::create_dir_all(dir.join("target")).unwrap();
    std::fs::write(dir.join("target/notes.txt"), "kept").unwrap();
    let done = commit_work(&dir, "work", "agent").unwrap();
    assert_eq!(done.left_out, vec!["node_modules", "pkg/__pycache__"]);
    let files = git(&dir, &["ls-tree", "-r", "--name-only", "HEAD"]).unwrap();
    assert!(
        files.contains("pkg/m.py") && files.contains("target/notes.txt"),
        "{files}"
    );
    assert!(
        !files.contains("__pycache__") && !files.contains("node_modules"),
        "{files}"
    );
    // What was left out is still in the worktree.
    assert!(dir.join("pkg/__pycache__/m.cpython-312.pyc").is_file());

    // In a Rust project the top target folder is build output.
    std::fs::write(dir.join("Cargo.toml"), "[package]\n").unwrap();
    std::fs::create_dir_all(dir.join("target/debug")).unwrap();
    std::fs::write(dir.join("target/debug/app"), "bin").unwrap();
    let done = commit_work(&dir, "rust", "agent").unwrap();
    // target/ already holds a tracked file, so it is the project's own and stays.
    assert!(
        done.left_out.iter().all(|f| f != "target"),
        "{:?}",
        done.left_out
    );
    assert!(git(&dir, &["ls-tree", "-r", "--name-only", "HEAD"])
        .unwrap()
        .contains("target/debug/app"));
}

#[test]
fn build_output_left_out_of_commits_is_not_work_left_in_a_worktree() {
    let (_temp, dir, _wt) = repo("leftover");
    std::fs::create_dir_all(dir.join("pkg/__pycache__")).unwrap();
    std::fs::write(dir.join("pkg/m.py"), "x = 1\n").unwrap();
    commit_all(&dir, "pkg", "test").unwrap().unwrap();
    // What a test run leaves: never committed, and made again by the next one.
    std::fs::write(dir.join("pkg/__pycache__/m.cpython-312.pyc"), "b").unwrap();
    std::fs::create_dir_all(dir.join(".pytest_cache/v")).unwrap();
    std::fs::write(dir.join(".pytest_cache/v/x"), "b").unwrap();
    assert_eq!(uncommitted(&dir).unwrap(), 2);
    assert_eq!(uncommitted_work(&dir).unwrap(), 0);
    // A file of anyone's is work, beside the build output.
    std::fs::write(dir.join("by-hand.txt"), "mine").unwrap();
    assert_eq!(uncommitted_work(&dir).unwrap(), 1);
    std::fs::remove_file(dir.join("by-hand.txt")).unwrap();
    // A build folder the project tracks is its own: a change in it is work.
    std::fs::create_dir_all(dir.join("node_modules")).unwrap();
    std::fs::write(dir.join("node_modules/vendored.js"), "one").unwrap();
    git(&dir, &["add", "node_modules"]).unwrap();
    git(
        &dir,
        &[
            "-c",
            "user.name=p",
            "-c",
            "user.email=p@example.invalid",
            "commit",
            "-q",
            "-m",
            "vendor",
        ],
    )
    .unwrap();
    std::fs::write(dir.join("node_modules/vendored.js"), "two").unwrap();
    std::fs::write(dir.join("node_modules/new.js"), "new").unwrap();
    assert_eq!(uncommitted_work(&dir).unwrap(), 2);
}

#[test]
fn a_tracked_build_folder_is_the_projects_own_and_is_committed() {
    let (_temp, dir, _wt) = repo("tracked");
    std::fs::create_dir_all(dir.join("node_modules")).unwrap();
    std::fs::write(dir.join("node_modules/vendored.js"), "one").unwrap();
    // The person vendors it on purpose, with git of their own.
    git(&dir, &["add", "-A"]).unwrap();
    git(
        &dir,
        &[
            "-c",
            "user.name=p",
            "-c",
            "user.email=p@example.invalid",
            "commit",
            "-q",
            "-m",
            "vendor",
        ],
    )
    .unwrap();
    std::fs::write(dir.join("node_modules/more.js"), "two").unwrap();
    let done = commit_work(&dir, "more", "agent").unwrap();
    assert!(done.left_out.is_empty() && done.commit.is_some());
    assert!(git(&dir, &["ls-tree", "-r", "--name-only", "HEAD"])
        .unwrap()
        .contains("node_modules/more.js"));
    // Nothing but build output: no commit, and the folder is named.
    std::fs::create_dir_all(dir.join("__pycache__")).unwrap();
    std::fs::write(dir.join("__pycache__/x.pyc"), "b").unwrap();
    assert_eq!(
        commit_work(&dir, "only cache", "agent").unwrap(),
        Committed {
            commit: None,
            left_out: vec!["__pycache__".into()]
        }
    );
}
