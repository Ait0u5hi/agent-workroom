//! The anchor copy of the record in SQLite: one table, entry number to hash, and beside it the one entry being
//! written now (`ledger_intent`, at most one row), put down before its line goes to the file. WAL mode, so a reader
//! does not block the writer, and a wait of 5 s when the database is busy.

use std::collections::BTreeMap;
use std::path::Path;

use ledger::{AnchorCopy, Intent};
use rusqlite::{Connection, OpenFlags};

pub const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS ledger_index (seq INTEGER PRIMARY KEY, hash TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS ledger_intent (one INTEGER PRIMARY KEY CHECK (one = 1), seq INTEGER NOT NULL,
    hash TEXT NOT NULL, line TEXT NOT NULL);";

pub struct Store {
    conn: Connection,
}

fn err(e: rusqlite::Error) -> String {
    format!("database: {e}")
}

impl Store {
    /// Open (or make) the database for writing.
    pub fn open(path: &Path) -> Result<Store, String> {
        let conn = Connection::open(path).map_err(err)?;
        conn.busy_timeout(std::time::Duration::from_millis(5000))
            .map_err(err)?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(err)?;
        conn.execute_batch(SCHEMA).map_err(err)?;
        Ok(Store { conn })
    }

    /// Open an existing database for reading only (what `workroom record verify` uses: it changes nothing).
    pub fn open_read_only(path: &Path) -> Result<Store, String> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(err)?;
        conn.busy_timeout(std::time::Duration::from_millis(5000))
            .map_err(err)?;
        Ok(Store { conn })
    }

    /// Every anchored entry: number to hash.
    pub fn anchors(&self) -> Result<BTreeMap<i64, String>, String> {
        let mut st = self
            .conn
            .prepare("SELECT seq, hash FROM ledger_index")
            .map_err(err)?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .map_err(err)?;
        rows.collect::<Result<BTreeMap<_, _>, _>>().map_err(err)
    }
}

fn seq_in(seq: u64) -> Result<i64, String> {
    i64::try_from(seq).map_err(|_| "entry number out of range".to_string())
}

impl AnchorCopy for Store {
    fn put(&mut self, seq: u64, hash: &str) -> Result<(), String> {
        let seq = seq_in(seq)?;
        // The anchor row and the end of the entry's intent go in together.
        let tx = self.conn.transaction().map_err(err)?;
        tx.execute(
            "INSERT OR REPLACE INTO ledger_index (seq, hash) VALUES (?1, ?2)",
            (seq, hash),
        )
        .map_err(err)?;
        tx.execute("DELETE FROM ledger_intent WHERE seq <= ?1", [seq])
            .map_err(err)?;
        tx.commit().map_err(err)
    }

    fn intend(&mut self, intent: &Intent) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO ledger_intent (one, seq, hash, line) VALUES (1, ?1, ?2, ?3)",
                (seq_in(intent.seq)?, &intent.hash, &intent.line),
            )
            .map(|_| ())
            .map_err(err)
    }

    fn intended(&self) -> Result<Option<Intent>, String> {
        let mut st = self
            .conn
            .prepare("SELECT seq, hash, line FROM ledger_intent WHERE one = 1")
            .map_err(err)?;
        let mut rows = st.query([]).map_err(err)?;
        match rows.next().map_err(err)? {
            None => Ok(None),
            Some(r) => Ok(Some(Intent {
                seq: u64::try_from(r.get::<_, i64>(0).map_err(err)?).unwrap_or(0),
                hash: r.get(1).map_err(err)?,
                line: r.get(2).map_err(err)?,
            })),
        }
    }

    fn forget_intent(&mut self) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM ledger_intent", [])
            .map(|_| ())
            .map_err(err)
    }

    fn last(&self) -> Result<Option<(u64, String)>, String> {
        let mut st = self
            .conn
            .prepare("SELECT seq, hash FROM ledger_index ORDER BY seq DESC LIMIT 1")
            .map_err(err)?;
        let mut rows = st.query([]).map_err(err)?;
        match rows.next().map_err(err)? {
            None => Ok(None),
            Some(r) => {
                let seq: i64 = r.get(0).map_err(err)?;
                Ok(Some((
                    u64::try_from(seq).unwrap_or(0),
                    r.get(1).map_err(err)?,
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("store-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn anchors_go_in_and_come_back_and_the_last_is_the_highest() {
        let d = tmp("anchors");
        let db = d.join("workroom.db");
        let mut s = Store::open(&db).unwrap();
        assert_eq!(s.last().unwrap(), None);
        s.put(2, "b").unwrap();
        s.put(1, "a").unwrap();
        s.put(2, "B").unwrap();
        assert_eq!(s.last().unwrap(), Some((2, "B".to_string())));
        drop(s);
        let r = Store::open_read_only(&db).unwrap();
        assert_eq!(
            r.anchors().unwrap(),
            BTreeMap::from([(1, "a".to_string()), (2, "B".to_string())])
        );
        let mode: String = r
            .conn
            .query_row("PRAGMA journal_mode", [], |x| x.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn read_only_does_not_make_a_database() {
        let d = tmp("ro");
        assert!(Store::open_read_only(&d.join("none.db")).is_err());
        assert!(!d.join("none.db").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
