//! A plain folder that starts tracking.

use super::*;

#[test]
fn a_folder_tracked_from_scratch_leaves_the_systems_and_office_programs_leftovers_out() {
    let t = temp("clutter");
    let dir = t.join("notes");
    std::fs::create_dir(&dir).unwrap();
    for f in [
        "chapter.md",
        ".DS_Store",
        "._chapter.md",
        "Thumbs.db",
        "~$draft.docx",
        ".~lock.sheet.ods#",
        ".scan.pdf.icloud",
        "draft.docx",
    ] {
        std::fs::write(dir.join(f), "x").unwrap();
    }
    std::fs::create_dir(dir.join(".Trashes")).unwrap();
    std::fs::write(dir.join(".Trashes/old"), "x").unwrap();
    start_tracking(&dir, "first").unwrap();
    let files = git(&dir, &["ls-files"]).unwrap();
    assert_eq!(
        files.lines().collect::<Vec<_>>(),
        vec!["chapter.md", "draft.docx"],
        "{files}"
    );
    assert!(
        is_clutter("~$report.xlsx", false)
            && is_clutter(".Trashes", true)
            && !is_clutter(".Trashes", false)
    );
    assert!(
        !is_clutter("Thumbs.db.txt", false)
            && !is_clutter("$money.txt", false)
            && !is_clutter("._", true)
    );
}

#[test]
fn a_plain_folder_starts_tracking_with_one_commit_and_build_output_left_out() {
    let temp = temp("track");
    let dir = temp.join("notes");
    std::fs::create_dir_all(dir.join("node_modules/x")).unwrap();
    std::fs::write(dir.join("draft.md"), "words\n").unwrap();
    std::fs::write(dir.join("node_modules/x/i.js"), "1\n").unwrap();
    assert!(inspect(&dir).is_err());
    assert_eq!(can_start_tracking(&dir), Ok(()));
    let repo = start_tracking(&dir, "Start tracking").unwrap();
    assert_eq!(repo.branch, "main");
    let files = git(&dir, &["ls-tree", "-r", "--name-only", "HEAD"]).unwrap();
    assert_eq!(files.trim(), "draft.md");
    assert_eq!(
        uncommitted(&dir).unwrap(),
        0,
        "build output is excluded, not left over"
    );
    // Once it has a commit, it is a repository already and is not started again.
    assert!(can_start_tracking(&dir).unwrap_err().contains("already"));
    // An empty folder gets an empty first commit, so a task has one to start from.
    let empty = temp.join("empty");
    std::fs::create_dir(&empty).unwrap();
    assert_eq!(start_tracking(&empty, "Start").unwrap().branch, "main");
}

#[test]
fn a_folder_inside_a_repository_is_not_tracked_on_its_own() {
    let (_temp, dir, _) = repo("inside");
    let sub = dir.join("sub");
    std::fs::create_dir(&sub).unwrap();
    let why = can_start_tracking(&sub).unwrap_err();
    assert!(why.contains("inside the git repository"), "{why}");
    assert!(start_tracking(&sub, "x").is_err());
    assert!(!sub.join(".git").exists());
}
