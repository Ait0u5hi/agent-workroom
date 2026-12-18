//! One check, as every list of checks says it: `workroom doctor` and its page (`GET /api/doctor`), the first-project
//! checks (`POST /api/projects/check`), `GET /api/health` and the record's own check (`GET /api/record/verify`).
//!
//! A check has a name, a status (`pass`, `warn` or `fail`, the words of the IETF health-check draft that
//! `/api/health` follows), what was seen in words, and, under a warning or failure, the lines that fix it (under a
//! pass, the lines of something it offers, such as the setting that shows a tool to agents). As data it
//! is always the same object, from [`Check::json`]:
//!
//!   {"name": "socat", "status": "fail", "words": "socat is not installed ...", "fix": ["sudo apt-get install socat"]}
//!
//! `fix` is left out when there is nothing to do.

use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    Pass,
    Warn,
    Fail,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Pass => "pass",
            Status::Warn => "warn",
            Status::Fail => "fail",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Check {
    pub name: &'static str,
    pub status: Status,
    pub words: String,
    /// Lines to show under a warning or failure: commands to run and why.
    pub fix: Vec<String>,
}

pub fn check(
    name: &'static str,
    status: Status,
    words: impl Into<String>,
    fix: Vec<String>,
) -> Check {
    Check {
        name,
        status,
        words: words.into(),
        fix,
    }
}

impl Check {
    /// The check as data: the one shape every answer that lists checks gives.
    pub fn json(&self) -> Value {
        let mut v = json!({"name": self.name, "status": self.status.word(), "words": self.words});
        if !self.fix.is_empty() {
            v["fix"] = json!(self.fix);
        }
        v
    }
}

/// The worst status among the checks; `pass` when there are none.
pub fn worst(checks: &[Check]) -> Status {
    checks
        .iter()
        .map(|c| c.status)
        .max()
        .unwrap_or(Status::Pass)
}

/// How many of the checks fail.
pub fn blocking(checks: &[Check]) -> usize {
    checks.iter().filter(|c| c.status == Status::Fail).count()
}

/// A list of checks as data: `ok` while none fails, the worst `status`, and each check.
pub fn list_json(checks: &[Check]) -> Value {
    json!({
        "ok": blocking(checks) == 0,
        "status": worst(checks).word(),
        "checks": checks.iter().map(Check::json).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_is_one_shape_and_says_its_fix_only_when_there_is_one() {
        let passed = check("git", Status::Pass, "git version 2.43.0", vec![]);
        assert_eq!(
            passed.json(),
            json!({"name": "git", "status": "pass", "words": "git version 2.43.0"})
        );
        let failed = check(
            "socat",
            Status::Fail,
            "socat is not installed",
            vec!["sudo apt-get install socat".into()],
        );
        assert_eq!(
            failed.json(),
            json!({"name": "socat", "status": "fail", "words": "socat is not installed",
                   "fix": ["sudo apt-get install socat"]})
        );
        let warned = check("systemd", Status::Warn, "no systemd user session", vec![]);
        let all = [passed, failed, warned];
        assert_eq!(worst(&all), Status::Fail);
        assert_eq!(worst(&all[..1]), Status::Pass);
        assert_eq!(worst(&[]), Status::Pass);
        let list = list_json(&all);
        assert_eq!(list["ok"], false);
        assert_eq!(list["status"], "fail");
        assert_eq!(list["checks"][1]["status"], "fail");
        assert_eq!(list["checks"][2]["status"], "warn");
    }
}
