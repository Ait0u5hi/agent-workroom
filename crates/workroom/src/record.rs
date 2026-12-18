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
//!   workroom record decide [--home DIR] --actor WHO --area AREA --option A --option B [...] --choice A
//!                          --reason TEXT --tier 1|2|3 --reversible yes|no [--reverses SEQ]
//!                          append one decision entry (`ledger::decision`); print it
//!   workroom record decisions [--home DIR] [--json]
//!                          the weekly count of picks and reversals per area; exit 3 when the chain does not
//!                          verify, so a damaged record is never counted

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
    actor: Option<String>,
    area: Option<String>,
    options: Vec<String>,
    choice: Option<String>,
    reason: Option<String>,
    tier: Option<String>,
    reversible: Option<String>,
    reverses: Option<String>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        sub: None,
        ledger: None,
        home: None,
        infile: None,
        json: false,
        entry: false,
        actor: None,
        area: None,
        options: Vec::new(),
        choice: None,
        reason: None,
        tier: None,
        reversible: None,
        reverses: None,
    };
    let mut words = crate::cmdline::Words::new(args);
    while let Some(w) = words.next() {
        match w {
            "--ledger" => a.ledger = Some(words.value(w)?),
            "--home" => a.home = Some(words.value(w)?),
            "--in" => a.infile = Some(words.value(w)?),
            "--json" => a.json = true,
            "--entry" => a.entry = true,
            "--actor" => a.actor = Some(words.value(w)?),
            "--area" => a.area = Some(words.value(w)?),
            "--option" => a.options.push(words.value(w)?),
            "--choice" => a.choice = Some(words.value(w)?),
            "--reason" => a.reason = Some(words.value(w)?),
            "--tier" => a.tier = Some(words.value(w)?),
            "--reversible" => a.reversible = Some(words.value(w)?),
            "--reverses" => a.reverses = Some(words.value(w)?),
            s if s.starts_with('-') => return Err(format!("unknown option {s}")),
            s if a.sub.is_none() => a.sub = Some(s.to_string()),
            s => return Err(format!("unexpected word {s}")),
        }
    }
    Ok(a)
}

