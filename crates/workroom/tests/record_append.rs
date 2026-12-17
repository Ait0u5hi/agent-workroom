//! Append under the lock : four processes append 50 entries each at once to one record. The
//! entries must be numbered 1 to 200 with no gap, chain from `genesis`, and each be in the anchor copy.

mod common;
use common::*;
use std::process::Command;

use ledger::json::Map;
use ledger::{NewEntry, Record};
use store::Store;

const WRITERS: usize = 4;
const EACH: usize = 50;

/// Run as a child of `four_writers_at_once_leave_one_chain` only (WORKROOM_APPEND_CHILD names the home folder).
#[test]
fn append_child() {
    let Some(home) = std::env::var_os("WORKROOM_APPEND_CHILD") else {
        return;
    };
    let home = std::path::PathBuf::from(home);
    let rec = Record::new(ledger(&home));
    let mut store = Store::open(&home.join("workroom.db")).unwrap();
    let me = std::process::id().to_string();
    for _ in 0..EACH {
        let e = NewEntry {
            org: "o",
            actor: &me,
            action: "test.append",
            subject: "s",
            detail: Map::new(),
        };
        rec.append(e, &mut store).unwrap();
    }
}

#[test]
fn four_writers_at_once_leave_one_chain() {
    let home = tmp("append");
    // Make the database first, so the writers do not race to create it.
    drop(Store::open(&home.join("workroom.db")).unwrap());
    let exe = std::env::current_exe().unwrap();
    let kids: Vec<_> = (0..WRITERS)
        .map(|_| {
            Command::new(&exe)
                .args(["--exact", "append_child", "--test-threads", "1"])
                .env("WORKROOM_APPEND_CHILD", home.path())
                .spawn()
                .unwrap()
        })
        .collect();
    for mut k in kids {
        assert!(k.wait().unwrap().success());
    }
    let ls = lines(&home);
    assert_eq!(ls.len(), WRITERS * EACH);
    for (i, l) in ls.iter().enumerate() {
        assert!(
            l.starts_with("{\"action\":\"test.append\",\"actor\":"),
            "{l}"
        );
        assert!(
            l.contains(&format!(",\"seq\":{},", i + 1)),
            "line {} is {l}",
            i + 1
        );
    }
    let r = verify(&home);
    assert!(r.stdout.contains("RESULT: INTACT"), "{}", r.stdout);
    assert!(
        r.stdout.contains(&format!(
            "Entries Workroom wrote (anchor copy): {}",
            WRITERS * EACH
        )),
        "{}",
        r.stdout
    );
    let c = workroom(
        &[
            "record",
            "--ledger",
            ledger(&home).to_str().unwrap(),
            "verify-chain",
        ],
        "",
    );
    assert_eq!(
        c.stdout,
        format!("ledger: chain OK ({} events)\n", WRITERS * EACH),
        "{}",
        c.stderr
    );
}
