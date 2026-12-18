//! Reading what changed, the diff, and a path put back.

use super::*;

#[test]
fn a_files_bytes_are_read_from_a_commit_and_only_a_plain_file_s() {
    let (_temp, dir, _wt) = repo("blobat");
    std::fs::create_dir(dir.join("pics")).unwrap();
    std::fs::write(
        dir.join("pics/dot.png"),
        [0x89u8, b'P', b'N', b'G', 0, 1, 2],
    )
    .unwrap();
    let head = commit_all(&dir, "pic", "test").unwrap().unwrap();
    assert_eq!(
        blob_at(&dir, &head, "pics/dot.png", 100),
        Some((vec![0x89, b'P', b'N', b'G', 0, 1, 2], false))
    );
    assert_eq!(
        blob_at(&dir, &head, "pics/dot.png", 3),
        Some((vec![0x89, b'P', b'N'], true))
    );
    assert_eq!(
        blob_at(&dir, &head, "pics", 100),
        None,
        "a folder is no file"
    );
    assert_eq!(blob_at(&dir, &head, "gone.txt", 100), None);
    assert_eq!(blob_at(&dir, &head, "../a.txt", 100), None);
    assert_eq!(
        blob_at(&dir, &head, "a.txt", 100),
        Some((b"one\n".to_vec(), false))
    );
}

#[test]
fn a_long_diff_is_cut_on_a_line_and_an_error_names_the_git_word() {
    let (_temp, dir, wt) = repo("capped");
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let big: String = (0..20_000).map(|i| format!("line {i}\n")).collect();
    std::fs::write(wt.join("big.txt"), big).unwrap();
    commit_all(&wt, "big", "agent").unwrap().unwrap();
    let d = diff(&wt, &base, 5_000).unwrap();
    assert!(d.cut && d.patch.len() <= 5_000 && d.patch.ends_with('\n'));
    assert_eq!(d.files.len(), 1);
    let why = git(&dir, &["-c", "user.name=x", "merge", "no-such-branch"]).unwrap_err();
    assert!(why.starts_with("git merge failed"), "{why}");
    assert!(branch_exists(&dir, "task/t1") && !branch_exists(&dir, "task/t2"));
}

#[test]
fn a_path_is_put_back_by_its_name_and_not_as_a_pattern() {
    let (_temp, dir, _) = repo("restore");
    // To git, the second name is a pattern that means the file a.txt, unless it is told to take names as they are.
    for name in ["b.txt", ":(top)a.txt"] {
        std::fs::write(dir.join(name), "from the agent\n").unwrap();
    }
    std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
    restore_path(&dir, ":(top)a.txt").unwrap();
    let text = std::fs::read_to_string(dir.join("a.txt")).unwrap();
    assert_eq!(text, "changed\n", "another file was put back");
    assert!(!dir.join(":(top)a.txt").exists(), "the new file was kept");
    restore_path(&dir, "a.txt").unwrap();
    let text = std::fs::read_to_string(dir.join("a.txt")).unwrap();
    assert_eq!(text, "one\n");
    assert!(dir.join("b.txt").exists());
}

#[test]
fn a_path_that_leaves_the_worktree_is_not_removed() {
    let (temp, dir, _) = repo("leave");
    let outside = temp.join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("mine.txt"), "mine\n").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("link")).unwrap();
    let full = outside.join("mine.txt");
    let up = format!(
        "../{}/mine.txt",
        outside.file_name().unwrap().to_string_lossy()
    );
    for path in ["link/mine.txt", &up, full.to_str().unwrap(), ""] {
        assert!(restore_path(&dir, path).is_err(), "{path:?} was taken");
    }
    assert!(full.exists());
}

#[test]
fn names_git_would_quote_come_as_they_are() {
    let (_temp, dir, wt) = repo("names");
    let odd = "caf\u{e9} \"one\"\ttwo.txt";
    std::fs::write(dir.join(odd), "first\n").unwrap();
    commit_all(&dir, "odd", "person").unwrap().unwrap();
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join(odd), "task\n").unwrap();
    std::fs::rename(wt.join("a.txt"), wt.join("moved.txt")).unwrap();
    commit_all(&wt, "task", "agent").unwrap().unwrap();
    let mut files = diff(&wt, &base, 1 << 20).unwrap().files;
    files.sort();
    let want = [("A", "moved.txt"), ("D", "a.txt"), ("M", odd)];
    assert_eq!(files, want.map(|(s, f)| (s.to_string(), f.to_string())));
    std::fs::write(dir.join(odd), "main\n").unwrap();
    commit_all(&dir, "main", "person").unwrap().unwrap();
    assert_eq!(
        merge_base_in(&wt, "main", "Update").unwrap(),
        Updated::Conflicts(vec![odd.to_string()])
    );
}

#[test]
fn new_content_is_listed_and_what_a_merge_brought_is_not() {
    let (_temp, dir, wt) = repo("changed");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    assert!(changed(&wt).unwrap().is_empty());
    std::fs::write(wt.join("a.txt"), "task\n").unwrap();
    commit_all(&wt, "task", "agent").unwrap().unwrap();
    for (name, text) in [("a.txt", "main\n"), ("main.txt", "from main\n")] {
        std::fs::write(dir.join(name), text).unwrap();
    }
    commit_all(&dir, "main", "person").unwrap().unwrap();
    assert!(matches!(
        merge_base_in(&wt, "main", "Update").unwrap(),
        Updated::Conflicts(_)
    ));
    std::fs::write(wt.join("a.txt"), "both\n").unwrap();
    std::fs::write(wt.join("caf\u{e9}.txt"), "new\n").unwrap();
    assert_eq!(changed(&wt).unwrap(), ["a.txt", "caf\u{e9}.txt"]);
}

#[test]
fn a_file_is_read_as_it_was_in_a_commit() {
    let (_temp, dir, _) = repo("at");
    std::os::unix::fs::symlink("a.txt", dir.join("link")).unwrap();
    let first = commit_all(&dir, "link", "person").unwrap().unwrap();
    std::fs::write(dir.join("a.txt"), "two\n").unwrap();
    commit_all(&dir, "two", "person").unwrap().unwrap();
    assert_eq!(file_at(&dir, &first, "a.txt", 100).unwrap(), "one\n");
    assert_eq!(file_at(&dir, &first, "link", 100), None);
    assert_eq!(file_at(&dir, &first, "gone", 100), None);
}
