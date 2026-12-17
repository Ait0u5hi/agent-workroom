//! A record check that goes on from the last one gives what a check of the whole record gives, whatever was changed
//! in between: only an append that leaves every earlier byte and anchor as it was is worked out alone.

use std::fs;
use std::path::PathBuf;

use ledger::json::Map;
use ledger::report::{verify, verify_since, Checked, Since};
use ledger::{NewEntry, Record};
use store::Store;

struct Place {
    dir: PathBuf,
    file: PathBuf,
    db: PathBuf,
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn place(name: &str) -> Place {
    let dir = std::env::temp_dir().join(format!("store-since-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("record")).unwrap();
    Place {
        file: dir.join("record").join("ledger.ndjson"),
        db: dir.join("workroom.db"),
        dir,
    }
}

fn append(p: &Place, actions: &[&str]) {
    let mut s = Store::open(&p.db).unwrap();
    let r = Record::new(&p.file);
    for a in actions {
        let e = NewEntry {
            org: "local",
            actor: "test",
            action: a,
            subject: "s",
            detail: Map::new(),
        };
        r.append(e, &mut s).unwrap();
    }
}

fn check(p: &Place, since: Option<&Checked>) -> Since {
    let anchors = Store::open_read_only(&p.db).unwrap().anchors().unwrap();
    let s = verify_since(&p.file, Some(&anchors), since).unwrap();
    assert_eq!(
        s.report,
        verify(&p.file, Some(&anchors)).unwrap(),
        "the same report as a check of the whole record"
    );
    s
}

/// A record of three entries, checked once.
fn checked(name: &str) -> (Place, Checked) {
    let p = place(name);
    append(&p, &["one", "two", "three"]);
    let first = check(&p, None);
    assert!(first.report.ok && first.whole);
    let c = first
        .checked
        .expect("an intact record is kept to go on from");
    assert_eq!(c.entries(), 3);
    (p, c)
}

#[test]
fn entries_added_since_are_the_only_ones_worked_out() {
    let (p, c) = checked("added");
    append(&p, &["four", "five"]);
    let s = check(&p, Some(&c));
    assert!(s.report.ok && !s.whole && s.report.entries == 5);
    let c2 = s.checked.unwrap();
    let again = check(&p, Some(&c2));
    assert!(
        again.report.ok && !again.whole && again.report.entries == 5,
        "nothing added: nothing worked out"
    );
}

#[test]
fn an_earlier_line_changed_is_found_by_a_check_of_everything() {
    let (p, c) = checked("edited");
    append(&p, &["four"]);
    let text = fs::read_to_string(&p.file).unwrap();
    // The same size, so only the bytes say it.
    fs::write(&p.file, text.replacen("\"two\"", "\"twx\"", 1)).unwrap();
    let s = check(&p, Some(&c));
    assert!(
        s.whole && !s.report.ok && s.checked.is_none(),
        "{:?}",
        s.report.problems
    );
    assert_eq!(s.report.problems[0].line, 2);
}

#[test]
fn an_earlier_anchor_changed_is_found_by_a_check_of_everything() {
    let (p, c) = checked("anchor");
    append(&p, &["four"]);
    let db = rusqlite::Connection::open(&p.db).unwrap();
    db.execute(
        // Its first character made another, whatever it was (a fixed one would be no change one time in 16).
        "UPDATE ledger_index SET hash = (CASE WHEN substr(hash, 1, 1) = '0' THEN '1' ELSE '0' END) || substr(hash, 2) WHERE seq = 1",
        [],
    )
    .unwrap();
    drop(db);
    let s = check(&p, Some(&c));
    assert!(s.whole && !s.report.ok, "{:?}", s.report.problems);
    assert!(s.report.problems[0].problem.contains("anchor copy"));
}

#[test]
fn a_record_cut_shorter_is_found() {
    let (p, c) = checked("cut");
    let text = fs::read_to_string(&p.file).unwrap();
    let two: String = text.lines().take(2).map(|l| format!("{l}\n")).collect();
    fs::write(&p.file, two).unwrap();
    let s = check(&p, Some(&c));
    assert!(s.whole && !s.report.ok && s.report.problems[0].problem.contains("cut from the end"));
}

#[test]
fn a_line_added_by_hand_after_the_last_check_is_found() {
    let (p, c) = checked("forged");
    let text = fs::read_to_string(&p.file).unwrap();
    let last = text.lines().last().unwrap().to_string();
    fs::write(
        &p.file,
        format!("{text}{}\n", last.replace("\"seq\":3", "\"seq\":4")),
    )
    .unwrap();
    let s = check(&p, Some(&c));
    assert!(
        !s.whole && !s.report.ok && s.checked.is_none(),
        "{:?}",
        s.report.problems
    );
    assert_eq!(s.report.problems[0].line, 4);
    // Taken out again, the record checks out, from the check that was kept.
    fs::write(&p.file, text).unwrap();
    let s = check(&p, Some(&c));
    assert!(s.report.ok && !s.whole);
}
