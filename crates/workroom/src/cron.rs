//! A cron line of five fields, and the next time it names.
//!
//!   minute hour day-of-month month day-of-week
//!
//! Each field is `*`, a number, a range `a-b`, a step `*/n` or `a-b/n`, or several of these split at commas. Months
//! and days of the week may be written by their first three letters in English (`jan`, `mon`); Sunday is 0 or 7.
//! When both the day of the month and the day of the week are narrowed, a day that matches either one counts, as
//! cron has always had it. There are no seconds, no years, no `@daily` and no `L`, `W`, `#` or `?`.
//!
//! The reader is this file, small enough to read whole and tested below; a cron crate would bring a second date
//! library with it. The calendar and the time zones are `jiff`'s, which reads the machine's own time zone files:
//! a line is in UTC unless a zone is named (`Europe/Berlin`), and a zone the machine does not know is said, not
//! guessed. A time that a clock change skips happens at the first moment after it; a time that a clock change
//! brings twice happens the first time only.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::Timestamp;

/// How far ahead a next time is looked for: a line that names no day in eight years (`0 0 30 2 *`) has none.
const YEARS_AHEAD: i32 = 8;
const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

/// A line as read: for each field, which of its values count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cron {
    minutes: u64,
    hours: u32,
    days: u32,
    months: u16,
    weekdays: u8,
    /// Whether the day of the month, and the day of the week, are narrowed (not `*`).
    day_set: bool,
    weekday_set: bool,
}

fn number(text: &str, names: &[&str], base: u32) -> Option<u32> {
    let lower = text.to_ascii_lowercase();
    match names.iter().position(|n| *n == lower) {
        Some(at) => Some(at as u32 + base),
        None if !text.is_empty() && text.len() <= 2 && text.bytes().all(|b| b.is_ascii_digit()) => {
            text.parse().ok()
        }
        None => None,
    }
}

/// One field as a set of bits, and whether it is narrowed.
fn field(
    text: &str,
    what: &str,
    min: u32,
    max: u32,
    names: &[&str],
) -> Result<(u64, bool), String> {
    let wrong = |why: &str| format!("{what} {text:?}: {why}");
    let mut bits = 0u64;
    let mut narrowed = false;
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => {
                let n = number(step, &[], 0)
                    .filter(|n| *n >= 1)
                    .ok_or_else(|| wrong("a step is a number from 1"))?;
                (range, n)
            }
            None => (part, 1),
        };
        let (from, to) = if range == "*" {
            narrowed |= step > 1;
            (min, max)
        } else {
            narrowed = true;
            let one = |t: &str| {
                number(t, names, min).ok_or_else(|| wrong(&format!("{t:?} is not a value of it")))
            };
            match range.split_once('-') {
                Some((a, b)) => (one(a)?, one(b)?),
                // `5/15` is from 5 on, as cron has it.
                None if part.contains('/') => (one(range)?, max),
                None => (one(range)?, one(range)?),
            }
        };
        if from < min || to > max || from > to {
            return Err(wrong(&format!("it goes from {min} to {max}")));
        }
        let mut v = from;
        while v <= to {
            bits |= 1 << v;
            v += step;
        }
    }
    Ok((bits, narrowed))
}

impl Cron {
    pub fn parse(line: &str) -> Result<Cron, String> {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = fields.as_slice() else {
            return Err(format!(
                "a cron line has five fields (minute hour day month weekday), and {line:?} has {}",
                fields.len()
            ));
        };
        if line.len() > 200 {
            return Err("a cron line is at most 200 bytes".into());
        }
        let (minutes, _) = field(minute, "minute", 0, 59, &[])?;
        let (hours, _) = field(hour, "hour", 0, 23, &[])?;
        let (days, day_set) = field(day, "day of the month", 1, 31, &[])?;
        let (months, _) = field(month, "month", 1, 12, &MONTHS)?;
        let (weekdays, weekday_set) = field(weekday, "day of the week", 0, 7, &DAYS)?;
        // Sunday is 0 and 7.
        let weekdays = (weekdays | (weekdays >> 7)) & 0x7f;
        Ok(Cron {
            minutes,
            hours: hours as u32,
            days: days as u32,
            months: months as u16,
            weekdays: weekdays as u8,
            day_set,
            weekday_set,
        })
    }

