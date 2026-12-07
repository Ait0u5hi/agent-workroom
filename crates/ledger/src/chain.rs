//! The hash chain: making it and checking it.
//! Each entry's `hash` is SHA-256 over the canonical form of the entry without `hash`; `prev_hash` is the hash of
//! the entry before, and the literal `genesis` for the first.

use crate::json::{self, Map, Value};
use sha2::{Digest, Sha256};

/// The first entry's `prev_hash`.
pub const GENESIS: &str = "genesis";

/// An entry's hash: SHA-256 of its canonical form without `hash`.
pub fn entry_hash(entry: &Map) -> Result<String, String> {
    let mut body = entry.clone();
    body.remove("hash");
    let digest = Sha256::digest(json::canonical(&Value::Object(body))?.as_bytes());
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// One canonical line of an entry, `hash` included.
pub fn line(entry: &Map) -> Result<String, String> {
    json::canonical(&Value::Object(entry.clone()))
}

/// Chain and hash entries that carry their own `ts`; any `prev_hash` and `hash` they hold are thrown away and made
/// again.
pub fn rehash(events: Vec<Value>) -> Result<Vec<Map>, String> {
    let mut prev = GENESIS.to_string();
    let mut out = Vec::with_capacity(events.len());
    for (n, ev) in events.into_iter().enumerate() {
        let i = n + 1;
        let Value::Object(mut ev) = ev else {
            return Err(format!("rehash event {i}: not an object"));
        };
        ev.remove("prev_hash");
        ev.remove("hash");
        if !ev.contains_key("ts") {
            return Err(format!(
                "rehash event {i}: missing ts (an entry to chain again carries its own time)"
            ));
        }
        ev.insert("prev_hash".into(), Value::Str(prev));
        let h = entry_hash(&ev).map_err(|e| format!("rehash event {i}: {e}"))?;
        ev.insert("hash".into(), Value::Str(h.clone()));
        prev = h;
        out.push(ev);
    }
    Ok(out)
}

/// The entries of a record file: blanks around a line ignored, empty lines skipped.
pub fn read_all(text: &str) -> Result<Vec<Map>, String> {
    let mut out = Vec::new();
    for (n, line) in text.split('\n').enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match json::parse(line) {
            Ok(Value::Object(m)) => out.push(m),
            Ok(_) => return Err(format!("line {} is not a JSON object", n + 1)),
            Err(e) => return Err(format!("line {} is not JSON: {e}", n + 1)),
        }
    }
    Ok(out)
}

/// Check the chain alone: the number of entries, or the first break.
pub fn verify_chain(text: &str) -> Result<usize, String> {
    let events = read_all(text)?;
    let mut prev = GENESIS.to_string();
    for (n, ev) in events.iter().enumerate() {
        let i = n + 1;
        if ev.get("prev_hash").and_then(Value::as_str) != Some(prev.as_str()) {
            return Err(format!(
                "chain broken at line {i}: prev_hash {} != expected {prev:?}",
                show(ev.get("prev_hash"))
            ));
        }
        let h = entry_hash(ev).map_err(|e| format!("chain broken at line {i}: {e}"))?;
        match ev.get("hash").and_then(Value::as_str) {
            Some(stored) if stored == h => prev = h,
            _ => {
                return Err(format!(
                    "chain broken at line {i}: stored hash does not match content"
                ))
            }
        }
    }
    Ok(events.len())
}

fn show(v: Option<&Value>) -> String {
    match v {
        None => "None".into(),
        Some(v) => json::canonical(v).unwrap_or_else(|_| "?".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made by Python's json and hashlib (tests/vectors/make.py), so another implementation is the judge.
    const EVENTS: &str = include_str!("../tests/vectors/events.jsonl");
    const EXPECTED: &str = include_str!("../tests/vectors/expected.jsonl");

    fn rehashed() -> String {
        let evs = EVENTS
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| json::parse(l).unwrap())
            .collect();
        rehash(evs)
            .unwrap()
            .iter()
            .map(|e| line(e).unwrap() + "\n")
            .collect()
    }

    #[test]
    fn rehash_gives_pythons_lines() {
        assert_eq!(rehashed(), EXPECTED);
    }

    #[test]
    fn the_golden_chain_verifies_and_an_edit_breaks_it() {
        assert_eq!(verify_chain(EXPECTED), Ok(5));
        let bad = EXPECTED.replace("\"input_tokens\":123", "\"input_tokens\":124");
        assert_eq!(
            verify_chain(&bad),
            Err("chain broken at line 3: stored hash does not match content".into())
        );
        let first = EXPECTED.lines().next().unwrap();
        assert!(first.contains("\"prev_hash\":\"genesis\""));
    }

    #[test]
    fn rehash_needs_ts_and_objects() {
        assert!(rehash(vec![json::parse(r#"{"event":"x"}"#).unwrap()])
            .unwrap_err()
            .contains("missing ts"));
        assert!(rehash(vec![json::parse("[1]").unwrap()])
            .unwrap_err()
            .contains("not an object"));
    }
}
