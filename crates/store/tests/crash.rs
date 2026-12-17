//! A stop in the middle of an append: the next append finishes or cuts the line Workroom was writing, and touches
//! nothing else.

use std::fs;
use std::path::{Path, PathBuf};

use ledger::json::{Map, Value};
use ledger::report::verify;
use ledger::{AnchorCopy, Intent, NewEntry, Record};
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
    let dir = std::env::temp_dir().join(format!("store-crash-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("record")).unwrap();
    Place {
        file: dir.join("record").join("ledger.ndjson"),
        db: dir.join("workroom.db"),
        dir,
    }
}

fn entry(action: &str) -> NewEntry<'_> {
    NewEntry {
        org: "local",
        actor: "test",
        action,
        subject: "s",
        detail: Map::new(),
    }
}

/// Three entries written as usual, and the third's line and hash.
fn three(p: &Place) -> (Store, Intent) {
    let mut s = Store::open(&p.db).unwrap();
    let r = Record::new(&p.file);
    for a in ["one", "two", "three"] {
        r.append(entry(a), &mut s).unwrap();
    }
    let text = fs::read_to_string(&p.file).unwrap();
    let line = text.lines().nth(2).unwrap().to_string();
    let hash = match ledger::json::parse(&line).unwrap() {
        Value::Object(m) => m.get("hash").and_then(Value::as_str).unwrap().to_string(),
        _ => unreachable!(),
    };
    (s, Intent { seq: 3, hash, line })
}

/// Put the database back as it was while entry 3 was being written: intended, not anchored.
fn as_if_stopped_while_writing(p: &Place, s: &mut Store, i: &Intent) {
    rusqlite::Connection::open(&p.db)
        .unwrap()
        .execute("DELETE FROM ledger_index WHERE seq = 3", [])
        .unwrap();
    s.intend(i).unwrap();
}

fn report(p: &Place) -> ledger::report::Report {
    let anchors = Store::open_read_only(&p.db).unwrap().anchors().unwrap();
    verify(&p.file, Some(&anchors)).unwrap()
}

fn actions(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|l| match ledger::json::parse(l).unwrap() {
            Value::Object(m) => m.get("action").and_then(Value::as_str).unwrap().to_string(),
            _ => unreachable!(),
        })
        .collect()
}

fn repair_of(path: &Path) -> Map {
    let text = fs::read_to_string(path).unwrap();
    for l in text.lines() {
        if let Value::Object(m) = ledger::json::parse(l).unwrap() {
            if m.get("action").and_then(Value::as_str) == Some("record.repair") {
                if let Some(Value::Object(d)) = m.get("detail") {
                    return d.clone();
                }
            }
        }
    }
    panic!("no record.repair entry");
}

fn cut_to(p: &Place, keep: usize, tail: &[u8]) -> Vec<u8> {
    let text = fs::read(&p.file).unwrap();
    let start = text.len() - text.split(|b| *b == b'\n').nth(2).unwrap().len() - 1;
    let mut cut = text[..start + keep].to_vec();
    cut.extend_from_slice(tail);
    fs::write(&p.file, &cut).unwrap();
    cut[start..].to_vec()
}

#[test]
fn a_line_cut_short_is_cut_from_the_record_and_kept_beside_it() {
    for zeros in [0usize, 200] {
        let p = place(&format!("torn-{zeros}"));
        let (mut s, i) = three(&p);
        as_if_stopped_while_writing(&p, &mut s, &i);
        let torn = cut_to(&p, i.line.len() / 2, &vec![0u8; zeros]);
        assert!(!report(&p).ok, "a cut-short line shows before the repair");
        Record::new(&p.file).append(entry("four"), &mut s).unwrap();
        let r = report(&p);
        assert!(r.ok, "{:?}", r.problems);
        assert_eq!(actions(&p.file), ["one", "two", "record.repair", "four"]);
        assert_eq!(
            fs::read(p.dir.join("record").join("ledger.ndjson.cut-3")).unwrap(),
            torn
        );
        let d = repair_of(&p.file);
        assert_eq!(
            d.get("cut_bytes"),
            Some(&Value::Int(torn.len().to_string()))
        );
        assert_eq!(d.get("entry"), Some(&Value::Int("3".into())));
        assert_eq!(s.intended().unwrap(), None);
    }
}