    fn day_counts(&self, d: Date) -> bool {
        if self.months & (1 << d.month()) == 0 {
            return false;
        }
        let by_day = self.days & (1 << d.day()) != 0;
        let by_weekday = self.weekdays & (1 << d.weekday().to_sunday_zero_offset()) != 0;
        match (self.day_set, self.weekday_set) {
            (true, true) => by_day || by_weekday,
            _ => by_day && by_weekday,
        }
    }

    /// The first time after `after` (seconds since 1970) that the line names, in the zone. None: it names no time
    /// in the next eight years.
    pub fn next_after(&self, after: i64, tz: &TimeZone) -> Option<i64> {
        let start = Timestamp::from_second(after)
            .ok()?
            .to_zoned_datetime(tz.clone());
        // A clock set back brings an hour of the day twice: the day before is looked at too, and anything not
        // after `after` is passed over.
        let mut day = start.date().yesterday().ok()?;
        let last_year = i32::from(day.year()) + YEARS_AHEAD;
        while i32::from(day.year()) <= last_year {
            if self.day_counts(day) {
                for hour in (0..24).filter(|h| self.hours & (1 << h) != 0) {
                    for minute in (0..60).filter(|m| self.minutes & (1 << m) != 0) {
                        let at = day
                            .at(hour, minute, 0, 0)
                            .to_zoned_datetime(tz.clone())
                            .ok()?
                            .timestamp()
                            .as_second();
                        if at > after {
                            return Some(at);
                        }
                    }
                }
            }
            day = day.tomorrow().ok()?;
        }
        None
    }
}

/// The zone a schedule names, as this machine knows it. Empty and `UTC` need no time zone files.
pub fn zone(name: &str) -> Result<TimeZone, String> {
    if name.is_empty() || name == "UTC" {
        return Ok(TimeZone::UTC);
    }
    TimeZone::get(name).map_err(|_| {
        format!("this machine does not know the time zone {name:?} (its names are as in /usr/share/zoneinfo, such as Europe/Berlin)")
    })
}

/// Could this be a zone's name? Checked in a workflow file, which is read the same on every machine: whether this
/// machine knows the zone is `zone`.
pub fn zone_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with(['/', '.', '-'])
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/_+-".contains(&b))
}

/// A time as text, in UTC: `2026-03-01T09:00:00Z`.
pub fn utc_text(ts: i64) -> String {
    Timestamp::from_second(ts)
        .map(|t| t.to_string())
        .unwrap_or_default()
}

