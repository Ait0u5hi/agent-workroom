//! The record: one JSON entry per line, each chained to the one before by its hash, so a change made afterwards shows.
//!
//! - `json`: the strict reader and the canonical writer (Python's `json.dumps(sort_keys=True,
//!   separators=(",", ":"), ensure_ascii=True)`, so a record can be checked without this program);
//! - `chain`: making the chain and checking it;
//! - `record`: append (lock, intent, `fsync`, anchor copy) and finishing or cutting an append a stop cut short;
//! - `report`: checking a record and saying in words what does not fit;
//! - `decision`: decision entries and their weekly count of picks and reversals per area.

pub mod chain;
pub mod decision;
pub mod hex;
pub mod json;
pub mod record;
pub mod report;

pub use chain::{entry_hash, rehash, verify_chain, GENESIS};
pub use record::{AnchorCopy, Intent, NewEntry, Record};
