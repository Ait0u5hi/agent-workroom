//! Writing the record: one entry per line, appended under a lock. The entry is put down in the anchor database as
//! intended, its line is written and flushed to disk, and then its hash is copied to the anchor, which ends the
//! intent. The lock is `flock` on a file beside the record, `<record>.lock`.
//!
//! A stop between those steps (a crash, a kill, the power going) leaves the intent behind, and the next append, which
//! is the `workroom.start` entry when Workroom starts again, finishes it or cuts it (`recover`). Nothing else is
//! ever repaired: damage that is not the cut-short line Workroom was writing itself is left for `verify` to name.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rustix::fs::{flock, FlockOperation};

use crate::chain::{entry_hash, line, GENESIS};
use crate::json::{self, Map, Value};

/// The entry an append is about to write, put down before its line goes to the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Intent {
    pub seq: u64,
    pub hash: String,
    /// The whole line, without its newline.
    pub line: String,
}

/// The second copy of every entry's hash, kept apart from the file. A
/// tamperer who rewrites an entry and its hash in the file is caught by this copy.
pub trait AnchorCopy {
    /// Record `hash` as entry `seq`'s, and end any intent for that entry or one before it.
    fn put(&mut self, seq: u64, hash: &str) -> Result<(), String>;
    /// The anchored entry with the highest number, if any.
    fn last(&self) -> Result<Option<(u64, String)>, String>;
    /// Put down the one entry being written now, in place of any other.
    fn intend(&mut self, intent: &Intent) -> Result<(), String>;
    /// The entry put down as being written whose hash is not anchored yet, if any.
    fn intended(&self) -> Result<Option<Intent>, String>;
    /// End the intent without anchoring anything: its line never reached the file.
    fn forget_intent(&mut self) -> Result<(), String>;
}

/// Hold a shared lock on `<record>.lock` while reading, so a reader does not see a line whose anchor row is not
/// written yet. None when there is no lock file (nothing was ever appended) or it cannot be opened for reading;
/// the reader then goes on unlocked.
pub fn read_lock(record: &Path) -> Option<File> {
    let mut name = record.file_name()?.to_os_string();
    name.push(".lock");
    let f = File::open(record.with_file_name(name)).ok()?;
    flock(&f, FlockOperation::LockShared).ok()?;
    Some(f)
}

/// What an entry says, before the record numbers, times and chains it.
pub struct NewEntry<'a> {
    pub org: &'a str,
    pub actor: &'a str,
    pub action: &'a str,
    pub subject: &'a str,
    pub detail: Map,
}

/// The record file.
pub struct Record {
    path: PathBuf,
}

/// A whole-second Unix time.
pub fn now_ts() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The last line of a file without its newline, and whether the file's last byte is not a newline. Only the end of
/// the file is read, a block at a time from the back, so an append costs the same however long the record is.
/// `None` for an empty file. The same line as splitting the whole file on `\n` and dropping one empty last piece.
pub fn last_line(path: &Path) -> std::io::Result<(Option<Vec<u8>>, bool)> {
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    if len == 0 {
        return Ok((None, false));
    }
    let mut last_byte = [0u8; 1];
    f.seek(SeekFrom::Start(len - 1))?;
    f.read_exact(&mut last_byte)?;
    let unterminated = last_byte[0] != b'\n';
    // The line ends before the final newline, if there is one.
    let end = if unterminated { len } else { len - 1 };
    Ok((Some(line_ending_at(&mut f, end)?), unterminated))
}

/// The bytes from just after the last newline before `end` (or the start of the file) up to `end`.
fn line_ending_at(f: &mut File, end: u64) -> std::io::Result<Vec<u8>> {
    let mut tail: Vec<u8> = Vec::new();
    let mut start = end;
    let mut block = 64 * 1024u64;
    loop {
        if let Some(at) = tail.iter().rposition(|b| *b == b'\n') {
            tail.drain(..=at);
            break;
        }
        if start == 0 {
            break;
        }
        let from = start.saturating_sub(block);
        let mut chunk = vec![0u8; (start - from) as usize];
        f.seek(SeekFrom::Start(from))?;
        f.read_exact(&mut chunk)?;
        chunk.extend_from_slice(&tail);
        tail = chunk;
        start = from;
        block = block.saturating_mul(2);
    }
    Ok(tail)
}

