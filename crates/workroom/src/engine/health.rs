//! `GET /api/health`: whether this Workroom can do its work, for a person, a deploy script or a monitor on the
//! machine. It is answered to the same callers as the rest of `/api/` (this user here, or a browser signed in with the
//! page password), never to anyone who can reach the port: what it says (free space, how many turns run) is no one
//! else's business.
//!
//! The answer has the shape of the IETF draft "Health Check Response Format for HTTP APIs" (draft-inadarei-api-health-
//! check), which Gitea, Kubernetes operators' tools and uptime monitors read: a `status` of `pass`, `warn` or `fail`,
//! and `checks`, each with its own status, what was seen and, where it is not `pass`, why. The HTTP status is 200 for
//! `pass` and `warn` and 503 for `fail`, so a monitor that reads only that gets the one thing it needs.
//!
//! Each check is quick and changes nothing: the database answers a question, the record checks out (the same check as
//! the page's, which goes on from the last one), the data folder has room to write, the thread that looks at the
//! clock (schedules, usage-limit resets, the daily look at merged work) has looked lately, and "Before you start" is
//! accepted (no agent starts until it is), and a backup was made in the last two days (`backup.rs`). It says nothing of the agents' sign-ins: the Agents page asks the programs.

use super::*;

/// Below this much free space where Workroom keeps its data, the answer is `fail`: the record and the database are
/// written there, and a write that cannot be made stops the work.
pub const FAIL_SPACE: u64 = 512 << 20;
/// The clock thread looks every few seconds; one that has not looked for this long is stuck.
pub const CLOCK_LATE_SECS: i64 = 120;
/// Backups are made daily; when the newest is older than two days, one was missed.
pub const BACKUP_LATE_SECS: i64 = 2 * 24 * 3600;

fn check(status: &str, value: Value, unit: &str, output: Option<String>) -> Value {
    let mut c = json!({"status": status, "observedValue": value, "time": now()});
    if !unit.is_empty() {
        c["observedUnit"] = json!(unit);
    }
    if let Some(o) = output {
        c["output"] = json!(o);
    }
    json!([c])
}

impl Engine {
    /// How this Workroom is, and whether it can go on with its work.
    pub fn health(&self) -> Value {
        let now = now();
        let started = self.started_ts;
        let mut checks = serde_json::Map::new();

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
        checks.insert(
            "database:responsive".into(),
            match db {
                Ok(_) => check("pass", json!(true), "", None),
                Err(e) => check(
                    "fail",
                    json!(false),
                    "",
                    Some(format!("the database does not answer: {}", e.text)),
                ),
            },
        );

        checks.insert(
            "record:intact".into(),
            match self.verify(false) {
                Ok(v) if v["ok"] == true => check("pass", v["entries"].clone(), "entries", None),
                Ok(v) => check(
                    "fail",
                    v["entries"].clone(),
                    "entries",
                    Some(format!(
                        "the record does not check out: {} problem(s); `workroom record verify` names them",
                        v["problems"].as_array().map_or(0, Vec::len)
                    )),
                ),
                Err(e) => check("fail", Value::Null, "", Some(format!("the record could not be checked: {}", e.text))),
            },
        );

        let free = crate::doctor::free_bytes(&self.home);
        checks.insert(
            "disk:free".into(),
            match free {
                Some(n) if n < FAIL_SPACE => check(
                    "fail",
                    json!(n),
                    "bytes",
                    Some(format!(
                        "only {} MB free where Workroom keeps its data: writes will fail",
                        n >> 20
                    )),
                ),
                Some(n) if n < crate::doctor::LOW_SPACE => check(
                    "warn",
                    json!(n),
                    "bytes",
                    Some(format!(
                        "only {} MB free where Workroom keeps its data: a task's copy may not fit",
                        n >> 20
                    )),
                ),
                Some(n) => check("pass", json!(n), "bytes", None),
                None => check(
                    "warn",
                    Value::Null,
                    "bytes",
                    Some("the free space could not be read".into()),
                ),
            },
        );

        let ticked = self.ticked.load(Ordering::Relaxed);
        let late = now - if ticked == 0 { started } else { ticked };
        checks.insert(
            "clock:looked".into(),
            if late > CLOCK_LATE_SECS {
                check(
                    "fail",
                    json!(late),
                    "s",
                    Some(format!(
                        "the thread that starts schedules and resumes work after a usage limit has not looked for {late} s"
                    )),
                )
            } else {
                check("pass", json!(late), "s", None)
            },
        );

        let keep = self.agents().backup_keep;
        let newest = crate::backup::list(&self.home).last().map(|(t, _)| *t);
        checks.insert(
            "backup:recent".into(),
            match newest {
                _ if keep == 0 => check("pass", Value::Null, "s", Some("backups are off (backup.keep is 0)".into())),
                Some(t) if now - t <= BACKUP_LATE_SECS => check("pass", json!(now - t), "s", None),
                None if now - started <= BACKUP_LATE_SECS => check("pass", Value::Null, "s", None),
                Some(t) => check(
                    "warn",
                    json!(now - t),
                    "s",
                    Some(format!("the newest backup is {} hours old; the record says why the last one failed", (now - t) / 3600)),
                ),
                None => check("warn", Value::Null, "s", Some("no backup has been made; the record says why".into())),
            },
        );

        let accepted = self.consent_view().is_ok_and(|v| v["accepted"] == true);
        checks.insert(
            "consent:accepted".into(),
            if accepted {
                check("pass", json!(true), "", None)
            } else {
                check(
                    "warn",
                    json!(false),
                    "",
                    Some(
                        "\"Before you start\" is not accepted: no agent starts until it is".into(),
                    ),
                )
            },
        );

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
