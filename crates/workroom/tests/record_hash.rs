//! `workroom record hash`, and a forgery made with it.

mod common;
use common::*;

const EXPECTED: &str = include_str!("../../ledger/tests/vectors/expected.jsonl");

#[test]
fn hash_gives_each_golden_lines_own_hash_and_entry_gives_the_line_back() {
    for line in EXPECTED.lines() {
        let stored = line.split("\"hash\":\"").nth(1).unwrap()[..64].to_string();
        let r = workroom(&["record", "hash"], line);
        assert_eq!(r.stdout, format!("{stored}\n"), "stderr: {}", r.stderr);
        assert_eq!(r.code, 0);
        // A wrong hash in the input is not used: the hash covers the entry without it.
        let wrong = line.replace(&stored, &"0".repeat(64));
        let r = workroom(&["record", "hash", "--entry"], &wrong);
        assert_eq!(r.stdout, format!("{line}\n"));
    }
}

#[test]
fn a_forgery_made_with_hash_is_caught_by_the_anchor_copy() {
    let home = demo_home("hash-forgery");
    let n = edit_creator(&home);
    let mut ls = lines(&home);
    let r = workroom(&["record", "hash", "--entry"], &ls[n - 1]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    ls[n - 1] = r.stdout.trim_end().to_string();
    write_lines(&home, &ls);
    let v = verify(&home);
    assert!(
        v.stdout.contains("rewritten with a fresh hash"),
        "{}",
        v.stdout
    );
    assert!(
        v.stdout
            .contains("does not follow from the entry before it"),
        "{}",
        v.stdout
    );
}

#[test]
fn hash_refuses_what_is_not_an_entry() {
    for bad in ["", "[1]", "{\"a\":NaN}", "{\"a\":\"\\ud800\"}"] {
        let r = workroom(&["record", "hash"], bad);
        assert_eq!(r.code, 1, "accepted {bad:?}: {}", r.stdout);
        assert!(r.stdout.is_empty());
    }
}