/// A field of a line that is a JSON object, if it is a string.
fn field_of(line: &[u8], key: &str) -> Option<String> {
    match json::parse(std::str::from_utf8(line).ok()?) {
        Ok(Value::Object(m)) => m.get(key).and_then(Value::as_str).map(str::to_string),
        _ => None,
    }
}

impl Record {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Record { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn lock_path(&self) -> PathBuf {
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(".lock");
        self.path.with_file_name(name)
    }

    /// Where the next entry continues from: its number, the hash it chains to, and whether the file's last line
    /// lacks its newline. The number is one past the higher of the file's last entry and the anchor copy's last
    /// entry, so entries cut from the end leave a gap that `verify` names, rather than being numbered again and
    /// overwritten in the anchor copy. The hash is the file's last line's, else the anchor copy's, else `genesis`.
    /// Appending never repairs or hides a damaged file; `verify` reports it.
    fn head(&self, anchors: &dyn AnchorCopy) -> Result<(u64, String, bool), String> {
        let (last, unterminated) = match last_line(&self.path) {
            Ok(found) => found,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (None, false),
            Err(e) => return Err(format!("cannot read {}: {e}", self.path.display())),
        };
        let mut from_file = None;
        if let Some(last) = last {
            let last = String::from_utf8_lossy(&last);
            if let Ok(Value::Object(m)) = json::parse(&last) {
                if let (Some(Value::Int(seq)), Some(Value::Str(hash))) =
                    (m.get("seq"), m.get("hash"))
                {
                    if let Ok(seq) = seq.parse::<u64>() {
                        from_file = Some((seq, hash.clone()));
                    }
                }
            }
        }
        let anchored = anchors.last()?;
        let top = anchored.as_ref().map_or(0, |a| a.0);
        Ok(match (from_file, anchored) {
            (Some((seq, hash)), _) => (seq.max(top), hash, unterminated),
            (None, Some((seq, hash))) => (seq, hash, unterminated),
            (None, None) => (0, GENESIS.to_string(), unterminated),
        })
    }

    /// Append one entry: lock, read where to continue from, write the line, `fsync`, copy the hash to the anchor,
    /// unlock. Any failure is returned and nothing after it is done; a line already written is cut back off the file
    /// and its intent ended. The caller must not go on as if it had been recorded.
    pub fn append(&self, entry: NewEntry<'_>, anchors: &mut dyn AnchorCopy) -> Result<Map, String> {
        self.append_at(entry, now_ts(), anchors)
    }

