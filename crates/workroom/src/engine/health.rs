//! `GET /api/health`: whether this Workroom can do its work, for a person, a deploy script or a monitor on the
//! machine. It is answered to the same callers as the rest of `/api/` (this user here, or a browser signed in with the
//! page password), never to anyone who can reach the port: what it says (free space, how many turns run) is no one
//! else's business.
//!
//! The answer has the shape of the IETF draft "Health Check Response Format for HTTP APIs" (draft-inadarei-api-health-
//! check), which Gitea, Kubernetes operators' tools and uptime monitors read: a `status` of `pass`, `warn` or `fail`,
//! and `checks`, each with its own status, what was seen and, where it is not `pass`, why (`output`). Each check is
//! also the item every list of checks gives (`checks.rs`: `name`, `status`, `words`, `fix`), so a reader of
//! `workroom doctor --json` reads it the same way. The HTTP status is 200 for
//! `pass` and `warn` and 503 for `fail`, so a monitor that reads only that gets the one thing it needs.
//!
//! Each check is quick and changes nothing: the database answers a question, the record checks out (the same check as
//! the page's, which goes on from the last one), the data folder has room to write, the thread that looks at the
//! clock (schedules, usage-limit resets, the daily look at merged work) has looked lately, and "Before you start" is
//! accepted (no agent starts until it is), and a backup was made in the last two days (`backup.rs`). It says nothing of the agents' sign-ins: the Agents page asks the programs.

use super::*;
use crate::checks::{check, Check, Status};

/// Below this much free space where Workroom keeps its data, the answer is `fail`: the record and the database are
/// written there, and a write that cannot be made stops the work.
pub const FAIL_SPACE: u64 = 512 << 20;
/// The clock thread looks every few seconds; one that has not looked for this long is stuck.
pub const CLOCK_LATE_SECS: i64 = 120;
/// Backups are made daily; when the newest is older than two days, one was missed.
pub const BACKUP_LATE_SECS: i64 = 2 * 24 * 3600;

/// One check of the answer: the same item as every list of checks gives (`checks.rs`), with what the draft adds:
/// what was seen as a value and its unit, when, and, where it is not `pass`, the words again as `output`, which is
/// where a monitor that follows the draft looks.
fn entry(c: &Check, value: Value, unit: &str, now: i64) -> Value {
    let mut v = c.json();
    v["observedValue"] = value;
    if !unit.is_empty() {
        v["observedUnit"] = json!(unit);
    }
    v["time"] = json!(now);
    if c.status != Status::Pass {
        v["output"] = json!(c.words);
    }
    json!([v])
}

/// The record's check, from the answer of `Engine::verify` or the reason it could not be given. `GET /api/health`
/// and `GET /api/record/verify` both say it in these words.
pub(crate) fn record_check(verified: Result<&Value, &str>) -> Check {
    const NAME: &str = "record:intact";
    match verified {
        Ok(v) if v["ok"] == true => check(
            NAME,
            Status::Pass,
            format!(
                "the record checks out: {} entries, each chained to the one before, {} matched against the second copy",
                v["entries"], v["anchored"]
            ),
            vec![],
        ),
        Ok(v) => check(
            NAME,
            Status::Fail,
            format!(
                "the record does not check out: {} problem(s); `workroom record verify` names them",
                v["problems"].as_array().map_or(0, Vec::len)
            ),
            v["command"].as_str().map(|c| vec![c.to_string()]).unwrap_or_default(),
        ),
        Err(why) => check(NAME, Status::Fail, format!("the record could not be checked: {why}"), vec![]),
    }
}

