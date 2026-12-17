//! Where things are: the person's home folder, the data folder, and the files in it every part reads.

use std::path::{Path, PathBuf};

use ledger::json::{Map as LMap, Value as LValue};
use ledger::record::{NewEntry, Record};
use serde_json::Value;
use store::Store;

/// What is said when no data folder can be found.
pub const NO_DATA_FOLDER: &str =
    "no data folder: give --home DIR, set WORKROOM_HOME, or set home in the settings file";

/// The person's home folder, from `HOME`. An empty `HOME` is none.
pub fn user_home() -> Option<PathBuf> {
    home_from(std::env::var_os("HOME"))
}

fn home_from(var: Option<std::ffi::OsString>) -> Option<PathBuf> {
    var.filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// The data folder as `start` uses it: the one `given` or the settings name (`settings::home_folder`), made when it
/// is not there, by its real path.
pub fn data_folder(
    given: Option<String>,
    settings: &crate::settings::Settings,
) -> Result<PathBuf, String> {
    let home = crate::settings::home_folder(given, settings).ok_or(NO_DATA_FOLDER)?;
    std::fs::create_dir_all(&home).map_err(|e| format!("cannot make {}: {e}", home.display()))?;
    std::fs::canonicalize(&home).map_err(|e| format!("cannot use {}: {e}", home.display()))
}

/// The record of a data folder.
pub fn record_file(home: &Path) -> PathBuf {
    home.join("record").join("ledger.ndjson")
}

/// The database of a data folder, which also holds the record's anchor copy.
pub fn db_file(home: &Path) -> PathBuf {
    home.join("workroom.db")
}

/// Append one entry to a data folder's record as the person, as the program does when it runs: under the record's
/// lock, with its anchor copy. The data folder and its record folder are made, for this user alone, when they are not
/// there.
pub fn append_as_person(
    home: &Path,
    action: &str,
    subject: &str,
    detail: Value,
) -> Result<(), String> {
    debug_assert!(
        crate::record_actions::find(action).is_some(),
        "{action} is not in the list of the record's actions (record_actions.rs)"
    );
    for sub in ["", "record"] {
        crate::fsutil::private_dir(&home.join(sub))?;
    }
    let detail: LMap = match crate::engine::to_ledger(&detail) {
        LValue::Object(m) => m,
        _ => LMap::new(),
    };
    let mut store = Store::open(&db_file(home))?;
    Record::new(record_file(home))
        .append(
            NewEntry {
                org: "local",
                actor: "person",
                action,
                subject,
                detail,
            },
            &mut store,
        )
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_home_is_no_home() {
        assert_eq!(home_from(Some("".into())), None);
        assert_eq!(home_from(None), None);
        assert_eq!(
            home_from(Some("/somewhere".into())),
            Some(PathBuf::from("/somewhere"))
        );
    }
}