/// Seconds since 1970 of a day and time in UTC, for the tests here and elsewhere.
#[cfg(test)]
pub fn utc(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> i64 {
    jiff::civil::date(year, month, day)
        .at(hour, minute, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
        .timestamp()
        .as_second()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(line: &str, after: i64) -> String {
        let c = Cron::parse(line).unwrap_or_else(|e| panic!("{line}: {e}"));
        c.next_after(after, &TimeZone::UTC)
            .map(utc_text)
            .unwrap_or_else(|| "never".into())
    }

    #[test]
    fn a_line_names_its_next_time() {
        // A Monday.
        let t = utc(2026, 3, 2, 10, 30);
        assert_eq!(next("* * * * *", t), "2026-03-02T10:31:00Z");
        assert_eq!(next("*/15 * * * *", t), "2026-03-02T10:45:00Z");
        assert_eq!(next("0 9 * * *", t), "2026-03-03T09:00:00Z");
        assert_eq!(
            next("30 10 * * *", t),
            "2026-03-03T10:30:00Z",
            "never the moment itself"
        );
        assert_eq!(
            next("0 9 * * 1-5", utc(2026, 3, 6, 9, 0)),
            "2026-03-09T09:00:00Z"
        );
        assert_eq!(next("0 9 * * mon,FRI", t), "2026-03-06T09:00:00Z");
        assert_eq!(next("0 0 1 jan *", t), "2027-01-01T00:00:00Z");
        assert_eq!(next("5,35 8-9 * * *", t), "2026-03-03T08:05:00Z");
        assert_eq!(next("10/20 * * * *", t), "2026-03-02T10:50:00Z");
        assert_eq!(
            next("0 0 * * 7", t),
            "2026-03-08T00:00:00Z",
            "Sunday is 7 as well as 0"
        );
        assert_eq!(next("0 0 * * 0", t), "2026-03-08T00:00:00Z");
        assert_eq!(next("0 12 29 2 *", t), "2028-02-29T12:00:00Z", "a leap day");
        assert_eq!(next("0 0 30 2 *", t), "never");
        // The day of the month and the day of the week, both narrowed: either counts.
        assert_eq!(next("0 0 13 * fri", t), "2026-03-06T00:00:00Z");
        assert_eq!(next("0 0 13 * *", t), "2026-03-13T00:00:00Z");
        // A step over every day narrows the day too.
        assert_eq!(next("0 0 */10 * *", t), "2026-03-11T00:00:00Z");
    }

    #[test]
    fn a_line_that_is_wrong_says_which_field() {
        for (line, said) in [
            ("* * * *", "five fields"),
            ("* * * * * *", "five fields"),
            ("60 * * * *", "minute"),
            ("* 24 * * *", "hour"),
            ("* * 0 * *", "day of the month"),
            ("* * * 13 *", "month"),
            ("* * * * 8", "day of the week"),
            ("*/0 * * * *", "a step is a number from 1"),
            ("5-1 * * * *", "minute"),
            ("a * * * *", "minute"),
            ("* * * mon *", "month"),
            ("1,,2 * * * *", "minute"),
            ("@daily", "five fields"),
            ("-1 * * * *", "minute"),
            ("999 * * * *", "minute"),
        ] {
            let e = Cron::parse(line).expect_err(line);
            assert!(e.contains(said), "{line}: {e}");
        }
    }

    #[test]
    fn a_named_zone_keeps_its_own_clock_through_a_change() {
        let Ok(berlin) = zone("Europe/Berlin") else {
            eprintln!("NOT RUN: this machine has no time zone files");
            return;
        };
        let nine = Cron::parse("0 9 * * *").unwrap();
        // Winter: 09:00 in Berlin is 08:00 UTC. Summer: 07:00 UTC.
        assert_eq!(
            nine.next_after(utc(2026, 1, 10, 0, 0), &berlin)
                .map(utc_text)
                .unwrap(),
            "2026-01-10T08:00:00Z"
        );
        assert_eq!(
            nine.next_after(utc(2026, 7, 10, 0, 0), &berlin)
                .map(utc_text)
                .unwrap(),
            "2026-07-10T07:00:00Z"
        );
        // 29 March 2026: the clock goes from 02:00 to 03:00. 02:30 does not happen: the first moment after it.
        let skipped = Cron::parse("30 2 * * *").unwrap();
        assert_eq!(
            skipped
                .next_after(utc(2026, 3, 28, 12, 0), &berlin)
                .map(utc_text)
                .unwrap(),
            "2026-03-29T01:30:00Z"
        );
        // 25 October 2026: 02:30 happens twice. The first time only, then the next day's.
        let first = skipped
            .next_after(utc(2026, 10, 24, 12, 0), &berlin)
            .unwrap();
        assert_eq!(utc_text(first), "2026-10-25T00:30:00Z");
        assert_eq!(
            skipped.next_after(first, &berlin).map(utc_text).unwrap(),
            "2026-10-26T01:30:00Z"
        );
        // Every minute goes on through the hour that happens twice.
        let every = Cron::parse("* * * * *").unwrap();
        assert_eq!(every.next_after(first, &berlin), Some(first + 60));
    }

    #[test]
    fn a_zone_is_named_as_the_zone_files_name_it() {
        assert!(zone("").is_ok() && zone("UTC").is_ok());
        assert!(zone("Mars/Olympus")
            .unwrap_err()
            .contains("does not know the time zone"));
        for ok in [
            "Europe/Berlin",
            "America/Argentina/Buenos_Aires",
            "Etc/GMT+1",
            "UTC",
        ] {
            assert!(zone_name_ok(ok), "{ok}");
        }
        for bad in ["", "/etc/passwd", "../x", "Europe/../x", "a b", "-x"] {
            assert!(!zone_name_ok(bad), "{bad}");
        }
    }
}