impl Engine {
    /// How this Workroom is, and whether it can go on with its work.
    pub fn health(&self) -> Value {
        let now = now();
        let started = self.started_ts;
        let mut checks = serde_json::Map::new();
        let mut add = |c: Check, value: Value, unit: &str| {
            checks.insert(c.name.into(), entry(&c, value, unit, now));
        };

        let db = self.db(|c| {
            db::one(
                c,
                "SELECT COUNT(*) AS n FROM turns WHERE state = 'running'",
                [],
            )
        });
        let running = match &db {
            Ok(r) => r.as_ref().and_then(|r| r["n"].as_i64()).unwrap_or(0),
            Err(_) => 0,
        };
        const DB: &str = "database:responsive";
        match db {
            Ok(_) => add(
                check(DB, Status::Pass, "the database answers", vec![]),
                json!(true),
                "",
            ),
            Err(e) => add(
                check(
                    DB,
                    Status::Fail,
                    format!("the database does not answer: {}", e.text),
                    vec![],
                ),
                json!(false),
                "",
            ),
        }

        let verified = self.verify(false);
        let entries = verified
            .as_ref()
            .map_or(Value::Null, |v| v["entries"].clone());
        let unit = if entries.is_null() { "" } else { "entries" };
        add(
            record_check(verified.as_ref().map_err(|e| e.text.as_str())),
            entries,
            unit,
        );

        const DISK: &str = "disk:free";
        let free = crate::doctor::free_bytes(&self.home);
        let disk = match free {
            Some(n) if n < FAIL_SPACE => check(
                DISK,
                Status::Fail,
                format!(
                    "only {} MB free where Workroom keeps its data: writes will fail",
                    n >> 20
                ),
                vec![],
            ),
            Some(n) if n < crate::doctor::LOW_SPACE => check(
                DISK,
                Status::Warn,
                format!(
                    "only {} MB free where Workroom keeps its data: a task's copy may not fit",
                    n >> 20
                ),
                vec![],
            ),
            Some(n) => check(
                DISK,
                Status::Pass,
                format!("{} MB free where Workroom keeps its data", n >> 20),
                vec![],
            ),
            None => check(
                DISK,
                Status::Warn,
                "the free space could not be read",
                vec![],
            ),
        };
        add(disk, free.map_or(Value::Null, |n| json!(n)), "bytes");

        const CLOCK: &str = "clock:looked";
        let ticked = self.ticked.load(Ordering::Relaxed);
        let late = now - if ticked == 0 { started } else { ticked };
        let clock = if late > CLOCK_LATE_SECS {
            check(
                CLOCK,
                Status::Fail,
                format!("the thread that starts schedules and resumes work after a usage limit has not looked for {late} s"),
                vec![],
            )
        } else {
            check(
                CLOCK,
                Status::Pass,
                format!("the thread that starts schedules and resumes work after a usage limit looked {late} s ago"),
                vec![],
            )
        };
        add(clock, json!(late), "s");

        const BACKUP: &str = "backup:recent";
        let keep = self.agents().backup_keep;
        // One dated later than now (the clock was wrong when it was made) is not recent.
        let newest = crate::backup::newest_by(&self.home, now);
        let age = newest.map_or(Value::Null, |t| json!(now - t));
        let backup = match newest {
            _ if keep == 0 => check(
                BACKUP,
                Status::Pass,
                "backups are off (backup.keep is 0)",
                vec![],
            ),
            Some(t) if now - t <= BACKUP_LATE_SECS => check(
                BACKUP,
                Status::Pass,
                format!("the newest backup is {} hours old", (now - t) / 3600),
                vec![],
            ),
            None if now - started <= BACKUP_LATE_SECS => {
                check(BACKUP, Status::Pass, "no backup has been made yet", vec![])
            }
            Some(t) => check(
                BACKUP,
                Status::Warn,
                format!(
                    "the newest backup is {} hours old; the record says why the last one failed",
                    (now - t) / 3600
                ),
                vec![],
            ),
            None => check(
                BACKUP,
                Status::Warn,
                "no backup has been made; the record says why",
                vec![],
            ),
        };
        add(backup, if keep == 0 { Value::Null } else { age }, "s");

        const CONSENT: &str = "consent:accepted";
        let accepted = self.consent_view().is_ok_and(|v| v["accepted"] == true);
        let consent = if accepted {
            check(
                CONSENT,
                Status::Pass,
                "\"Before you start\" is accepted",
                vec![],
            )
        } else {
            check(
                CONSENT,
                Status::Warn,
                "\"Before you start\" is not accepted: no agent starts until it is",
                vec![],
            )
        };
        add(consent, json!(accepted), "");

        let worst = checks
            .values()
            .filter_map(|c| c[0]["status"].as_str())
            .map(|s| match s {
                "fail" => 2,
                "warn" => 1,
                _ => 0,
            })
            .max()
            .unwrap_or(0);
        let status = ["pass", "warn", "fail"][worst];
        json!({
            "status": status,
            "version": env!("CARGO_PKG_VERSION"),
            "description": "Workroom",
            "uptime_s": now - started,
            "running_turns": running,
            "checks": checks,
        })
    }
}