#[test]
fn a_whole_line_whose_hash_was_not_copied_yet_is_anchored() {
    for newline in [true, false] {
        let p = place(&format!("whole-{newline}"));
        let (mut s, i) = three(&p);
        as_if_stopped_while_writing(&p, &mut s, &i);
        if !newline {
            cut_to(&p, i.line.len(), b"");
        }
        assert!(
            !report(&p).ok,
            "an entry the anchor copy does not know shows before the repair"
        );
        Record::new(&p.file).append(entry("four"), &mut s).unwrap();
        let r = report(&p);
        assert!(r.ok, "{:?}", r.problems);
        assert_eq!(
            actions(&p.file),
            ["one", "two", "three", "record.repair", "four"]
        );
        assert_eq!(s.intended().unwrap(), None);
    }
}

#[test]
fn a_line_that_never_reached_the_file_leaves_no_trace() {
    let p = place("never");
    let (mut s, _) = three(&p);
    s.intend(&Intent {
        seq: 4,
        hash: "h".into(),
        line: "{\"seq\":4}".into(),
    })
    .unwrap();
    Record::new(&p.file).append(entry("four"), &mut s).unwrap();
    assert!(report(&p).ok);
    assert_eq!(actions(&p.file), ["one", "two", "three", "four"]);
    assert_eq!(s.intended().unwrap(), None);
}

#[test]
fn a_line_workroom_did_not_mean_to_write_is_never_taken_in() {
    // Entry 3 rewritten by hand with a hash of its own: whole, well chained, and not the line that was intended.
    let p = place("forged");
    let (mut s, i) = three(&p);
    as_if_stopped_while_writing(&p, &mut s, &i);
    let text = fs::read_to_string(&p.file).unwrap();
    let mut m = match ledger::json::parse(text.lines().nth(2).unwrap()).unwrap() {
        Value::Object(m) => m,
        _ => unreachable!(),
    };
    m.insert("action".into(), Value::Str("forged".into()));
    m.insert("hash".into(), Value::Str(ledger::entry_hash(&m).unwrap()));
    let forged = ledger::chain::line(&m).unwrap();
    let head: String = text.lines().take(2).map(|l| format!("{l}\n")).collect();
    fs::write(&p.file, format!("{head}{forged}\n")).unwrap();
    Record::new(&p.file).append(entry("four"), &mut s).unwrap();
    let r = report(&p);
    assert!(!r.ok);
    assert!(r
        .problems
        .iter()
        .any(|x| x.line == 3 && x.problem.contains("not known to the anchor copy")));
    assert!(!actions(&p.file).contains(&"record.repair".to_string()));

    // And a cut-short line that is not the start of the intended one stays where it is.
    let p = place("other-bytes");
    let (mut s, i) = three(&p);
    as_if_stopped_while_writing(&p, &mut s, &i);
    cut_to(&p, 0, b"{\"seq\":3,\"action\":\"someone else");
    Record::new(&p.file).append(entry("four"), &mut s).unwrap();
    assert!(!report(&p).ok);
    assert!(fs::read_to_string(&p.file)
        .unwrap()
        .contains("someone else"));
    assert!(!p.dir.join("record").join("ledger.ndjson.cut-3").exists());
}

#[test]
fn damage_before_the_last_line_is_left_for_verify() {
    let p = place("middle");
    let (mut s, i) = three(&p);
    as_if_stopped_while_writing(&p, &mut s, &i);
    let text = fs::read_to_string(&p.file).unwrap();
    fs::write(&p.file, text.replacen("\"one\"", "\"uno\"", 1)).unwrap();
    cut_to(&p, i.line.len() / 2, b"");
    let before = fs::read(&p.file).unwrap();
    // The cut-short line is the one Workroom was writing, so it goes; the changed first entry stays, and shows.
    Record::new(&p.file).append(entry("four"), &mut s).unwrap();
    let r = report(&p);
    assert!(!r.ok);
    assert!(
        r.problems.iter().all(|x| x.line == 1 || x.line == 2),
        "{:?}",
        r.problems
    );
    assert!(fs::read_to_string(&p.file)
        .unwrap()
        .starts_with(std::str::from_utf8(&before[..20]).unwrap()));
}
