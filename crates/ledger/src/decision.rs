//! Decision entries: one line in the record for each pick an agent or a person makes while doing a task, and the
//! weekly count of picks and reversals per area that is read back from them.
//!
//! An entry has the action `decision`, the subject `area:<area>`, and this detail:
//!
//! - `area`: what the pick is about (`ci`, `tests`, `deps`, ...), a short free word;
//! - `options`: the options weighed, two or more, each named once;
//! - `choice`: the option picked, one of `options`;
//! - `reason`: why, in a sentence;
//! - `tier`: 1 (made alone), 2 (made and reported), 3 (asked before acting);
//! - `reversible`: true or false;
//! - `reverses` (optional): the number of an earlier decision in the same area that this one undoes.
//!
//! A reversal is itself a pick, so it counts once in `picks` and once in `reversals` of the week it was written.

use std::collections::BTreeMap;

use crate::chain::read_all;
use crate::json::{Map, Value};

/// The action every decision entry carries.
pub const ACTION: &str = "decision";

/// What a caller gives for a new decision.
pub struct Decision {
    pub area: String,
    pub options: Vec<String>,
    pub choice: String,
    pub reason: String,
    pub tier: u8,
    pub reversible: bool,
    pub reverses: Option<u64>,
}

/// The subject a decision entry carries.
pub fn subject(area: &str) -> String {
    format!("area:{area}")
}

fn bad(why: &str) -> Result<Map, String> {
    Err(format!("decision refused: {why}"))
}

/// Check a decision against the record it will join (`existing`, the record's text) and give its detail. Nothing
/// is written here; a refusal names the field that is wrong.
pub fn detail(d: &Decision, existing: &str) -> Result<Map, String> {
    let area = d.area.trim();
    if area.is_empty() || area.chars().any(char::is_whitespace) {
        return bad("area must be one word, not empty");
    }
    let mut seen = Vec::new();
    for o in &d.options {
        let o = o.trim();
        if o.is_empty() {
            return bad("an option is empty");
        }
        if seen.contains(&o) {
            return bad(&format!("option {o:?} is named twice"));
        }
        seen.push(o);
    }
    if seen.len() < 2 {
        return bad("name at least two options (the one picked and what it was picked over)");
    }
    if !seen.contains(&d.choice.trim()) {
        return bad("choice must be one of the options");
    }
    if d.reason.trim().is_empty() {
        return bad("reason is empty");
    }
    if !(1..=3).contains(&d.tier) {
        return bad(
            "tier must be 1 (made alone), 2 (made and reported) or 3 (asked before acting)",
        );
    }
    if let Some(n) = d.reverses {
        let earlier = read_all(existing)
            .map_err(|e| format!("decision refused: the record cannot be read: {e}"))?;
        let found = earlier
            .iter()
            .find(|m| m.get("seq") == Some(&Value::Int(n.to_string())));
        match found {
            None => return bad(&format!("reverses {n}: there is no entry {n}")),
            Some(m) if m.get("action").and_then(Value::as_str) != Some(ACTION) => {
                return bad(&format!("reverses {n}: entry {n} is not a decision"))
            }
            Some(m) => {
                let its_area = m
                    .get("detail")
                    .and_then(Value::as_object)
                    .and_then(|x| x.get("area"))
                    .and_then(Value::as_str);
                if its_area != Some(area) {
                    return bad(&format!(
                        "reverses {n}: entry {n} is about area {}, not {area}",
                        its_area.unwrap_or("?")
                    ));
                }
            }
        }
    }
    let mut m = Map::new();
    m.insert("area".into(), Value::Str(area.into()));
    m.insert(
        "options".into(),
        Value::Array(seen.iter().map(|s| Value::Str((*s).into())).collect()),
    );
    m.insert("choice".into(), Value::Str(d.choice.trim().into()));
    m.insert("reason".into(), Value::Str(d.reason.trim().into()));
    m.insert("tier".into(), Value::Int(d.tier.to_string()));
    m.insert("reversible".into(), Value::Bool(d.reversible));
    if let Some(n) = d.reverses {
        m.insert("reverses".into(), Value::Int(n.to_string()));
    }
    Ok(m)
}

/// One row of the weekly count.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct WeekRow {
    /// The Monday (UTC) the week starts on, `YYYY-MM-DD`.
    pub week: String,
    pub area: String,
    pub picks: u64,
    pub reversals: u64,
    /// Picks by tier: index 0 is tier 1.
    pub by_tier: [u64; 3],
}

