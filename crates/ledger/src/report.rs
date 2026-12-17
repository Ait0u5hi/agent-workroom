//! The report of `workroom record verify`. The file is read with no trust in it, and every line that does not fit is
//! named, each kind of damage in its own words.

use std::collections::BTreeMap;
use std::path::Path;

use crate::chain::{self, entry_hash, GENESIS};
use crate::json::{self, Value};
use sha2::{Digest, Sha256};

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
    /// Whether the entries were compared with an anchor copy at all (none when there is no database).
    pub anchor_copy: bool,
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
    verify_since(file, anchors, None).map(|s| s.report)
}

/// What a check that found the record intact keeps, so that the next check need not work every entry out again: how
/// long the file was, a SHA-256 of those bytes, and of the anchor copy's entries up to there, and where the chain
/// stood.
#[derive(Clone)]
pub struct Checked {
    len: usize,
    bytes: [u8; 32],
    entries: usize,
    head: String,
    anchors: Option<[u8; 32]>,
}

impl Checked {
    /// How many entries the record had when it was found intact.
    pub fn entries(&self) -> usize {
        self.entries
    }
}

/// A check, and what the next one can go on from.
pub struct Since {
    pub report: Report,
    /// Kept only when the record was intact and ended with a whole line.
    pub checked: Option<Checked>,
    /// Whether every entry was worked out again (`false`: only those added after `since`).
    pub whole: bool,
}

fn finish(h: &Sha256) -> [u8; 32] {
    h.clone().finalize().into()
}

/// The anchor copy's entries from `from` to `to`, fed to a hasher in order, each as its number and its hash.
fn feed_anchors(h: &mut Sha256, anchors: &BTreeMap<i64, String>, from: i64, to: i64) {
    if from > to {
        return;
    }
    for (seq, hash) in anchors.range(from..=to) {
        h.update(seq.to_string().as_bytes());
        h.update(b":");
        h.update(hash.as_bytes());
        h.update(b"\n");
    }
}

/// [`verify`], going on from an earlier check that found the record intact. That check's work stands for the
/// bytes it read only if they are all still there, byte for byte (a SHA-256 of them, read again), and the anchor
/// copy still holds the same entries up to there: then only the lines after them are worked out, from where the
/// chain stood. Anything else (a byte changed, the file shorter, an anchor changed or added below) and every entry
/// is worked out again, so the report is the one `verify` gives, in every case.
pub fn verify_since(
    file: &Path,
    anchors: Option<&BTreeMap<i64, String>>,
    since: Option<&Checked>,
) -> Result<Since, String> {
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
    let went_on = since.and_then(|c| {
        if bytes.len() < c.len || c.anchors.is_some() != anchors.is_some() {
            return None;
        }
        let mut h = Sha256::new();
        h.update(&bytes[..c.len]);
        if finish(&h) != c.bytes {
            return None;
        }
        let a = match (anchors, &c.anchors) {
            (Some(anchors), Some(digest)) => {
                let mut a = Sha256::new();
                feed_anchors(&mut a, anchors, 1, c.entries as i64);
                if finish(&a) != *digest {
                    return None;
                }
                Some(a)
            }
            _ => None,
        };
        Some((c, h, a))
    });
    let whole = went_on.is_none();
    let (from, prev, seq, mut bytes_hash, anchors_hash) = match went_on {
        Some((c, h, a)) => (c.len, c.head.clone(), c.entries as i64 + 1, h, a),
        None => (
            0,
            GENESIS.to_string(),
            1,
            Sha256::new(),
            anchors.map(|_| Sha256::new()),
        ),
    };
    let before = from.min(bytes.len());
    let earlier = if whole {
        0
    } else {
        since.map_or(0, |c| c.entries)
    };
    let text = String::from_utf8_lossy(&bytes[before..]);
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let mut problems = Vec::new();
    let head = check_lines(&lines, earlier, prev, seq, anchors, &mut problems);
    let entries = earlier + lines.len();
    let mut anchored = 0;
    if let Some(anchors) = anchors {
        anchored = anchors.len();
        let max_anchor = anchors.keys().next_back().copied().unwrap_or(0).max(0);
        if max_anchor > entries as i64 {
            let n = entries;
            problems.push(Problem {
                line: n + 1,
                seq: Some(n as i64 + 1),
                problem: format!("the file ends after {n} entries but {max_anchor} were written: entries were cut from the end"),
            });
        }
    }
    let report = Report {
        ok: problems.is_empty(),
        file: std::path::absolute(file)
            .unwrap_or_else(|_| file.to_path_buf())
            .display()
            .to_string(),
        entries,
        anchored,
        anchor_copy: anchors.is_some(),
        head,
        problems,
    };
    let checked = (report.ok && bytes.last().is_none_or(|b| *b == b'\n')).then(|| {
        bytes_hash.update(&bytes[before..]);
        let anchors = anchors.zip(anchors_hash).map(|(anchors, mut a)| {
            feed_anchors(&mut a, anchors, earlier as i64 + 1, entries as i64);
            finish(&a)
        });
        Checked {
            len: bytes.len(),
            bytes: finish(&bytes_hash),
            entries,
            head: report.head.clone(),
            anchors,
        }
    });
    Ok(Since {
        report,
        checked,
        whole,
    })
}

/// Work out the lines in order, from the chain's state before the first of them (`earlier` lines come before it in
/// the file). Every problem is added to `problems`; the hash the chain ends at is returned.
fn check_lines(
    lines: &[&str],
    earlier: usize,
    mut prev: String,
    mut expect_seq: i64,
    anchors: Option<&BTreeMap<i64, String>>,
    problems: &mut Vec<Problem>,
) -> String {
    let mut head = prev.clone();
    for (i, line) in lines.iter().enumerate() {
        let line_no = earlier + i + 1;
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
    head
}

/// The report as text.
pub fn text(r: &Report) -> String {
    let mut out = format!("Record file: {}\n", r.file);
    let head: String = r.head.chars().take(16).collect();
    out += &format!(
        "Entries in the file: {}    Entries Workroom wrote (anchor copy): {}    Head: {head}…\n",
        r.entries, r.anchored
    );
    if r.ok && !r.anchor_copy {
        out += "RESULT: INTACT, BY THE CHAIN ALONE. Every entry matches its hash and follows from the one before it. There \
                was no anchor copy to compare with (no database), so a record rewritten whole would look the same.\n";
        return out;
    }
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
    out += &format!("  \"anchor_copy\": {},\n", r.anchor_copy);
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
