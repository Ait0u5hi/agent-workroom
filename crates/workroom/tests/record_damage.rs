//! Damage that is easy to miss: bytes that are not text, a cut that a later append covers, numbers out of range.

mod common;
use common::*;

use ledger::json::Map;
use ledger::{NewEntry, Record};
use store::Store;

fn append_one(home: &std::path::Path) {
    let rec = Record::new(ledger(home));
    let mut store = Store::open(&home.join("workroom.db")).unwrap();
    let e = NewEntry {
        org: "tideline",
        actor: "workroom",
        action: "test.later",
        subject: "s",
        detail: Map::new(),
    };
    rec.append_at(e, 1_733_300_100, &mut store).unwrap();
}

#[test]
fn a_line_that_is_not_utf8_is_named_and_an_unreadable_file_is_an_error() {
    let home = demo_home("r1");
    let mut bytes = std::fs::read(ledger(&home)).unwrap();
    let at = bytes.windows(9).position(|w| w == b"task:TG-1").unwrap() + 9;
    bytes.insert(at, 0xff);
    std::fs::write(ledger(&home), &bytes).unwrap();
    let line = bytes[..at].iter().filter(|b| **b == b'\n').count() + 1;
    let r = verify(&home);
    assert!(r.stdout.contains("Entries in the file: 4"), "{}", r.stdout);
    assert!(
        r.stdout.contains(&format!(
            "  line {line} (entry #{line}): the content of this entry does not match"
        )),
        "{}",
        r.stdout
    );
    assert!(!r.stdout.contains("cut from the end"), "{}", r.stdout);
    assert_eq!(r.code, 3);
    // Without the database it is still not intact.
    std::fs::rename(home.join("workroom.db"), home.join("moved.db")).unwrap();
    let r = verify(&home);
    assert!(r.stdout.contains("TAMPERING FOUND"), "{}", r.stdout);
    // A folder where the file should be cannot be read: an error, not an empty record.
    let other = tmp("r1-dir");
    std::fs::create_dir_all(ledger(&other)).unwrap();
    let r = verify(&other);
    assert_eq!(r.code, 1, "{}", r.stdout);
    assert!(
        r.stderr.contains("cannot read the record file"),
        "{}",
        r.stderr
    );
    assert!(!r.stdout.contains("INTACT"), "{}", r.stdout);
}

#[test]
fn a_cut_tail_is_still_found_after_the_next_append() {
    let home = demo_home("r2");
    let mut ls = lines(&home);
    ls.pop();
    write_lines(&home, &ls);
    append_one(&home);
    let r = verify(&home);
    assert!(r.stdout.contains("TAMPERING FOUND"), "{}", r.stdout);
    assert!(
        r.stdout
            .contains("expected entry number 4 here but found 5"),
        "{}",
        r.stdout
    );
}

#[test]
fn a_huge_entry_number_is_reported_not_a_crash() {
    let home = demo_home("r3");
    let mut ls = lines(&home);
    ls[1] = ls[1].replace("\"seq\":2,", "\"seq\":9223372036854775807,");
    write_lines(&home, &ls);
    let r = verify(&home);
    assert_eq!(r.code, 3, "stdout: {}\nstderr: {}", r.stdout, r.stderr);
    assert!(
        r.stdout
            .contains("expected entry number 2 here but found 9223372036854775807"),
        "{}",
        r.stdout
    );
}

#[test]
fn an_append_after_a_lost_newline_starts_its_own_line() {
    let home = demo_home("r5");
    let text = std::fs::read_to_string(ledger(&home)).unwrap();
    std::fs::write(ledger(&home), text.trim_end_matches('\n')).unwrap();
    append_one(&home);
    let r = verify(&home);
    assert!(r.stdout.contains("RESULT: INTACT"), "{}", r.stdout);
    assert!(r.stdout.contains("Entries in the file: 5"), "{}", r.stdout);
}

#[test]
fn the_report_names_the_file_by_its_absolute_path() {
    let home = demo_home("r6");
    let parent = home.parent().unwrap();
    let rel = home.file_name().unwrap().to_str().unwrap();
    let o = std::process::Command::new(bin())
        .args(["record", "verify", "--home", rel])
        .current_dir(parent)
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    let want = format!("Record file: {}\n", ledger(&home).display());
    assert!(out.starts_with(&want), "wanted {want:?}, got {out}");
}

#[test]
fn a_line_changed_without_changing_its_hash_is_named() {
    let home = demo_home("r10");
    let mut ls = lines(&home);
    // A second "actor" before the real one: Python and this reader keep the last, so the hash still agrees, but
    // anyone reading the line sees Jonas first.
    ls[1] = ls[1].replacen("{\"action\"", "{\"actor\":\"person:jonas\",\"action\"", 1);
    write_lines(&home, &ls);
    let r = verify(&home);
    assert!(
        r.stdout
            .contains("  line 2 (entry #2): this line is not in the form Workroom writes"),
        "{}",
        r.stdout
    );
    assert_eq!(r.code, 3);
}