/// The days since 1970-01-01 as a civil date (H. Hinnant's `civil_from_days`).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// The Monday (UTC) of the week a Unix time falls in. 1970-01-01 was a Thursday.
pub fn week_of(ts: i64) -> String {
    let day = ts.div_euclid(86_400);
    let monday = day - (day + 3).rem_euclid(7);
    let (y, m, d) = civil(monday);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Count the decision entries of a record by week and area, oldest week first. Other entries are passed over. An
/// entry that says it is a decision but lacks an area or a time is an error, not skipped, so a damaged line is not
/// silently left out of the count.
pub fn weekly(text: &str) -> Result<Vec<WeekRow>, String> {
    let mut rows: BTreeMap<(String, String), WeekRow> = BTreeMap::new();
    for (i, m) in read_all(text)?.iter().enumerate() {
        if m.get("action").and_then(Value::as_str) != Some(ACTION) {
            continue;
        }
        // Named by its entry number where it has one (blank lines make a count of entries differ from the
        // file's line numbers), else by its place among the entries.
        let line = match m.get("seq") {
            Some(Value::Int(s)) => format!("entry {s}"),
            _ => format!("entry number {} in the file", i + 1),
        };
        let ts = match m.get("ts") {
            Some(Value::Int(s)) => s
                .parse::<i64>()
                .map_err(|_| format!("decision {line}: ts is out of range"))?,
            _ => return Err(format!("decision {line}: no ts")),
        };
        let d = m
            .get("detail")
            .and_then(Value::as_object)
            .ok_or(format!("decision {line}: no detail"))?;
        let area = d
            .get("area")
            .and_then(Value::as_str)
            .ok_or(format!("decision {line}: no area"))?;
        let tier = match d.get("tier") {
            Some(Value::Int(s)) => s.parse::<usize>().ok().filter(|t| (1..=3).contains(t)),
            _ => None,
        }
        .ok_or(format!("decision {line}: tier is not 1, 2 or 3"))?;
        let week = week_of(ts);
        let row = rows
            .entry((week.clone(), area.to_string()))
            .or_insert_with(|| WeekRow {
                week,
                area: area.to_string(),
                picks: 0,
                reversals: 0,
                by_tier: [0; 3],
            });
        row.picks += 1;
        row.by_tier[tier - 1] += 1;
        if d.contains_key("reverses") {
            row.reversals += 1;
        }
    }
    Ok(rows.into_values().collect())
}

/// The weekly count as a table a person reads.
pub fn weekly_text(rows: &[WeekRow]) -> String {
    if rows.is_empty() {
        return "No decisions recorded.\n".into();
    }
    let w = rows.iter().map(|r| r.area.len()).max().unwrap_or(4).max(4);
    let mut out = format!(
        "{:<10}  {:<w$}  {:>5}  {:>9}  {:>6}  {:>6}  {:>6}\n",
        "week of", "area", "picks", "reversals", "tier 1", "tier 2", "tier 3"
    );
    for r in rows {
        out += &format!(
            "{:<10}  {:<w$}  {:>5}  {:>9}  {:>6}  {:>6}  {:>6}\n",
            r.week, r.area, r.picks, r.reversals, r.by_tier[0], r.by_tier[1], r.by_tier[2]
        );
    }
    out
}

/// The weekly count as canonical JSON: `{"weeks":[{"area":..,"picks":..,"reversals":..,"tiers":[..],"week":..}]}`.
pub fn weekly_json(rows: &[WeekRow]) -> Result<String, String> {
    let list = rows
        .iter()
        .map(|r| {
            let mut m = Map::new();
            m.insert("week".into(), Value::Str(r.week.clone()));
            m.insert("area".into(), Value::Str(r.area.clone()));
            m.insert("picks".into(), Value::Int(r.picks.to_string()));
            m.insert("reversals".into(), Value::Int(r.reversals.to_string()));
            m.insert(
                "tiers".into(),
                Value::Array(
                    r.by_tier
                        .iter()
                        .map(|n| Value::Int(n.to_string()))
                        .collect(),
                ),
            );
            Value::Object(m)
        })
        .collect();
    let mut top = Map::new();
    top.insert("weeks".into(), Value::Array(list));
    Ok(crate::json::canonical(&Value::Object(top))? + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(options: &[&str], choice: &str) -> Decision {
        Decision {
            area: "ci".into(),
            options: options.iter().map(|s| s.to_string()).collect(),
            choice: choice.into(),
            reason: "faster".into(),
            tier: 1,
            reversible: true,
            reverses: None,
        }
    }

    #[test]
    fn weeks_start_on_monday_utc() {
        assert_eq!(week_of(0), "1969-12-29"); // Thursday 1970-01-01
        assert_eq!(week_of(1_796_601_600), "2026-12-07"); // Monday 2026-12-07 00:00 UTC
        assert_eq!(week_of(1_796_601_599), "2026-11-30"); // one second before
        assert_eq!(week_of(1_797_206_399), "2026-12-07"); // Sunday 2026-12-13 23:59:59 UTC
        assert_eq!(week_of(951_782_400), "2000-02-28"); // Tuesday 2000-02-29
    }

    #[test]
    fn a_good_decision_gives_its_detail() {
        let m = detail(&dec(&["a", "b"], "b"), "").unwrap();
        assert_eq!(m.get("choice"), Some(&Value::Str("b".into())));
        assert_eq!(m.get("tier"), Some(&Value::Int("1".into())));
        assert!(!m.contains_key("reverses"));
    }

    #[test]
    fn each_bad_field_is_refused_by_name() {
        let cases: Vec<(Decision, &str)> = vec![
            (dec(&["a"], "a"), "at least two options"),
            (dec(&["a", "a"], "a"), "named twice"),
            (dec(&["a", ""], "a"), "an option is empty"),
            (dec(&["a", "b"], "c"), "choice must be one of"),
            (
                Decision {
                    reason: " ".into(),
                    ..dec(&["a", "b"], "a")
                },
                "reason is empty",
            ),
            (
                Decision {
                    tier: 4,
                    ..dec(&["a", "b"], "a")
                },
                "tier must be",
            ),
            (
                Decision {
                    area: "two words".into(),
                    ..dec(&["a", "b"], "a")
                },
                "area must be one word",
            ),
            (
                Decision {
                    reverses: Some(9),
                    ..dec(&["a", "b"], "a")
                },
                "there is no entry 9",
            ),
        ];
        for (d, want) in cases {
            let e = detail(&d, "").unwrap_err();
            assert!(e.contains(want), "{e} lacks {want}");
        }
    }

    #[test]
    fn a_reversal_must_name_an_earlier_decision_in_its_area() {
        let rec = concat!(
            r#"{"action":"task.created","detail":{},"seq":1,"ts":1}"#,
            "\n",
            r#"{"action":"decision","detail":{"area":"deps","tier":1},"seq":2,"ts":1}"#,
            "\n",
            r#"{"action":"decision","detail":{"area":"ci","tier":1},"seq":3,"ts":1}"#,
            "\n"
        );
        let r = |n| {
            detail(
                &Decision {
                    reverses: Some(n),
                    ..dec(&["a", "b"], "a")
                },
                rec,
            )
        };
        assert!(r(1).unwrap_err().contains("not a decision"));
        assert!(r(2).unwrap_err().contains("about area deps, not ci"));
        assert_eq!(r(3).unwrap().get("reverses"), Some(&Value::Int("3".into())));
    }

    #[test]
    fn the_count_groups_by_week_and_area() {
        let mon = 1_796_601_600; // 2026-12-07
        let line = |seq: u32, ts: i64, area: &str, tier: u8, rev: bool| {
            let r = if rev { r#","reverses":1"# } else { "" };
            format!(
                r#"{{"action":"decision","detail":{{"area":"{area}","tier":{tier}{r}}},"seq":{seq},"ts":{ts}}}"#
            )
        };
        let text = [
            line(1, mon - 10, "ci", 1, false),
            r#"{"action":"task.created","detail":{},"seq":2,"ts":1796601700}"#.into(),
            line(3, mon + 5, "ci", 2, false),
            line(4, mon + 6, "ci", 1, true),
            line(5, mon + 7, "deps", 3, false),
        ]
        .join("\n");
        let rows = weekly(&text).unwrap();
        assert_eq!(
            rows,
            vec![
                WeekRow {
                    week: "2026-11-30".into(),
                    area: "ci".into(),
                    picks: 1,
                    reversals: 0,
                    by_tier: [1, 0, 0]
                },
                WeekRow {
                    week: "2026-12-07".into(),
                    area: "ci".into(),
                    picks: 2,
                    reversals: 1,
                    by_tier: [1, 1, 0]
                },
                WeekRow {
                    week: "2026-12-07".into(),
                    area: "deps".into(),
                    picks: 1,
                    reversals: 0,
                    by_tier: [0, 0, 1]
                },
            ]
        );
        assert!(weekly_text(&rows).contains("2026-12-07  ci        2          1"));
        assert_eq!(weekly_text(&[]), "No decisions recorded.\n");
    }

    #[test]
    fn a_damaged_decision_is_an_error_not_a_gap() {
        let e = weekly(r#"{"action":"decision","detail":{"tier":1},"seq":1,"ts":1}"#).unwrap_err();
        assert!(e.contains("decision entry 1: no area"), "{e}");
    }
}
