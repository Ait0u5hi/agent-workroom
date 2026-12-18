//! Periods: the time zone a budget counts in, and where its day, week or month begins and ends.

use super::*;

// ---------------------------------------------------------------------------------------------- periods

/// The time zone of a budget: the one it names, from the system's time zone database, or the machine's own.
pub fn zone(name: Option<&str>) -> Result<TimeZone, String> {
    match name {
        Some(name) => TimeZone::get(name).map_err(|e| {
            format!("tz {name:?} is not a time zone this machine knows (a name like Europe/Berlin, or UTC): {e}")
        }),
        None => Ok(TimeZone::system()),
    }
}

pub(super) fn zoned(ts: i64, tz: &TimeZone) -> Result<ZonedDateTime, String> {
    Timestamp::from_second(ts)
        .map(|t| t.to_zoned_datetime(tz.clone()))
        .map_err(|e| format!("the time {ts} cannot be read: {e}"))
}

/// The period that holds `now` (seconds since 1970): its first second, and the first second after it. A day
/// starts at midnight, a week on Monday, a month on its first day, as the clocks of `tz` show it; where the
/// clocks skip midnight, the day starts at the first time there is. `total` starts at 0 and has no end.
pub fn bounds(period: Period, tz: &TimeZone, now: i64) -> Result<(i64, Option<i64>), String> {
    let err = |e: jiff::Error| format!("the period could not be worked out: {e}");
    if period == Period::Total {
        return Ok((0, None));
    }
    let day = zoned(now, tz)?.start_of_day().map_err(err)?;
    let (start, step) = match period {
        Period::Day => (day, Span::new().days(1)),
        Period::Week => {
            let back = i64::from(day.weekday().to_monday_zero_offset());
            let monday = day
                .checked_sub(Span::new().days(back))
                .and_then(|d| d.start_of_day())
                .map_err(err)?;
            (monday, Span::new().days(7))
        }
        _ => {
            let first = day
                .first_of_month()
                .and_then(|d| d.start_of_day())
                .map_err(err)?;
            (first, Span::new().months(1))
        }
    };
    let end = start
        .checked_add(step)
        .and_then(|d| d.start_of_day())
        .map_err(err)?;
    Ok((
        start.timestamp().as_second(),
        Some(end.timestamp().as_second()),
    ))
}

/// A time for a person: `2026-03-01 00:00 CET`.
pub fn shown(ts: i64, tz: &TimeZone) -> String {
    zoned(ts, tz)
        .map(|z| z.strftime("%Y-%m-%d %H:%M %Z").to_string())
        .unwrap_or_else(|_| ts.to_string())
}

/// `since` of a question about usage: a day (`2026-12-01`, from its midnight in the machine's time zone) or
/// seconds since 1970.
pub fn since_of(text: &str, tz: &TimeZone) -> Result<i64, String> {
    if let Ok(n) = text.parse::<i64>() {
        return Ok(n.max(0));
    }
    text.parse::<jiff::civil::Date>()
        .and_then(|d| d.to_zoned_datetime(tz.clone()))
        .map(|z| z.timestamp().as_second())
        .map_err(|_| format!("since is a day as 2026-12-01, or seconds since 1970 (got {text:?})"))
}
