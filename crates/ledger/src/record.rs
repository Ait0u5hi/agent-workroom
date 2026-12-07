//! Writing the record: one entry per line, appended under a lock, flushed to disk, then copied to the anchor.
//! The lock is `flock` on a file beside the record, `<record>.lock`.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rustix::fs::{flock, FlockOperation};

use crate::chain::{entry_hash, line, GENESIS};
use crate::json::{self, Map, Value};

/// The second copy of every entry's hash, kept apart from the file. A
/// tamperer who rewrites an entry and its hash in the file is caught by this copy.
pub trait AnchorCopy {
    /// Record `hash` as entry `seq`'s.
    fn put(&mut self, seq: u64, hash: &str) -> Result<(), String>;
    /// The anchored entry with the highest number, if any.
    fn last(&self) -> Result<Option<(u64, String)>, String>;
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
        let bytes = match fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(format!("cannot read {}: {e}", self.path.display())),
        };
        let unterminated = !bytes.is_empty() && bytes.last() != Some(&b'\n');
        let text = String::from_utf8_lossy(&bytes);
        let mut lines: Vec<&str> = text.split('\n').collect();
        if lines.last() == Some(&"") {
            lines.pop();
        }
        let mut from_file = None;
        if let Some(last) = lines.last() {
            if let Ok(Value::Object(m)) = json::parse(last) {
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
    /// unlock. Any failure is returned and nothing after it is done; the caller must not go on as if it had been
    /// recorded.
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
        let text = if unterminated { "\n" } else { "" }.to_string() + &line(&m)? + "\n";
        let mut f: File = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o644)
            .open(&self.path)
            .map_err(|e| format!("append failed: {e}"))?;
        f.write_all(text.as_bytes())
            .map_err(|e| format!("append failed: {e}"))?;
        f.sync_all()
            .map_err(|e| format!("append failed: fsync: {e}"))?;
        anchors
            .put(seq, &hash)
            .map_err(|e| format!("append failed: anchor copy: {e}"))?;
        Ok(m)
    }
}
