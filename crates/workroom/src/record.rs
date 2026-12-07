//! `workroom record`: check the record.
//!
//!   workroom record verify [--home DIR] [--json]
//!                          check HOME/record/ledger.ndjson against itself and against the anchor copy in
//!                          HOME/workroom.db; exit 3 when anything does not fit
//!   workroom record [--ledger FILE] verify-chain
//!                          check the chain alone: exit 0 and the number of entries, or 1 and the first break
//!   workroom record rehash --in FILE
//!                          chain and hash entries that carry their own `ts`, print canonical lines
//!   workroom record hash [--entry]
//!                          an entry (one JSON object) on standard input: print its hash, or with --entry the
//!                          entry with that hash put in, as one canonical line

use std::io::Read;
use std::path::PathBuf;

use ledger::json::{self, Value};
use ledger::{chain, report};
use store::Store;

/// The outcome: exit code, standard output, standard error.
pub struct Out {
    pub code: u8,
    pub stdout: String,
    pub stderr: String,
}

fn ok(stdout: String) -> Out {
    Out {
        code: 0,
        stdout,
        stderr: String::new(),
    }
}

fn fail(code: u8, stderr: String) -> Out {
    Out {
        code,
        stdout: String::new(),
        stderr: stderr + "\n",
    }
}

struct Args {
    sub: Option<String>,
    ledger: Option<String>,
    home: Option<String>,
    infile: Option<String>,
    json: bool,
    entry: bool,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        sub: None,
        ledger: None,
        home: None,
        infile: None,
        json: false,
        entry: false,
    };
    let mut it = args.iter();
    while let Some(w) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match w.as_str() {
            "--ledger" => a.ledger = Some(value("--ledger")?),
            "--home" => a.home = Some(value("--home")?),
            "--in" => a.infile = Some(value("--in")?),
            "--json" => a.json = true,
            "--entry" => a.entry = true,
            s if s.starts_with('-') => return Err(format!("unknown option {s}")),
            s if a.sub.is_none() => a.sub = Some(s.to_string()),
            s => return Err(format!("unexpected word {s}")),
        }
    }
    Ok(a)
}

fn home(a: &Args) -> Result<PathBuf, String> {
    crate::home_folder(a.home.clone())
        .ok_or_else(|| "no home folder: give --home DIR or set WORKROOM_HOME".into())
}

/// Run `workroom record ARGS` with `stdin` as standard input.
pub fn run(args: &[String], stdin: &mut dyn Read) -> Out {
    let a = match parse_args(args) {
        Ok(a) => a,
        Err(e) => return fail(2, format!("workroom record: {e}")),
    };
    match a.sub.as_deref() {
        Some("rehash") => rehash(&a),
        Some("verify-chain") => verify_chain(&a),
        Some("verify") => verify(&a),
        Some("hash") => hash(&a, stdin),
        Some(s) => fail(2, format!("workroom record: unknown command {s}")),
        None => fail(2, "usage: workroom record rehash --in FILE | [--ledger FILE] verify-chain | verify [--home DIR] [--json] | hash [--entry]".into()),
    }
}

fn rehash(a: &Args) -> Out {
    let Some(path) = &a.infile else {
        return fail(2, "workroom record rehash: --in FILE is needed".into());
    };
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            return fail(
                1,
                format!("workroom record rehash: cannot read {path}: {e}"),
            )
        }
    };
    let mut events = Vec::new();
    for (n, l) in text.split('\n').enumerate() {
        if l.trim().is_empty() {
            continue;
        }
        match json::parse(l) {
            Ok(v) => events.push(v),
            Err(e) => return fail(1, format!("workroom record rehash: line {}: {e}", n + 1)),
        }
    }
    match chain::rehash(events) {
        Ok(evs) => {
            let mut out = String::new();
            for ev in &evs {
                match chain::line(ev) {
                    Ok(l) => {
                        out += &l;
                        out.push('\n');
                    }
                    Err(e) => return fail(1, format!("workroom record rehash: {e}")),
                }
            }
            ok(out)
        }
        Err(e) => fail(1, format!("workroom record rehash: {e}")),
    }
}

fn verify_chain(a: &Args) -> Out {
    let path = match &a.ledger {
        Some(p) => PathBuf::from(p),
        None => match home(a) {
            Ok(h) => h.join("record").join("ledger.ndjson"),
            Err(e) => return fail(2, format!("workroom record verify-chain: {e}")),
        },
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            return fail(
                1,
                format!(
                    "workroom record verify-chain: cannot read {}: {e}",
                    path.display()
                ),
            )
        }
    };
    match chain::verify_chain(&text) {
        Ok(n) => ok(format!("ledger: chain OK ({n} events)\n")),
        Err(e) => fail(1, format!("workroom record verify-chain: {e}")),
    }
}

fn verify(a: &Args) -> Out {
    let home = match home(a) {
        Ok(h) => h,
        Err(e) => return fail(2, format!("workroom record verify: {e}")),
    };
    let file = home.join("record").join("ledger.ndjson");
    let db = home.join("workroom.db");
    // The anchor copy is read when the database is there; without it the report checks the chain alone.
    // Held until the report is made: an append in progress finishes (line and anchor row) before this reads.
    let _lock = ledger::record::read_lock(&file);
    let anchors = if db.exists() {
        match Store::open_read_only(&db).and_then(|s| s.anchors()) {
            Ok(m) => Some(m),
            Err(e) => return fail(1, format!("workroom record verify: {e}")),
        }
    } else {
        None
    };
    let r = match report::verify(&file, anchors.as_ref()) {
        Ok(r) => r,
        Err(e) => return fail(1, format!("workroom record verify: {e}")),
    };
    let stdout = if a.json {
        report::json_text(&r)
    } else {
        report::text(&r)
    };
    Out {
        code: if r.ok { 0 } else { 3 },
        stdout,
        stderr: String::new(),
    }
}

fn hash(a: &Args, stdin: &mut dyn Read) -> Out {
    let mut text = String::new();
    if let Err(e) = stdin.read_to_string(&mut text) {
        return fail(
            1,
            format!("workroom record hash: cannot read standard input: {e}"),
        );
    }
    let mut m = match json::parse(text.trim()) {
        Ok(Value::Object(m)) => m,
        Ok(_) => {
            return fail(
                1,
                "workroom record hash: the entry must be a JSON object".into(),
            )
        }
        Err(e) => return fail(1, format!("workroom record hash: {e}")),
    };
    let h = match chain::entry_hash(&m) {
        Ok(h) => h,
        Err(e) => return fail(1, format!("workroom record hash: {e}")),
    };
    if !a.entry {
        return ok(h + "\n");
    }
    m.insert("hash".into(), Value::Str(h));
    match chain::line(&m) {
        Ok(l) => ok(l + "\n"),
        Err(e) => fail(1, format!("workroom record hash: {e}")),
    }
}
