//! The report of `workroom record verify`. The file is read with no trust in it, and every line that does not fit is
//! named, each kind of damage in its own words.

use std::collections::BTreeMap;
use std::path::Path;

use crate::chain::{self, entry_hash, GENESIS};
use crate::json::{self, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub line: usize,
    /// The entry number the line claims, if it claims one.
    pub seq: Option<i64>,
    pub problem: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub ok: bool,
    pub file: String,
    pub entries: usize,
    pub anchored: usize,
    pub head: String,
    pub problems: Vec<Problem>,
}

/// The first 12 characters and an ellipsis for a string; anything else as it is.
fn short(h: Option<&Value>) -> String {
    match h {
        Some(Value::Str(s)) => s.chars().take(12).collect::<String>() + "…",
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(v) => json::canonical(v).unwrap_or_default(),
    }
}

fn short_str(s: &str) -> String {
    short(Some(&Value::Str(s.to_string())))
}

/// An entry number: an integer, or a double with no fraction.
fn seq_of(v: Option<&Value>) -> Option<i64> {
    match v {
        Some(Value::Int(d)) => d.parse().ok(),
        Some(Value::Float(x)) if x.fract() == 0.0 && x.abs() < 9e15 => Some(*x as i64),
        _ => None,
    }
}

fn show_seq(s: Option<i64>) -> String {
    s.map_or("null".into(), |n| n.to_string())
}

/// Check the record file against itself (the chain) and against the anchor copy, when there is one. A missing file
/// is an empty record; a file that cannot be read is an error, never an empty record. Bytes that are not UTF-8 are
/// read as U+FFFD, so the line that holds them fails its hash and is named.
pub fn verify(file: &Path, anchors: Option<&BTreeMap<i64, String>>) -> Result<Report, String> {
    let bytes = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            return Err(format!(
                "cannot read the record file {}: {e}",
                file.display()
            ))
        }
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let mut problems = Vec::new();
    let mut prev = GENESIS.to_string();
    let mut expect_seq: i64 = 1;
    let mut head = GENESIS.to_string();
    for (i, line) in lines.iter().enumerate() {
        let line_no = i + 1;
        let e = match json::parse(line) {
            Ok(Value::Object(m)) => m,
            _ => {
                problems.push(Problem {
                    line: line_no,
                    seq: None,
                    problem: "this line is not valid JSON".into(),
                });
                expect_seq = expect_seq.saturating_add(1);
                continue;
            }
        };
        let seq = seq_of(e.get("seq"));
        if seq != Some(expect_seq) {
            problems.push(Problem {
                line: line_no,
                seq,
                problem: format!(
                    "expected entry number {expect_seq} here but found {}: an entry was removed, added or reordered",
                    show_seq(seq)
                ),
            });
        }
        let recomputed = entry_hash(&e).unwrap_or_default();
        let stored = e.get("hash");
        let self_ok = stored.and_then(Value::as_str) == Some(recomputed.as_str());
        if !self_ok {
            problems.push(Problem {
                line: line_no,
                seq,
                problem: format!(
                    "the content of this entry does not match its own hash (stored {}, content gives {}): the entry was changed after it was written",
                    short(stored),
                    short_str(&recomputed)
                ),
            });
        }
        // Every line is written in the canonical form, so a line that agrees with its hash but is not in that form
        // was written by someone else: a second copy of a key placed before the real one, say, which a reader sees
        // and the hash does not.
        if self_ok && chain::line(&e).ok().as_deref() != Some(*line) {
            problems.push(Problem {
                line: line_no,
                seq,
                problem: "this line is not in the form Workroom writes (the same entry written again gives other text): the line was changed by hand".into(),
            });
        }
        if e.get("prev_hash").and_then(Value::as_str) != Some(prev.as_str()) {
            problems.push(Problem {
                line: line_no,
                seq,
                problem: format!(
                    "this entry does not follow from the entry before it (it names {}, the entry before has {}): the chain is broken here",
                    short(e.get("prev_hash")),
                    short_str(&prev)
                ),
            });
        }
        if let (Some(anchors), Some(s)) = (anchors, seq) {
            match anchors.get(&s) {
                None => problems.push(Problem {
                    line: line_no,
                    seq,
                    problem: "this entry is not known to the anchor copy in the database: it was not written by Workroom".into(),
                }),
                Some(anchor) if Some(anchor.as_str()) != stored.and_then(Value::as_str) && self_ok => {
                    problems.push(Problem {
                        line: line_no,
                        seq,
                        problem: format!(
                            "this entry was rewritten with a fresh hash: the anchor copy in the database holds {}, the file holds {}",
                            short_str(anchor),
                            short(stored)
                        ),
                    })
                }
                Some(_) => {}
            }
        }
        if let Some(h) = stored.and_then(Value::as_str) {
            prev = h.to_string();
        }
        head = prev.clone();
        expect_seq = seq.unwrap_or(expect_seq).saturating_add(1);
    }
    let mut anchored = 0;
    if let Some(anchors) = anchors {
        anchored = anchors.len();
        let max_anchor = anchors.keys().next_back().copied().unwrap_or(0).max(0);
        if max_anchor > lines.len() as i64 {
            let n = lines.len();
            problems.push(Problem {
                line: n + 1,
                seq: Some(n as i64 + 1),
                problem: format!("the file ends after {n} entries but {max_anchor} were written: entries were cut from the end"),
            });
        }
    }
    Ok(Report {
        ok: problems.is_empty(),
        file: std::path::absolute(file)
            .unwrap_or_else(|_| file.to_path_buf())
            .display()
            .to_string(),
        entries: lines.len(),
        anchored,
        head,
        problems,
    })
}

/// The report as text.
pub fn text(r: &Report) -> String {
    let mut out = format!("Record file: {}\n", r.file);
    let head: String = r.head.chars().take(16).collect();
    out += &format!(
        "Entries in the file: {}    Entries Workroom wrote (anchor copy): {}    Head: {head}…\n",
        r.entries, r.anchored
    );
    if r.ok {
        out += "RESULT: INTACT. Every entry matches its hash, follows from the one before it, and matches the anchor copy.\n";
        return out;
    }
    out += &format!(
        "RESULT: TAMPERING FOUND. {} problem(s):\n",
        r.problems.len()
    );
    for p in &r.problems {
        let seq = p.seq.map(|s| format!(" (entry #{s})")).unwrap_or_default();
        out += &format!("  line {}{seq}: {}\n", p.line, p.problem);
    }
    out
}

/// A string as JavaScript's `JSON.stringify` writes it (raw UTF-8; `"`, `\` and controls escaped).
fn js_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out + "\""
}

/// The report as JSON, indented by two.
pub fn json_text(r: &Report) -> String {
    let mut out = String::from("{\n");
    out += &format!("  \"ok\": {},\n", r.ok);
    out += &format!("  \"file\": {},\n", js_str(&r.file));
    out += &format!("  \"entries\": {},\n", r.entries);
    out += &format!("  \"anchored\": {},\n", r.anchored);
    out += &format!("  \"head\": {},\n", js_str(&r.head));
    if r.problems.is_empty() {
        out += "  \"problems\": []\n";
    } else {
        out += "  \"problems\": [\n";
        for (n, p) in r.problems.iter().enumerate() {
            out += &format!(
                "    {{\n      \"line\": {},\n      \"seq\": {},\n      \"problem\": {}\n    }}{}\n",
                p.line,
                show_seq(p.seq),
                js_str(&p.problem),
                if n + 1 < r.problems.len() { "," } else { "" }
            );
        }
        out += "  ]\n";
    }
    out + "}\n"
}
