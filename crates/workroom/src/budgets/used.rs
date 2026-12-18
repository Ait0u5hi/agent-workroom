//! How much of a budget is used in its period, and its view for the page.

use super::*;

// ---------------------------------------------------------------------------------------------- how much is used

/// Turns a budget counts that reported nothing of its measure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unknown {
    pub account: String,
    pub turns: i64,
    pub why: String,
}

/// What a budget has counted in one period.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub start: i64,
    pub end: Option<i64>,
    /// The sum of what was reported. Turns that reported nothing are in `unknown`, not here as 0.
    pub spent: f64,
    /// The turns counted, whatever they reported; a turn that is still running is one of them.
    pub turns: i64,
    pub unknown: Vec<Unknown>,
    /// Turns the person let through past the limit in this period that are not used yet.
    pub allowed_left: i64,
}

impl Status {
    pub fn percent(&self, b: &Budget) -> f64 {
        100.0 * self.spent / b.limit
    }

    /// At or past the limit.
    pub fn over(&self, b: &Budget) -> bool {
        self.spent >= b.limit
    }

    pub fn warns(&self, b: &Budget) -> bool {
        !self.over(b) && self.percent(b) >= f64::from(b.warn_at)
    }
}

/// The meter's state of a turn whose program never started: the sandbox refused it or ended before it. It used
/// nothing, and no budget counts it, not one in turns either: a fault of the machine is not a turn of an agent.
pub const NOT_STARTED: &str = "not_started";

fn window(b: &Budget, item: Option<i64>, start: i64, end: Option<i64>) -> (String, Vec<Sql>) {
    let (scope, mut values) = b.scope.condition(item);
    values.push(Sql::Integer(start));
    values.push(Sql::Integer(end.unwrap_or(i64::MAX)));
    (
        format!("{scope} AND started_ts >= ? AND started_ts < ? AND state != '{NOT_STARTED}'"),
        values,
    )
}

/// How much of a budget is used in the period that holds `now`. For an `item` budget, `item` says which item.
pub fn status(
    conn: &Connection,
    b: &Budget,
    item: Option<i64>,
    now: i64,
) -> Result<Status, String> {
    let tz = zone(b.tz.as_deref())?;
    let (start, end) = bounds(b.period, &tz, now)?;
    let (cond, values) = window(b, item, start, end);
    let value = match b.measure {
        Measure::Usd => "SUM(cost_usd)",
        Measure::Tokens => {
            "SUM(input_tokens + output_tokens + cache_read_tokens + cache_write_tokens)"
        }
        Measure::Turns => "COUNT(*)",
    };
    let sum = db::one(
        conn,
        &format!("SELECT {value} AS spent, COUNT(*) AS turns FROM meter WHERE {cond}"),
        params_from_iter(values.iter()),
    )?
    .unwrap_or_else(|| json!({}));
    let mut unknown = Vec::new();
    if let Some(why) = b.measure.why_column() {
        // A turn that still runs has not reported yet; that is not the same as reporting nothing.
        for row in db::rows(
            conn,
            &format!(
                "SELECT account, {why} AS why, COUNT(*) AS turns FROM meter WHERE {cond} AND state != 'running' \
                 AND {why} != '' GROUP BY account, {why} ORDER BY account, {why}"
            ),
            params_from_iter(values.iter()),
        )? {
            unknown.push(Unknown {
                account: row["account"].as_str().unwrap_or("").to_string(),
                turns: row["turns"].as_i64().unwrap_or(0),
                why: row["why"].as_str().unwrap_or("").to_string(),
            });
        }
    }
    let allowed_left = db::one(
        conn,
        "SELECT COALESCE(SUM(turns - used), 0) AS n FROM budget_allowed WHERE budget = ?1 AND period_start = ?2 AND item = ?3",
        params![b.id, start, item.filter(|_| b.scope == Scope::Item).unwrap_or(0)],
    )?
    .and_then(|r| r["n"].as_i64())
    .unwrap_or(0);
    Ok(Status {
        start,
        end,
        spent: sum["spent"].as_f64().unwrap_or(0.0),
        turns: sum["turns"].as_i64().unwrap_or(0),
        unknown,
        allowed_left,
    })
}

/// The items an `item` budget has counted in the period that holds `now`, the most used first.
fn items(conn: &Connection, b: &Budget, now: i64) -> Result<Vec<Value>, String> {
    let tz = zone(b.tz.as_deref())?;
    let (start, end) = bounds(b.period, &tz, now)?;
    let ids = db::rows(
        conn,
        "SELECT DISTINCT task_id FROM meter WHERE started_ts >= ?1 AND started_ts < ?2 ORDER BY task_id DESC LIMIT 500",
        params![start, end.unwrap_or(i64::MAX)],
    )?;
    let mut out = Vec::new();
    for row in ids {
        let item = row["task_id"].as_i64().unwrap_or(0);
        let s = status(conn, b, Some(item), now)?;
        let mut one = status_json(b, &s, &tz);
        one["item"] = json!(item);
        out.push(one);
    }
    out.sort_by(|a, b| {
        b["spent"]
            .as_f64()
            .unwrap_or(0.0)
            .total_cmp(&a["spent"].as_f64().unwrap_or(0.0))
    });
    out.truncate(50);
    Ok(out)
}

fn status_json(b: &Budget, s: &Status, tz: &TimeZone) -> Value {
    let state = if s.over(b) {
        if s.allowed_left > 0 {
            "allowed"
        } else {
            "stopped"
        }
    } else if s.warns(b) {
        "warn"
    } else {
        "ok"
    };
    // Nothing was reported at all: the budget has no number, which is not the number 0.
    let nothing_known = !s.unknown.is_empty() && s.spent == 0.0;
    json!({
        "spent": if nothing_known { Value::Null } else { json!(s.spent) },
        "percent": if nothing_known { Value::Null } else { json!((s.percent(b) * 10.0).round() / 10.0) },
        "state": state,
        "turns": s.turns,
        "period_start": if b.period == Period::Total { Value::Null } else { json!(s.start) },
        "period_end": s.end,
        "period_start_shown": if b.period == Period::Total { Value::Null } else { json!(shown(s.start, tz)) },
        "period_end_shown": s.end.map(|e| shown(e, tz)),
        "allowed_turns_left": s.allowed_left,
        "unmeasured": s.unknown.iter().map(|u| json!({"account": u.account, "turns": u.turns, "why": u.why})).collect::<Vec<_>>(),
    })
}

/// A budget as `GET /api/budgets` and `workroom usage` show it: what it is, and how much of it is used now. An
/// `item` budget is shown by its items, each counted alone.
pub fn view(conn: &Connection, b: &Budget, now: i64) -> Result<Value, String> {
    let tz = zone(b.tz.as_deref())?;
    let mut out = b.json();
    out["in_words"] = json!(b.in_words());
    if b.scope == Scope::Item {
        let (start, end) = bounds(b.period, &tz, now)?;
        out["period_start"] = if b.period == Period::Total {
            Value::Null
        } else {
            json!(start)
        };
        out["period_end"] = json!(end);
        out["items"] = json!(items(conn, b, now)?);
        return Ok(out);
    }
    let s = status(conn, b, None, now)?;
    if let (Some(o), Value::Object(more)) = (out.as_object_mut(), status_json(b, &s, &tz)) {
        o.extend(more);
    }
    Ok(out)
}
