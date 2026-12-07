//! Shared by the record tests: a home folder with a record written by the program's own append, and a way to run the
//! `workroom` binary.
#![allow(dead_code)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ledger::json::Map;
use ledger::{NewEntry, Record};
use store::Store;

pub fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_workroom"))
}

pub struct Run {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub fn workroom(args: &[&str], stdin: &str) -> Run {
    let mut child = Command::new(bin())
        .args(args)
        .env_remove("WORKROOM_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start workroom");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let o = child.wait_with_output().unwrap();
    Run {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).into(),
        stderr: String::from_utf8_lossy(&o.stderr).into(),
    }
}

/// A fresh folder under the system's temp folder, named for the test.
pub fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("record-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub fn ledger(home: &Path) -> PathBuf {
    home.join("record").join("ledger.ndjson")
}

/// A record of four entries, the second the task's creation by Maya.
pub fn demo_home(name: &str) -> PathBuf {
    let home = tmp(name);
    let rec = Record::new(ledger(&home));
    let mut store = Store::open(&home.join("workroom.db")).unwrap();
    let mut detail = Map::new();
    detail.insert(
        "title".into(),
        ledger::json::Value::Str("Harbor notes — café ☕".into()),
    );
    for (actor, action, subject) in [
        ("workroom", "org.loaded", "org:tideline"),
        ("person:maya", "task.created", "task:TG-1"),
        ("seat:reporter", "session.started", "task:TG-1"),
        ("seat:reporter", "task.submitted", "task:TG-1"),
    ] {
        let e = NewEntry {
            org: "tideline",
            actor,
            action,
            subject,
            detail: detail.clone(),
        };
        rec.append_at(e, 1_733_300_000, &mut store).unwrap();
    }
    home
}

pub fn lines(home: &Path) -> Vec<String> {
    std::fs::read_to_string(ledger(home))
        .unwrap()
        .lines()
        .map(String::from)
        .collect()
}

pub fn write_lines(home: &Path, lines: &[String]) {
    std::fs::write(
        ledger(home),
        lines.iter().map(|l| format!("{l}\n")).collect::<String>(),
    )
    .unwrap();
}

/// Make it look as if Jonas, not Maya, created the task. Returns the line number.
pub fn edit_creator(home: &Path) -> usize {
    let mut ls = lines(home);
    let n = ls
        .iter()
        .position(|l| l.contains("\"task.created\""))
        .unwrap();
    ls[n] = ls[n].replace("person:maya", "person:jonas");
    write_lines(home, &ls);
    n + 1
}

/// A cleverer forgery: the edited line's hash made again, so the line agrees with itself.
pub fn rehash_line(home: &Path, n: usize) {
    let mut ls = lines(home);
    let ledger::json::Value::Object(mut m) = ledger::json::parse(&ls[n - 1]).unwrap() else {
        panic!()
    };
    let h = ledger::entry_hash(&m).unwrap();
    m.insert("hash".into(), ledger::json::Value::Str(h));
    ls[n - 1] = ledger::chain::line(&m).unwrap();
    write_lines(home, &ls);
}

pub fn verify(home: &Path) -> Run {
    workroom(&["record", "verify", "--home", home.to_str().unwrap()], "")
}