fn home(a: &Args) -> Result<PathBuf, String> {
    crate::home_folder(a.home.clone())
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
        Some("decide") => decide(&a),
        Some("decisions") => decisions(&a),
        Some(s) => fail(2, format!("workroom record: unknown command {s}")),
        None => fail(2, "usage: workroom record rehash --in FILE | [--ledger FILE] verify-chain | verify [--home DIR] [--json] | hash [--entry] | decide ... | decisions [--json]".into()),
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
            Ok(h) => crate::paths::record_file(&h),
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
    let file = crate::paths::record_file(&home);
    let db = crate::paths::db_file(&home);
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

fn read_record(path: &std::path::Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

fn decide(a: &Args) -> Out {
    use ledger::decision::{self, Decision};
    let need = |v: &Option<String>, name: &str| {
        v.clone()
            .filter(|s| !s.trim().is_empty())
            .ok_or(format!("workroom record decide: {name} is needed"))
    };
    let parsed = (|| -> Result<(String, Decision), String> {
        let actor = need(&a.actor, "--actor")?;
        let tier = need(&a.tier, "--tier")?;
        // Only the words 1, 2 and 3; anything else reaches the decision's own check as 0 and is refused there,
        // with the same exit and wording as `--tier 5`.
        let tier = match tier.as_str() {
            "1" => 1,
            "2" => 2,
            "3" => 3,
            _ => 0,
        };
        let reversible = match need(&a.reversible, "--reversible")?.as_str() {
            "yes" => true,
            "no" => false,
            _ => return Err("workroom record decide: --reversible must be yes or no".into()),
        };
        let reverses = match &a.reverses {
            None => None,
            Some(s) => Some(s.parse::<u64>().map_err(|_| {
                "workroom record decide: --reverses must be an entry number".to_string()
            })?),
        };
        Ok((
            actor,
            Decision {
                area: need(&a.area, "--area")?,
                options: a.options.clone(),
                choice: need(&a.choice, "--choice")?,
                reason: need(&a.reason, "--reason")?,
                tier,
                reversible,
                reverses,
            },
        ))
    })();
    let (actor, d) = match parsed {
        Ok(x) => x,
        Err(e) => return fail(2, e),
    };
    let home = match home(a) {
        Ok(h) => h,
        Err(e) => return fail(2, format!("workroom record decide: {e}")),
    };
    let file = crate::paths::record_file(&home);
    // The reversal check reads the record as it stands; an entry written between that read and the append can only
    // add to it, never remove the entry a reversal names.
    let detail = match read_record(&file).and_then(|t| decision::detail(&d, &t)) {
        Ok(m) => m,
        Err(e) => return fail(1, format!("workroom record decide: {e}")),
    };
    let mut store = match Store::open(&crate::paths::db_file(&home)) {
        Ok(s) => s,
        Err(e) => return fail(1, format!("workroom record decide: {e}")),
    };
    let subject = decision::subject(d.area.trim());
    let entry = ledger::NewEntry {
        org: "local",
        actor: &actor,
        action: decision::ACTION,
        subject: &subject,
        detail,
    };
    match ledger::Record::new(&file).append(entry, &mut store) {
        Ok(m) => match chain::line(&m) {
            Ok(l) => ok(l + "\n"),
            Err(e) => fail(
                1,
                format!("workroom record decide: recorded, but cannot show it: {e}"),
            ),
        },
        Err(e) => fail(1, format!("workroom record decide: NOT RECORDED: {e}")),
    }
}

fn decisions(a: &Args) -> Out {
    use ledger::decision;
    let home = match home(a) {
        Ok(h) => h,
        Err(e) => return fail(2, format!("workroom record decisions: {e}")),
    };
    let file = crate::paths::record_file(&home);
    let _lock = ledger::record::read_lock(&file);
    let text = match read_record(&file) {
        Ok(t) => t,
        Err(e) => return fail(1, format!("workroom record decisions: {e}")),
    };
    if let Err(e) = chain::verify_chain(&text) {
        return fail(
            3,
            format!("workroom record decisions: the record does not verify ({e}); nothing counted. Run `workroom record verify`."),
        );
    }
    let rows = match decision::weekly(&text) {
        Ok(r) => r,
        Err(e) => return fail(1, format!("workroom record decisions: {e}")),
    };
    if a.json {
        match decision::weekly_json(&rows) {
            Ok(t) => ok(t),
            Err(e) => fail(1, format!("workroom record decisions: {e}")),
        }
    } else {
        ok(decision::weekly_text(&rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(words: &[&str]) -> (u8, String) {
        let args: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        let out = run(&args, &mut std::io::empty());
        (out.code, out.stderr)
    }

    #[test]
    fn a_wrong_call_says_what_is_wrong_and_ends_with_two() {
        let wrong = |m: &str| (2, format!("workroom record: {m}\n"));
        assert_eq!(said(&["--home"]), wrong("--home needs a value"));
        assert_eq!(
            said(&["verify", "--option"]),
            wrong("--option needs a value")
        );
        assert_eq!(said(&["--bogus"]), wrong("unknown option --bogus"));
        assert_eq!(said(&["verify", "extra"]), wrong("unexpected word extra"));
        assert_eq!(said(&["nope"]), wrong("unknown command nope"));
        // A value spelled like an option is still the value.
        let args: Vec<String> = ["--reason", "--json", "decide"]
            .iter()
            .map(|w| w.to_string())
            .collect();
        let a = parse_args(&args).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            (a.reason.as_deref(), a.json, a.sub.as_deref()),
            (Some("--json"), false, Some("decide"))
        );
    }
}
