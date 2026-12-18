//! `workroom record verify`: each kind of damage to a record is found and named in its own words.

mod common;
use common::*;

#[test]
fn an_untouched_record_is_intact() {
    let home = demo_home("w1");
    let r = verify(&home);
    assert!(
        r.stdout.contains("RESULT: INTACT"),
        "stdout: {}\nstderr: {}",
        r.stdout,
        r.stderr
    );
    assert!(
        r.stdout
            .contains("Entries in the file: 4    Entries Workroom wrote (anchor copy): 4"),
        "{}",
        r.stdout
    );
    assert_eq!(r.code, 0);
}

#[test]
fn an_edited_line_is_tampering_and_the_exit_code_says_so() {
    let home = demo_home("w2");
    edit_creator(&home);
    let r = verify(&home);
    assert!(
        r.stdout.contains("RESULT: TAMPERING FOUND"),
        "stdout: {}\nstderr: {}",
        r.stdout,
        r.stderr
    );
    assert!(!r.stdout.contains("RESULT: INTACT"), "{}", r.stdout);
    assert_eq!(r.code, 3);
}

#[test]
fn the_report_names_the_edited_line() {
    let home = demo_home("w3");
    let n = edit_creator(&home);
    let r = verify(&home);
    let want =
        format!("  line {n} (entry #{n}): the content of this entry does not match its own hash");
    assert!(
        r.stdout.contains(&want),
        "wanted {want:?} in:\n{}",
        r.stdout
    );
    // Only that line is named: the next one still follows from the hash the edited line carries.
    assert_eq!(r.stdout.matches("\n  line ").count(), 1, "{}", r.stdout);
}

#[test]
fn after_a_rehash_the_next_entry_does_not_follow() {
    let home = demo_home("w4");
    let n = edit_creator(&home);
    rehash_line(&home, n);
    let r = verify(&home);
    let want = format!(
        "  line {} (entry #{}): this entry does not follow from the entry before it",
        n + 1,
        n + 1
    );
    assert!(
        r.stdout.contains(&want),
        "wanted {want:?} in:\n{}",
        r.stdout
    );
    assert!(
        !r.stdout.contains("does not match its own hash"),
        "{}",
        r.stdout
    );
}

#[test]
fn the_anchor_copy_shows_the_entry_was_rewritten() {
    let home = demo_home("w5");
    let n = edit_creator(&home);
    rehash_line(&home, n);
    let r = verify(&home);
    let want = format!("  line {n} (entry #{n}): this entry was rewritten with a fresh hash: the anchor copy in the database holds");
    assert!(
        r.stdout.contains(&want),
        "wanted {want:?} in:\n{}",
        r.stdout
    );
    // The words come from the anchor copy in SQLite: with the database moved away they are not there.
    std::fs::rename(home.join("workroom.db"), home.join("moved.db")).unwrap();
    let _ = std::fs::remove_file(home.join("workroom.db-wal"));
    let _ = std::fs::remove_file(home.join("workroom.db-shm"));
    let r = verify(&home);
    assert!(
        !r.stdout.contains("rewritten with a fresh hash"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("Entries Workroom wrote (anchor copy): 0"),
        "{}",
        r.stdout
    );
}

#[test]
fn a_cut_tail_is_reported() {
    let home = demo_home("w6");
    let mut ls = lines(&home);
    ls.pop();
    write_lines(&home, &ls);
    let r = verify(&home);
    let want = "  line 4 (entry #4): the file ends after 3 entries but 4 were written: entries were cut from the end";
    assert!(r.stdout.contains(want), "wanted {want:?} in:\n{}", r.stdout);
    assert_eq!(r.code, 3);
}

#[test]
fn a_record_without_its_database_is_intact_by_the_chain_alone_and_says_so() {
    let home = demo_home("w-nodb");
    std::fs::remove_file(home.join("workroom.db")).unwrap();
    let r = verify(&home);
    assert!(
        r.stdout.contains("RESULT: INTACT, BY THE CHAIN ALONE")
            && r.stdout.contains("no anchor copy")
            && !r.stdout.contains("matches the anchor copy"),
        "{}",
        r.stdout
    );
}
