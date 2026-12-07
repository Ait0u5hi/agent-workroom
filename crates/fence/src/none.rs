//! No fence. The session is labelled as such everywhere it is shown, and starting one is refused unless a dated
//! allowance for that agent is on record.
//!
//! The rule is a function of what it is handed and nothing else: no variable of the environment, no file and no
//! clock is read here, so nothing ambient can switch it. The caller reads the allowance from the event record and
//! the time from its clock.

pub const LABEL: &str = "not fenced";
/// An allowance ends at most this long after it was recorded: it is dated, not standing.
pub const MAX_SECONDS: i64 = 30 * 24 * 60 * 60;
/// A record may be dated this far ahead of the clock that reads it (two clocks differ), and no further.
pub const CLOCK_SLACK: i64 = 300;

/// A recorded permission to run one agent with no fence, until a date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allowance {
    /// The agent it is for, as the organization names it.
    pub agent: String,
    /// When it was recorded, in seconds since 1970 (UTC).
    pub recorded_at: i64,
    /// The last second it holds.
    pub ends_at: i64,
    /// Why, in the words of whoever allowed it.
    pub reason: String,
    /// Where it stands in the event record (the event's hash).
    pub record: String,
}

/// The day of `seconds` since 1970, as `YYYY-MM-DD` (UTC), for a reason a person will read.
pub fn day(seconds: i64) -> String {
    // Days to a civil date, after Howard Hinnant's public-domain `civil_from_days`.
    let z = seconds.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// May `agent` be started with no fence at the time `now`? `Err` is the refusal, in words to show.
pub fn may_start(allowance: Option<&Allowance>, agent: &str, now: i64) -> Result<(), String> {
    let no = |why: String| {
        Err(format!(
            "starting {agent:?} outside a fence needs a dated allowance on record: {why}"
        ))
    };
    let Some(a) = allowance else {
        return no("there is none".to_string());
    };
    if agent.trim().is_empty() || a.agent != agent {
        return no(format!("the one given is for {:?}", a.agent));
    }
    if a.reason.trim().is_empty() {
        return no("the one given states no reason".to_string());
    }
    if a.record.trim().is_empty() {
        return no("the one given does not say where it is recorded".to_string());
    }
    if a.recorded_at > now.saturating_add(CLOCK_SLACK) {
        return no(format!(
            "the one given is dated {}, which is after today",
            day(a.recorded_at)
        ));
    }
    if a.ends_at <= a.recorded_at {
        return no("the one given ends before it begins".to_string());
    }
    if a.ends_at.saturating_sub(a.recorded_at) > MAX_SECONDS {
        return no(format!(
            "the one given runs for more than {} days; an allowance is dated, not standing",
            MAX_SECONDS / 86_400
        ));
    }
    if now > a.ends_at {
        return no(format!("the one given ended on {}", day(a.ends_at)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_796_256_000; // 2026-12-03 00:00:00 UTC

    fn good() -> Allowance {
        Allowance {
            agent: "antigravity".into(),
            recorded_at: NOW - 3_600,
            ends_at: NOW + 7 * 86_400,
            reason: "needs the desktop sign-in window until a login folder can be shared".into(),
            record: "sha256:0f3a".into(),
        }
    }

    #[test]
    fn days_are_named_as_a_calendar_names_them() {
        assert_eq!(day(0), "1970-01-01");
        assert_eq!(day(NOW), "2026-12-03");
        assert_eq!(day(NOW - 1), "2026-12-02");
        assert_eq!(day(951_782_400), "2000-02-29");
        assert_eq!(day(-1), "1969-12-31");
    }

    #[test]
    fn without_an_allowance_nothing_starts_outside_a_fence() {
        let why = may_start(None, "antigravity", NOW).expect_err("refused");
        assert!(why.contains("needs a dated allowance") && why.contains("there is none"));
    }

    #[test]
    fn a_dated_allowance_for_this_agent_lets_it_start_until_its_last_second() {
        let a = good();
        assert_eq!(may_start(Some(&a), "antigravity", NOW), Ok(()));
        assert_eq!(may_start(Some(&a), "antigravity", a.ends_at), Ok(()));
        let late = may_start(Some(&a), "antigravity", a.ends_at + 1).expect_err("ended");
        assert!(late.contains("ended on 2026-12-10"), "{late}");
    }

    #[test]
    fn every_fault_of_an_allowance_is_a_refusal() {
        type Spoil = fn(&mut Allowance);
        let cases: [(&str, Spoil, &str); 7] = [
            (
                "another agent",
                |a| a.agent = "codex".into(),
                "is for \"codex\"",
            ),
            ("no reason", |a| a.reason = "  ".into(), "states no reason"),
            (
                "not recorded",
                |a| a.record = String::new(),
                "where it is recorded",
            ),
            (
                "dated ahead",
                |a| a.recorded_at = NOW + CLOCK_SLACK + 1,
                "after today",
            ),
            (
                "ends before it begins",
                |a| a.ends_at = a.recorded_at,
                "ends before it begins",
            ),
            (
                "standing",
                |a| a.ends_at = a.recorded_at + MAX_SECONDS + 1,
                "dated, not standing",
            ),
            (
                "over",
                |a| {
                    a.recorded_at = NOW - 10 * 86_400;
                    a.ends_at = NOW - 1
                },
                "ended on",
            ),
        ];
        for (name, spoil, text) in cases {
            let mut a = good();
            spoil(&mut a);
            let why = may_start(Some(&a), "antigravity", NOW).expect_err(name);
            assert!(why.contains(text), "{name}: {why}");
        }
        // Control: the same allowance unspoiled, and at the two edges that must still hold.
        let mut edge = good();
        edge.recorded_at = NOW + CLOCK_SLACK;
        edge.ends_at = edge.recorded_at + MAX_SECONDS;
        assert_eq!(may_start(Some(&edge), "antigravity", NOW), Ok(()));
        assert!(
            may_start(Some(&good()), "", NOW).is_err(),
            "an agent with no name"
        );
    }
}