    /// `append` with the time given (for tests that need fixed entries).
    pub fn append_at(
        &self,
        entry: NewEntry<'_>,
        ts: u64,
        anchors: &mut dyn AnchorCopy,
    ) -> Result<Map, String> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o644)
            .open(self.lock_path())
            .map_err(|e| format!("append failed: lock file: {e}"))?;
        flock(&lock, FlockOperation::LockExclusive)
            .map_err(|e| format!("append failed: lock: {e}"))?;
        let result = self.append_locked(entry, ts, anchors);
        // Closing the file releases the lock too; the explicit unlock only makes the order plain.
        let _ = flock(&lock, FlockOperation::Unlock);
        drop(lock);
        result
    }

    fn append_locked(
        &self,
        entry: NewEntry<'_>,
        ts: u64,
        anchors: &mut dyn AnchorCopy,
    ) -> Result<Map, String> {
        if let Some(detail) = self.recover(anchors)? {
            self.write_entry(
                NewEntry {
                    org: "local",
                    actor: "workroom",
                    action: "record.repair",
                    subject: "record",
                    detail,
                },
                ts,
                anchors,
            )?;
        }
        self.write_entry(entry, ts, anchors)
    }

    /// Finish or cut the line an append was writing when a stop cut it short. Its intent says which entry it was and
    /// what its line is, and only that is touched:
    /// - the file ends with that whole line, perhaps followed by zero bytes (which some filesystems leave after a
    ///   power loss, where the file grew but its last bytes did not reach the disk): it is anchored, the zero bytes
    ///   are cut and its newline added if that was missing;
    /// - the file ends with a line cut short, whose bytes are the start of that line (perhaps only zero bytes), and
    ///   the line before it is the one the intended entry chains to: those bytes are copied to a file of their own
    ///   beside the record and cut from it;
    /// - the file ends where the anchor copy ends (the line never reached it): the intent is ended.
    ///
    /// In any other case nothing is changed, and `verify` names what it finds. What was done is returned, as the
    /// detail of the `record.repair` entry that the caller writes; None when there was nothing to write.
    pub fn recover(&self, anchors: &mut dyn AnchorCopy) -> Result<Option<Map>, String> {
        let Some(intent) = anchors.intended()? else {
            return Ok(None);
        };
        let (anchored_seq, anchored_hash) = anchors.last()?.unwrap_or((0, GENESIS.to_string()));
        if intent.seq != anchored_seq + 1 {
            return Ok(None);
        }
        let failed = |what: &str, e: std::io::Error| format!("repair failed: {what}: {e}");
        let len = match fs::metadata(&self.path) {
            Ok(m) => m.len(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
            Err(e) => return Err(failed("cannot read the record", e)),
        };
        let (last, unterminated) = if len == 0 {
            (None, false)
        } else {
            last_line(&self.path).map_err(|e| failed("cannot read the record", e))?
        };
        let mut detail = Map::new();
        detail.insert("entry".into(), Value::Int(intent.seq.to_string()));
        detail.insert("hash".into(), Value::Str(intent.hash.clone()));
        let whole = "the entry was written whole but Workroom stopped before its hash was copied to the anchor; the copy is made now";
        let last = last.unwrap_or_default();
        if last == intent.line.as_bytes() {
            if unterminated {
                self.end_line_at(len)?;
            }
            anchors.put(intent.seq, &intent.hash)?;
            detail.insert("what".into(), Value::Str(whole.into()));
            return Ok(Some(detail));
        }
        if unterminated {
            // Where the last line starts, its bytes before any zero bytes, and the line before it.
            let start = len - last.len() as u64;
            let zeros = last.iter().rev().take_while(|b| **b == 0).count();
            let bytes = &last[..last.len() - zeros];
            let before = if start == 0 {
                None
            } else {
                let mut f =
                    File::open(&self.path).map_err(|e| failed("cannot read the record", e))?;
                Some(
                    line_ending_at(&mut f, start - 1)
                        .map_err(|e| failed("cannot read the record", e))?,
                )
            };
            let zeros_cut = |detail: &mut Map| {
                detail.insert("zero_bytes_cut".into(), Value::Int(zeros.to_string()));
                detail.insert(
                    "what".into(),
                    Value::Str(format!("{whole}; the zero bytes after it were cut")),
                );
            };
            if bytes == intent.line.as_bytes() {
                // The whole line, then zero bytes where its newline should be.
                self.cut_at(start + bytes.len() as u64)?;
                self.end_line_at(start + bytes.len() as u64)?;
                anchors.put(intent.seq, &intent.hash)?;
                zeros_cut(&mut detail);
                return Ok(Some(detail));
            }
            if bytes.is_empty() && before.as_deref() == Some(intent.line.as_bytes()) {
                // The whole line and its newline, then zero bytes.
                self.cut_at(start)?;
                anchors.put(intent.seq, &intent.hash)?;
                zeros_cut(&mut detail);
                return Ok(Some(detail));
            }
            // The line before is the one the intended entry chains to, so the file ended there when the intent was
            // put down, and what follows is the intended line's own start.
            let chained = match (&before, field_of(intent.line.as_bytes(), "prev_hash")) {
                (None, _) => anchored_seq == 0,
                (Some(b), Some(prev)) => field_of(b, "hash").as_deref() == Some(prev.as_str()),
                (Some(_), None) => false,
            };
            if chained && intent.line.as_bytes().starts_with(bytes) {
                return self
                    .cut_torn(&intent, start, &last, detail, anchors)
                    .map(Some);
            }
            return Ok(None);
        }
        // The line never reached the file: the file still ends with the last anchored entry (or is empty).
        let ends_anchored = if last.is_empty() {
            anchored_seq == 0
        } else {
            field_of(&last, "hash").as_deref() == Some(anchored_hash.as_str())
        };
        if ends_anchored {
            anchors.forget_intent()?;
        }
        Ok(None)
    }

    /// Cut the intended line's torn start from the end of the record, keeping its bytes in a file beside it.
    fn cut_torn(
        &self,
        intent: &Intent,
        start: u64,
        last: &[u8],
        mut detail: Map,
        anchors: &mut dyn AnchorCopy,
    ) -> Result<Map, String> {
        let failed = |what: &str, e: std::io::Error| format!("repair failed: {what}: {e}");
        // A file of its own, never one kept before: the same entry number can be cut again (a later tear while the
        // repair itself was being written, or after the anchor copy was put back from a backup).
        let base = format!(
            "{}.cut-{}",
            self.path.file_name().unwrap_or_default().to_string_lossy(),
            intent.seq
        );
        let mut n = 1u32;
        let (kept, mut k) = loop {
            let name = if n == 1 {
                base.clone()
            } else {
                format!("{base}.{n}")
            };
            let kept = self.path.with_file_name(name);
            match OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&kept)
            {
                Ok(k) => break (kept, k),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 10_000 => n += 1,
                Err(e) => return Err(failed("cannot keep the cut bytes", e)),
            }
        };
        k.write_all(last)
            .and_then(|_| k.sync_all())
            .map_err(|e| failed("cannot keep the cut bytes", e))?;
        self.cut_at(start)?;
        anchors.forget_intent()?;
        detail.insert("cut_bytes".into(), Value::Int(last.len().to_string()));
        detail.insert(
            "cut_sha256".into(),
            Value::Str(crate::hex::sha256_hex(last)),
        );
        detail.insert(
            "kept_in".into(),
            Value::Str(
                kept.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            ),
        );
        detail.insert(
            "what".into(),
            Value::Str("Workroom stopped while it wrote this entry; the part that reached the file was cut from it and kept beside it, and the entry was not made".into()),
        );
        Ok(detail)
    }

    /// Cut the record to `len` bytes, and flush that to disk.
    fn cut_at(&self, len: u64) -> Result<(), String> {
        OpenOptions::new()
            .write(true)
            .open(&self.path)
            .and_then(|f| f.set_len(len).and_then(|_| f.sync_all()))
            .map_err(|e| format!("repair failed: cannot cut the record: {e}"))
    }

    /// Add the newline a record of `len` bytes ends without.
    fn end_line_at(&self, len: u64) -> Result<(), String> {
        let mut f = OpenOptions::new()
            .write(true)
            .open(&self.path)
            .map_err(|e| format!("repair failed: cannot open the record: {e}"))?;
        f.seek(SeekFrom::Start(len))
            .and_then(|_| f.write_all(b"\n"))
            .and_then(|_| f.sync_all())
            .map_err(|e| format!("repair failed: cannot end the line: {e}"))
    }

    /// Write one entry: intent, line, `fsync`, anchor.
    fn write_entry(
        &self,
        entry: NewEntry<'_>,
        ts: u64,
        anchors: &mut dyn AnchorCopy,
    ) -> Result<Map, String> {
        let (seq, prev, unterminated) = self.head(anchors)?;
        // The anchor copy keeps numbers as SQLite integers (i64): refuse before anything is written.
        let seq = seq
            .checked_add(1)
            .filter(|s| i64::try_from(*s).is_ok())
            .ok_or("append failed: the entry number is out of range")?;
        let mut m = Map::new();
        m.insert("seq".into(), Value::Int(seq.to_string()));
        m.insert("ts".into(), Value::Int(ts.to_string()));
        m.insert("org".into(), Value::Str(entry.org.into()));
        m.insert("actor".into(), Value::Str(entry.actor.into()));
        m.insert("action".into(), Value::Str(entry.action.into()));
        m.insert("subject".into(), Value::Str(entry.subject.into()));
        m.insert("detail".into(), Value::Object(entry.detail));
        m.insert("prev_hash".into(), Value::Str(prev));
        let hash = entry_hash(&m)?;
        m.insert("hash".into(), Value::Str(hash.clone()));
        // A last line without its newline (a torn write, a hand edit) stays a line of its own; the new entry is not
        // glued to it.
        let one = line(&m)?;
        anchors
            .intend(&Intent {
                seq,
                hash: hash.clone(),
                line: one.clone(),
            })
            .map_err(|e| format!("append failed: anchor copy: {e}"))?;
        let text = if unterminated { "\n" } else { "" }.to_string() + &one + "\n";
        let mut f: File = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o644)
            .open(&self.path)
            .map_err(|e| format!("append failed: {e}"))?;
        // Where the file ended before this entry: an append that fails from here on cuts the file back to it, so
        // that a line whose action the caller then gives up is not taken in by the next append as made.
        let at = f
            .metadata()
            .map_err(|e| format!("append failed: {e}"))?
            .len();
        let written = f
            .write_all(text.as_bytes())
            .map_err(|e| format!("append failed: {e}"))
            .and_then(|_| {
                f.sync_all()
                    .map_err(|e| format!("append failed: fsync: {e}"))
            })
            .and_then(|_| {
                anchors
                    .put(seq, &hash)
                    .map_err(|e| format!("append failed: anchor copy: {e}"))
            });
        if let Err(e) = written {
            return Err(self.take_back(&f, at, anchors, e));
        }
        Ok(m)
    }

    /// Cut the record back to `at` bytes after a failed append, and end its intent. Returns the append's error, with
    /// what could not be undone added to it.
    fn take_back(&self, f: &File, at: u64, anchors: &mut dyn AnchorCopy, e: String) -> String {
        if let Err(cut) = f.set_len(at).and_then(|_| f.sync_all()) {
            return format!("{e}; the line could not be taken back: {cut}");
        }
        match anchors.forget_intent() {
            Ok(()) => e,
            Err(forget) => format!("{e}; its intent could not be ended: {forget}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The last line as the whole-file reading had it: split on `\n`, drop one empty last piece.
    fn by_whole_file(bytes: &[u8]) -> (Option<Vec<u8>>, bool) {
        let unterminated = !bytes.is_empty() && bytes.last() != Some(&b'\n');
        let mut lines: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
        if lines.last() == Some(&&b""[..]) {
            lines.pop();
        }
        (lines.last().map(|l| l.to_vec()), unterminated)
    }

    #[test]
    fn the_last_line_read_from_the_end_is_the_one_the_whole_file_gives() {
        let dir = std::env::temp_dir().join(format!("ledger-last-line-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("r.ndjson");
        let long = "x".repeat(200_000);
        let cases: Vec<Vec<u8>> = vec![
            b"".to_vec(),
            b"\n".to_vec(),
            b"\n\n".to_vec(),
            b"one".to_vec(),
            b"one\n".to_vec(),
            b"one\ntwo".to_vec(),
            b"one\ntwo\n".to_vec(),
            b"one\ntwo\n\n".to_vec(),
            format!("one\n{long}\n").into_bytes(),
            format!("{long}\n{long}").into_bytes(),
            format!("{long}\nshort\n").into_bytes(),
            "a\n\u{e9}\u{e9}\n".as_bytes().to_vec(),
        ];
        for bytes in cases {
            fs::write(&path, &bytes).unwrap();
            assert_eq!(
                last_line(&path).unwrap(),
                by_whole_file(&bytes),
                "{:?}",
                String::from_utf8_lossy(&bytes[..bytes.len().min(40)])
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }

    /// An anchor copy in memory, whose `put` can be made to fail.
    #[derive(Default)]
    struct Mem {
        rows: std::collections::BTreeMap<u64, String>,
        intent: Option<Intent>,
        fail_put: bool,
    }

    impl AnchorCopy for Mem {
        fn put(&mut self, seq: u64, hash: &str) -> Result<(), String> {
            if self.fail_put {
                return Err("the anchor copy is gone".into());
            }
            self.rows.insert(seq, hash.into());
            if self.intent.as_ref().is_some_and(|i| i.seq <= seq) {
                self.intent = None;
            }
            Ok(())
        }
        fn last(&self) -> Result<Option<(u64, String)>, String> {
            Ok(self.rows.iter().next_back().map(|(s, h)| (*s, h.clone())))
        }
        fn intend(&mut self, intent: &Intent) -> Result<(), String> {
            self.intent = Some(intent.clone());
            Ok(())
        }
        fn intended(&self) -> Result<Option<Intent>, String> {
            Ok(self.intent.clone())
        }
        fn forget_intent(&mut self) -> Result<(), String> {
            self.intent = None;
            Ok(())
        }
    }

    struct Place(PathBuf);

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Place {
        fn new(name: &str) -> Place {
            let dir =
                std::env::temp_dir().join(format!("ledger-record-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Place(dir)
        }
        fn file(&self) -> PathBuf {
            self.0.join("ledger.ndjson")
        }
        fn record(&self) -> Record {
            Record::new(self.file())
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

    /// Three entries written, then the database put back as it was while the third was being written.
    fn stopped_while_writing_three(p: &Place) -> (Mem, Intent) {
        let mut a = Mem::default();
        for name in ["one", "two", "three"] {
            p.record().append(entry(name), &mut a).unwrap();
        }
        let text = fs::read_to_string(p.file()).unwrap();
        let line = text.lines().nth(2).unwrap().to_string();
        let hash = a.rows.remove(&3).unwrap();
        let i = Intent { seq: 3, hash, line };
        a.intent = Some(i.clone());
        (a, i)
    }

    fn actions(path: &Path) -> Vec<String> {
        fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|l| match json::parse(l).unwrap() {
                Value::Object(m) => m.get("action").and_then(Value::as_str).unwrap().to_string(),
                _ => unreachable!(),
            })
            .collect()
    }

    fn check(p: &Place, a: &Mem) -> crate::report::Report {
        let rows = a.rows.iter().map(|(s, h)| (*s as i64, h.clone())).collect();
        crate::report::verify(&p.file(), Some(&rows)).unwrap()
    }

    #[test]
    fn zero_bytes_after_the_whole_intended_line_are_cut_and_the_line_is_anchored() {
        // A power loss can leave the file longer than what reached the disk: the whole line and its newline, then
        // zero bytes. The line is the one intended, so it is anchored; only the zeros are cut.
        for newline in [true, false] {
            let p = Place::new(&format!("zeros-after-whole-{newline}"));
            let (mut a, _) = stopped_while_writing_three(&p);
            let mut bytes = fs::read(p.file()).unwrap();
            if !newline {
                bytes.pop();
            }
            bytes.extend_from_slice(&[0u8; 300]);
            fs::write(p.file(), &bytes).unwrap();
            p.record().append(entry("four"), &mut a).unwrap();
            let r = check(&p, &a);
            assert!(r.ok, "{:?}", r.problems);
            assert_eq!(
                actions(&p.file()),
                ["one", "two", "three", "record.repair", "four"]
            );
            assert_eq!(a.intent, None);
            assert!(!p.0.join("ledger.ndjson.cut-3").exists());
        }
    }

    #[test]
    fn zero_bytes_where_the_intended_line_would_have_gone_are_cut() {
        let p = Place::new("zeros-only");
        let (mut a, i) = stopped_while_writing_three(&p);
        let bytes = fs::read(p.file()).unwrap();
        let mut cut = bytes[..bytes.len() - i.line.len() - 1].to_vec();
        cut.extend_from_slice(&[0u8; 100]);
        fs::write(p.file(), &cut).unwrap();
        p.record().append(entry("four"), &mut a).unwrap();
        let r = check(&p, &a);
        assert!(r.ok, "{:?}", r.problems);
        assert_eq!(actions(&p.file()), ["one", "two", "record.repair", "four"]);
        assert_eq!(
            fs::read(p.0.join("ledger.ndjson.cut-3")).unwrap(),
            vec![0u8; 100]
        );
    }

    #[test]
    fn a_torn_start_after_a_line_the_entry_does_not_chain_to_is_left() {
        // The cut-short bytes are the start of the intended line, but the line before them is not the one it chains
        // to: the file did not end there when the intent was put down, so the bytes are not taken as Workroom's.
        let p = Place::new("torn-after-other");
        let (mut a, i) = stopped_while_writing_three(&p);
        let text = fs::read_to_string(p.file()).unwrap();
        let two: String = text.lines().take(2).map(|l| format!("{l}\n")).collect();
        let bytes = format!("{two}{{\"added\":1}}\n{}", &i.line[..i.line.len() / 2]);
        fs::write(p.file(), &bytes).unwrap();
        p.record().append(entry("four"), &mut a).unwrap();
        assert!(fs::read_to_string(p.file()).unwrap().starts_with(&bytes));
        assert!(!actions_raw(&p.file()).contains("record.repair"));
        assert!(!p.0.join("ledger.ndjson.cut-3").exists());
    }

    #[test]
    fn zero_bytes_after_a_line_that_is_neither_intended_nor_chained_to_are_left() {
        // The line before the zeros is not the intended one and not the one it chains to: nothing is Workroom's to
        // repair, so nothing is cut and no repair is written.
        let p = Place::new("zeros-after-other");
        let (mut a, _) = stopped_while_writing_three(&p);
        let text = fs::read_to_string(p.file()).unwrap();
        let two: String = text.lines().take(2).map(|l| format!("{l}\n")).collect();
        let mut bytes = format!("{two}{{\"someone\":\"else\"}}\n").into_bytes();
        bytes.extend_from_slice(&[0u8; 50]);
        fs::write(p.file(), &bytes).unwrap();
        p.record().append(entry("four"), &mut a).unwrap();
        assert!(!actions_raw(&p.file()).contains("record.repair"));
        assert!(fs::read(p.file()).unwrap().starts_with(&bytes));
        assert!(!p.0.join("ledger.ndjson.cut-3").exists());
    }

    fn actions_raw(path: &Path) -> String {
        String::from_utf8_lossy(&fs::read(path).unwrap()).into_owned()
    }

    #[test]
    fn an_append_that_fails_after_its_line_is_written_takes_the_line_back() {
        // The anchor copy refuses the hash: the append fails and the caller does not go on, so the line must not
        // stay for the next append to take in as an entry that was made.
        for unterminated in [false, true] {
            let p = Place::new(&format!("put-fails-{unterminated}"));
            let mut a = Mem::default();
            for name in ["one", "two"] {
                p.record().append(entry(name), &mut a).unwrap();
            }
            if unterminated {
                let mut b = fs::read(p.file()).unwrap();
                b.pop();
                fs::write(p.file(), &b).unwrap();
            }
            let before = fs::read(p.file()).unwrap();
            a.fail_put = true;
            assert!(p.record().append(entry("aborted"), &mut a).is_err());
            assert_eq!(fs::read(p.file()).unwrap(), before);
            assert_eq!(a.intent, None);
            a.fail_put = false;
            p.record().append(entry("four"), &mut a).unwrap();
            let text = actions_raw(&p.file());
            assert!(!text.contains("aborted"), "{text}");
            assert!(!text.contains("record.repair"), "{text}");
            if !unterminated {
                assert!(check(&p, &a).ok);
            }
        }
    }

    #[test]
    fn a_second_cut_of_the_same_entry_number_keeps_the_first() {
        let p = Place::new("cut-twice");
        let (mut a, i) = stopped_while_writing_three(&p);
        fs::write(p.0.join("ledger.ndjson.cut-3"), b"kept earlier").unwrap();
        let bytes = fs::read(p.file()).unwrap();
        let torn = &i.line.as_bytes()[..i.line.len() / 2];
        let mut cut = bytes[..bytes.len() - i.line.len() - 1].to_vec();
        cut.extend_from_slice(torn);
        fs::write(p.file(), &cut).unwrap();
        p.record().append(entry("four"), &mut a).unwrap();
        assert_eq!(
            fs::read(p.0.join("ledger.ndjson.cut-3")).unwrap(),
            b"kept earlier"
        );
        assert_eq!(fs::read(p.0.join("ledger.ndjson.cut-3.2")).unwrap(), torn);
        assert!(actions_raw(&p.file()).contains("\"kept_in\":\"ledger.ndjson.cut-3.2\""));
    }

    #[test]
    fn a_record_that_is_not_there_has_no_last_line() {
        let gone = std::env::temp_dir().join("ledger-last-line-no-such-file");
        assert_eq!(
            last_line(&gone).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
    }
}
