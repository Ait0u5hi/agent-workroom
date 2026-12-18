//! Budgets: limits a person sets on what their agents use, and the meter they are counted from.
//!
//! **The meter** (`meter` in `HOME/workroom.db`) has one row for every turn of an agent: when it started, the item,
//! its organization, workflow and step, the account it ran as, and what the agent program itself said the turn
//! used: tokens in, out, read from and written to the cache, a cost in US dollars, and the model. Workroom has no
//! price list and works out no price. What a program did not say is stored as unknown (SQL `NULL`) with the reason
//! in words (`no_cost`, `no_tokens`), never as 0.
//!
//! **A budget** is a table of the settings file, which is the machine's and not an organization's, because it is
//! about the person's money:
//!
//!   [budgets.claude-month]
//!   scope = "account:claude"     # account:ID | org:ID | item | workflow:ORG/ID
//!   measure = "usd"              # usd | tokens | turns
//!   limit = 50
//!   period = "month"             # day | week | month | total
//!   tz = "Europe/Berlin"         # for calendar periods; left out, the machine's own time zone
//!   warn_at = 80                 # percent; left out, 80
//!
//! A day starts at midnight, a week on Monday, a month on its first day, each in the budget's time zone, so a day
//! in which the clocks change is 23 or 25 hours long. A turn belongs to the period it started in.
//!
//! What is decided here and nowhere else: which turns a budget counts ([`Scope::matches`]), what a period is
//! ([`bounds`]), and how much of a budget is used ([`status`]). When a turn may start is `engine/budgets.rs`.

use std::collections::BTreeMap;

use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, ZonedDateTime};
use rusqlite::types::Value as Sql;
use rusqlite::{params, params_from_iter, Connection};
use serde_json::{json, Value};

use crate::db;

/// The table of the settings file that holds the budgets, one table per budget id.
pub const BUDGETS: &str = "budgets";
/// What a budget's table may hold.
pub const BUDGET_KEYS: [&str; 6] = ["scope", "measure", "limit", "period", "tz", "warn_at"];
pub const MAX_ID: usize = 40;
const DEFAULT_WARN_AT: u8 = 80;
/// The organization a task without one is in (`orgs::DEFAULT`).
const DEFAULT_ORG: &str = crate::orgs::DEFAULT;

/// Lower-case letters, digits, dashes and `_`, at most `max`, with no dash first or last.
fn slug(text: &str, max: usize) -> bool {
    let rule = agent::slug::SlugRule {
        max,
        letter_first: false,
        trailing_dash: false,
        underscore: true,
    };
    agent::slug::slug_ok(text, rule)
}

/// Is this a name a budget can have?
pub fn id_ok(id: &str) -> Result<(), String> {
    let rule = agent::slug::SlugRule {
        max: MAX_ID,
        letter_first: false,
        trailing_dash: false,
        underscore: false,
    };
    if agent::slug::slug_ok(id, rule) {
        Ok(())
    } else {
        Err(format!(
            "a budget is named with at most {MAX_ID} lower-case letters, digits and dashes (got {id:?})"
        ))
    }
}

/// Which turns a budget counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Every turn that ran as one account: an account of the settings file by its id, or a program's own default
    /// login by the kind's word (`claude`).
    Account(String),
    /// Every turn on an item of one organization.
    Org(String),
    /// Each item by itself: the limit holds for every item, and each is counted alone.
    Item,
    /// Every turn on an item that is on one workflow of one organization.
    Workflow { org: String, id: String },
}

impl Scope {
    pub fn parse(text: &str) -> Result<Scope, String> {
        let bad = || format!("scope is account:ID, org:ID, item or workflow:ORG/ID (got {text:?})");
        let named = |id: &str| slug(id, 64).then(|| id.to_string()).ok_or_else(bad);
        match text.split_once(':') {
            None if text == "item" => Ok(Scope::Item),
            Some(("account", id)) => Ok(Scope::Account(named(id)?)),
            Some(("org", id)) => Ok(Scope::Org(named(id)?)),
            Some(("workflow", both)) => {
                let (org, id) = both.split_once('/').ok_or_else(bad)?;
                Ok(Scope::Workflow {
                    org: named(org)?,
                    id: named(id)?,
                })
            }
            _ => Err(bad()),
        }
    }

    pub fn text(&self) -> String {
        match self {
            Scope::Account(id) => format!("account:{id}"),
            Scope::Org(id) => format!("org:{id}"),
            Scope::Item => "item".into(),
            Scope::Workflow { org, id } => format!("workflow:{org}/{id}"),
        }
    }

    /// Does the budget count this turn?
    pub fn matches(&self, turn: &Turn) -> bool {
        match self {
            Scope::Account(id) => *id == turn.account,
            Scope::Org(id) => *id == turn.org,
            Scope::Item => true,
            Scope::Workflow { org, id } => *org == turn.org && *id == turn.workflow,
        }
    }

    /// The same as a condition on the meter's rows. `item` is the one item an `item` budget is asked about.
    fn condition(&self, item: Option<i64>) -> (String, Vec<Sql>) {
        match self {
            Scope::Account(id) => ("account = ?".into(), vec![Sql::Text(id.clone())]),
            Scope::Org(id) => ("org = ?".into(), vec![Sql::Text(id.clone())]),
            Scope::Item => match item {
                Some(n) => ("task_id = ?".into(), vec![Sql::Integer(n)]),
                None => ("1 = 1".into(), vec![]),
            },
            Scope::Workflow { org, id } => (
                "org = ? AND workflow = ?".into(),
                vec![Sql::Text(org.clone()), Sql::Text(id.clone())],
            ),
        }
    }
}

/// What a budget counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    /// The cost in US dollars that the agent program reported.
    Usd,
    /// Every token the program reported for the turn: in, out, read from the cache and written to it.
    Tokens,
    /// Turns of an agent, whatever they used. This one can always be counted.
    Turns,
}

impl Measure {
    pub fn parse(text: &str) -> Result<Measure, String> {
        match text {
            "usd" => Ok(Measure::Usd),
            "tokens" => Ok(Measure::Tokens),
            "turns" => Ok(Measure::Turns),
            _ => Err(format!("measure is usd, tokens or turns (got {text:?})")),
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Measure::Usd => "usd",
            Measure::Tokens => "tokens",
            Measure::Turns => "turns",
        }
    }

    /// The meter's column that says why a turn has no value of this measure.
    fn why_column(self) -> Option<&'static str> {
        match self {
            Measure::Usd => Some("no_cost"),
            Measure::Tokens => Some("no_tokens"),
            Measure::Turns => None,
        }
    }

    /// An amount of this measure, in words.
    pub fn amount(self, n: f64) -> String {
        match self {
            Measure::Usd => format!("${n:.2}"),
            Measure::Tokens => format!("{n:.0} tokens"),
            Measure::Turns => format!("{n:.0} turn{}", if n == 1.0 { "" } else { "s" }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Day,
    Week,
    Month,
    /// No period: everything since the meter began.
    Total,
}

impl Period {
    pub fn parse(text: &str) -> Result<Period, String> {
        match text {
            "day" => Ok(Period::Day),
            "week" => Ok(Period::Week),
            "month" => Ok(Period::Month),
            "total" => Ok(Period::Total),
            _ => Err(format!(
                "period is day, week, month or total (got {text:?})"
            )),
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Period::Day => "day",
            Period::Week => "week",
            Period::Month => "month",
            Period::Total => "total",
        }
    }

    /// "this month", for a sentence.
    pub fn this(self) -> &'static str {
        match self {
            Period::Day => "today",
            Period::Week => "this week",
            Period::Month => "this month",
            Period::Total => "in all",
        }
    }
}

/// A budget as its table says it, each value as text. Empty is not set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BudgetText {
    pub scope: String,
    pub measure: String,
    pub limit: String,
    pub period: String,
    pub tz: String,
    pub warn_at: String,
}

impl BudgetText {
    pub fn pairs(&self) -> [(&'static str, &str); 6] {
        [
            ("scope", &self.scope),
            ("measure", &self.measure),
            ("limit", &self.limit),
            ("period", &self.period),
            ("tz", &self.tz),
            ("warn_at", &self.warn_at),
        ]
    }
}

/// A budget, read and checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Budget {
    pub id: String,
    pub scope: Scope,
    pub measure: Measure,
    pub limit: f64,
    pub period: Period,
    /// The time zone its calendar periods are in, by its name; none is the machine's own.
    pub tz: Option<String>,
    pub warn_at: u8,
}

impl Budget {
    pub fn parse(id: &str, text: &BudgetText) -> Result<Budget, String> {
        id_ok(id)?;
        let need = |key: &str, v: &str| {
            (!v.is_empty())
                .then_some(())
                .ok_or(format!("a budget needs its {key}"))
        };
        need("scope", &text.scope)?;
        need("measure", &text.measure)?;
        need("limit", &text.limit)?;
        need("period", &text.period)?;
        let scope = Scope::parse(&text.scope)?;
        let measure = Measure::parse(&text.measure)?;
        let period = Period::parse(&text.period)?;
        let limit: f64 = text
            .limit
            .parse()
            .ok()
            .filter(|n: &f64| n.is_finite() && *n > 0.0 && *n <= 1e15)
            .ok_or(format!("limit is a number above 0 (got {:?})", text.limit))?;
        if measure != Measure::Usd && limit.fract() != 0.0 {
            return Err(format!(
                "a limit in {} is a whole number (got {})",
                measure.word(),
                text.limit
            ));
        }
        let warn_at = match text.warn_at.as_str() {
            "" => DEFAULT_WARN_AT,
            t => t
                .parse::<u8>()
                .ok()
                .filter(|n| (1..=100).contains(n))
                .ok_or(format!(
                    "warn_at is a percent from 1 to 100 (got {t:?}); 100 warns of nothing before the limit"
                ))?,
        };
        let tz = (!text.tz.is_empty()).then(|| text.tz.clone());
        if let Some(name) = &tz {
            zone(Some(name))?;
        }
        Ok(Budget {
            id: id.to_string(),
            scope,
            measure,
            limit,
            period,
            tz,
            warn_at,
        })
    }

    pub fn json(&self) -> Value {
        json!({
            "id": self.id, "scope": self.scope.text(), "measure": self.measure.word(), "limit": self.limit,
            "period": self.period.word(), "tz": self.tz, "warn_at": self.warn_at,
        })
    }

    /// "$50.00 this month for account:claude", for a sentence.
    pub fn in_words(&self) -> String {
        format!(
            "{} {} for {}",
            self.measure.amount(self.limit),
            self.period.this(),
            match &self.scope {
                Scope::Item => "each item".to_string(),
                other => other.text(),
            }
        )
    }
}

/// A turn, as far as a budget's scope asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub task_id: i64,
    pub org: String,
    pub account: String,
    pub workflow: String,
}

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

fn zoned(ts: i64, tz: &TimeZone) -> Result<ZonedDateTime, String> {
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

// ---------------------------------------------------------------------------------------------- the meter

/// What a program said one turn used. Each is none when it did not say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reported {
    pub model: String,
    pub tokens: Option<Tokens>,
    pub cost_usd: Option<f64>,
    /// Why there is no cost, and why there are no tokens, in words; empty when there are.
    pub no_cost: String,
    pub no_tokens: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
}

impl Tokens {
    /// From the `usage` of a result message of Claude Code. None when it has no `input_tokens`.
    pub fn of_claude(usage: &Value) -> Option<Tokens> {
        let n = |key: &str| usage[key].as_i64().unwrap_or(0).max(0);
        usage["input_tokens"].as_i64().map(|input| Tokens {
            input: input.max(0),
            output: n("output_tokens"),
            cache_read: n("cache_read_input_tokens"),
            cache_write: n("cache_creation_input_tokens"),
        })
    }

    pub fn plus(self, more: Tokens) -> Tokens {
        Tokens {
            input: self.input + more.input,
            output: self.output + more.output,
            cache_read: self.cache_read + more.cache_read,
            cache_write: self.cache_write + more.cache_write,
        }
    }
}

impl Reported {
    pub fn json(&self) -> Value {
        let t = self.tokens;
        json!({
            "model": self.model,
            "input_tokens": t.map(|t| t.input), "output_tokens": t.map(|t| t.output),
            "cache_read_tokens": t.map(|t| t.cache_read), "cache_write_tokens": t.map(|t| t.cache_write),
            "cost_usd": self.cost_usd, "no_cost": self.no_cost, "no_tokens": self.no_tokens,
        })
    }
}

/// A turn has started: its row, with nothing reported yet.
#[allow(clippy::too_many_arguments)]
pub fn meter_start(
    conn: &Connection,
    turn_id: i64,
    turn: &Turn,
    project_id: i64,
    kind: &str,
    step: &str,
    by: &str,
    now: i64,
) -> Result<(), String> {
    db::exec(
        conn,
        "INSERT OR REPLACE INTO meter (turn_id, started_ts, state, task_id, project_id, org, account, kind, workflow, step, by) \
         VALUES (?1, ?2, 'running', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![turn_id, now, turn.task_id, project_id, turn.org, turn.account, kind, turn.workflow, step, by],
    )
    .map(|_| ())
}

/// A turn has ended: what its program reported.
pub fn meter_end(
    conn: &Connection,
    turn_id: i64,
    state: &str,
    r: &Reported,
    now: i64,
) -> Result<(), String> {
    let t = r.tokens;
    db::exec(
        conn,
        "UPDATE meter SET state = ?1, ended_ts = ?2, model = ?3, input_tokens = ?4, output_tokens = ?5, \
           cache_read_tokens = ?6, cache_write_tokens = ?7, cost_usd = ?8, no_cost = ?9, no_tokens = ?10 WHERE turn_id = ?11",
        params![
            state,
            now,
            r.model,
            t.map(|t| t.input),
            t.map(|t| t.output),
            t.map(|t| t.cache_read),
            t.map(|t| t.cache_write),
            r.cost_usd,
            r.no_cost,
            r.no_tokens,
            turn_id
        ],
    )
    .map(|_| ())
}

/// Why a turn that never ended has nothing reported.
pub const NEVER_ENDED: &str =
    "the turn did not come to its end (Workroom was stopped, or the turn was given up), so its program reported nothing";

/// Rows of turns that were running when the last Workroom ended: they reported nothing, and say so.
pub fn meter_recover(conn: &Connection, now: i64) -> Result<(), String> {
    db::exec(
        conn,
        "UPDATE meter SET state = 'interrupted', ended_ts = ?1, no_cost = ?2, no_tokens = ?2 WHERE state = 'running'",
        params![now, NEVER_ENDED],
    )
    .map(|_| ())
}

/// What an account's last ended turn reported of a measure: `Ok(true)` it reported one, `Err(why)` it did not,
/// `Ok(false)` the account has no ended turn yet.
pub fn account_reported(
    conn: &Connection,
    account: &str,
    measure: Measure,
) -> Result<Result<bool, String>, String> {
    let Some(why) = measure.why_column() else {
        return Ok(Ok(true));
    };
    let last = db::one(
        conn,
        &format!(
            "SELECT {why} AS why FROM meter WHERE account = ?1 AND state NOT IN ('running', 'interrupted', '{NOT_STARTED}') \
             ORDER BY turn_id DESC LIMIT 1"
        ),
        params![account],
    )?;
    Ok(match last {
        None => Ok(false),
        Some(row) => match row["why"].as_str().unwrap_or("") {
            "" => Ok(true),
            why => Err(why.to_string()),
        },
    })
}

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

// ---------------------------------------------------------------------------------------------- usage

/// What the meter holds since `since`, added up by account, organization, item, model or day (`by`). Each row says how
/// many of its turns reported no cost and no tokens: a sum is of what was reported, and a row with nothing
/// reported has no sum.
pub fn usage(conn: &Connection, by: &str, since: i64, tz: &TimeZone) -> Result<Vec<Value>, String> {
    if !["account", "org", "item", "model", "day"].contains(&by) {
        return Err(format!(
            "by is account, org, item, model or day (got {by:?})"
        ));
    }
    #[derive(Default)]
    struct Sum {
        turns: i64,
        cost: Option<f64>,
        tokens: Option<Tokens>,
        no_cost: i64,
        no_tokens: i64,
        running: i64,
        title: String,
    }
    let mut sums: BTreeMap<String, Sum> = BTreeMap::new();
    let rows = db::rows(
        conn,
        "SELECT m.*, COALESCE(t.title, '') AS title FROM meter m LEFT JOIN tasks t ON t.id = m.task_id \
         WHERE m.started_ts >= ?1 ORDER BY m.turn_id",
        params![since],
    )?;
    for r in rows {
        let text = |k: &str| r[k].as_str().unwrap_or("").to_string();
        let key = match by {
            "account" => text("account"),
            "org" => text("org"),
            // The model of the turn's last answer, as its program said it: the whole turn is counted under it, also
            // when other answers of it (a fallback, a subagent's) were of another model. Empty when it said none (a
            // turn still running, or one that failed).
            "model" => text("model"),
            "item" => format!("{:>8}", r["task_id"].as_i64().unwrap_or(0)),
            _ => zoned(r["started_ts"].as_i64().unwrap_or(0), tz)?
                .strftime("%Y-%m-%d")
                .to_string(),
        };
        let sum = sums.entry(key).or_default();
        sum.turns += 1;
        sum.title = text("title");
        if r["state"] == "running" {
            sum.running += 1;
            continue;
        }
        match r["cost_usd"].as_f64() {
            Some(c) => sum.cost = Some(sum.cost.unwrap_or(0.0) + c),
            None => sum.no_cost += 1,
        }
        match r["input_tokens"].as_i64() {
            Some(input) => {
                let n = |k: &str| r[k].as_i64().unwrap_or(0);
                sum.tokens = Some(sum.tokens.unwrap_or_default().plus(Tokens {
                    input,
                    output: n("output_tokens"),
                    cache_read: n("cache_read_tokens"),
                    cache_write: n("cache_write_tokens"),
                }));
            }
            None => sum.no_tokens += 1,
        }
    }
    Ok(sums
        .into_iter()
        .map(|(key, s)| {
            let t = s.tokens;
            let mut row = json!({
                by: if by == "item" { json!(key.trim().parse::<i64>().unwrap_or(0)) } else { json!(key) },
                "turns": s.turns, "running": s.running,
                "cost_usd": s.cost, "turns_without_cost": s.no_cost,
                "input_tokens": t.map(|t| t.input), "output_tokens": t.map(|t| t.output),
                "cache_read_tokens": t.map(|t| t.cache_read), "cache_write_tokens": t.map(|t| t.cache_write),
                "turns_without_tokens": s.no_tokens,
            });
            if by == "item" {
                row["title"] = json!(s.title);
            }
            row
        })
        .collect())
}

/// The organization of a task's row: the built-in one for a task with none.
pub fn org_of(task: &Value) -> String {
    task["org"]
        .as_str()
        .filter(|o| !o.is_empty())
        .unwrap_or(DEFAULT_ORG)
        .to_string()
}

// ---------------------------------------------------------------------------------------------- workroom usage

fn number(v: &Value) -> String {
    match v.as_i64() {
        Some(n) => n.to_string(),
        None => "unknown".into(),
    }
}

/// What the grouping by model is, said under its table.
pub const LAST_MODEL: &str =
    "Each turn is counted whole under the model of its last answer: a turn whose answers used more than one model \
     is not split between them.\n";

/// The rows of [`usage`] as a short table for a terminal.
pub fn usage_table(by: &str, rows: &[Value]) -> String {
    let mut lines = vec![[
        // A turn is under the model of its last answer, not split by model.
        if by == "model" { "last model" } else { by }.to_string(),
        "turns".into(),
        "cost (USD)".into(),
        "in".into(),
        "out".into(),
        "cache read".into(),
        "cache written".into(),
        "not reported".into(),
    ]];
    for r in rows {
        let name = match (&r[by], r["title"].as_str()) {
            (Value::Number(n), Some(title)) => {
                format!("{n} {}", title.chars().take(30).collect::<String>())
            }
            (v, _) => v.as_str().unwrap_or("").to_string(),
        };
        let (no_cost, no_tokens) = (
            r["turns_without_cost"].as_i64().unwrap_or(0),
            r["turns_without_tokens"].as_i64().unwrap_or(0),
        );
        let missing = match (no_cost, no_tokens) {
            (0, 0) => "-".to_string(),
            (c, 0) => format!("cost: {c} turns"),
            (0, t) => format!("tokens: {t} turns"),
            (c, t) => format!("cost: {c}, tokens: {t} turns"),
        };
        lines.push([
            name,
            number(&r["turns"]),
            r["cost_usd"]
                .as_f64()
                .map_or("unknown".into(), |c| format!("{c:.4}")),
            number(&r["input_tokens"]),
            number(&r["output_tokens"]),
            number(&r["cache_read_tokens"]),
            number(&r["cache_write_tokens"]),
            missing,
        ]);
    }
    let mut width = [0usize; 8];
    for line in &lines {
        for (w, cell) in width.iter_mut().zip(line) {
            *w = (*w).max(cell.chars().count());
        }
    }
    let mut out = String::new();
    for line in &lines {
        let cells: Vec<String> = line
            .iter()
            .zip(width)
            .enumerate()
            .map(|(i, (cell, w))| {
                if i == 0 || i == 7 {
                    format!("{cell:<w$}")
                } else {
                    format!("{cell:>w$}")
                }
            })
            .collect();
        out.push_str(cells.join("  ").trim_end());
        out.push('\n');
    }
    out
}

/// One line for a budget, from its [`view`].
pub fn budget_line(v: &Value) -> String {
    let id = v["id"].as_str().unwrap_or("");
    let words = v["in_words"].as_str().unwrap_or("");
    if let Some(items) = v["items"].as_array() {
        let top = items
            .first()
            .map(|i| {
                format!(
                    "; the most used is item {} at {}%",
                    i["item"],
                    i["percent"]
                        .as_f64()
                        .map_or("unknown ".into(), |p| format!("{p:.0}"))
                )
            })
            .unwrap_or_default();
        return format!("{id}: {words}{top}");
    }
    let used = match v["percent"].as_f64() {
        Some(p) => format!("{p:.0}% used"),
        None => "cannot be measured".to_string(),
    };
    let state = match v["state"].as_str().unwrap_or("") {
        "stopped" => ", STOPPED: no turn it counts starts",
        "allowed" => ", past its limit, with turns you allowed",
        "warn" => ", past its warning",
        _ => "",
    };
    let unmeasured: i64 = v["unmeasured"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|u| u["turns"].as_i64().unwrap_or(0))
        .sum();
    let missing = if unmeasured > 0 {
        format!("; {unmeasured} turns it counts reported nothing to measure")
    } else {
        String::new()
    };
    format!("{id}: {words}: {used}{state}{missing}")
}

/// `workroom usage`: what the meter holds, as a table, and the budgets below it.
pub fn main(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    let usage_line =
        "usage: workroom usage [--by account|org|item|model|day] [--since DAY] [--json] [--home DIR]";
    let (mut by, mut since, mut json_out, mut home) = ("account".to_string(), None, false, None);
    let mut words = crate::cmdline::Words::new(args);
    while let Some(word) = words.next() {
        match word {
            "--json" => json_out = true,
            "--by" | "--since" | "--home" => {
                let Ok(v) = words.value(word) else {
                    return crate::cmdline::usage(usage_line);
                };
                match word {
                    "--by" => by = v,
                    "--since" => since = Some(v),
                    _ => home = Some(v),
                }
            }
            _ => return crate::cmdline::usage(usage_line),
        }
    }
    let run = || -> Result<String, String> {
        let home = crate::home_folder(home)?;
        let file = crate::paths::db_file(&home);
        if !file.exists() {
            return Err(format!(
                "there is no Workroom data in {}: nothing has run yet",
                home.display()
            ));
        }
        let conn = db::open(&file)?;
        let tz = TimeZone::system();
        let now = crate::engine::now();
        // Without `--since`: this month.
        let since = match &since {
            Some(text) => since_of(text, &tz)?,
            None => bounds(Period::Month, &tz, now)?.0,
        };
        let rows = usage(&conn, &by, since, &tz)?;
        let budgets = crate::settings::Settings::load()?.budgets()?;
        let views = budgets
            .iter()
            .map(|b| view(&conn, b, now))
            .collect::<Result<Vec<_>, _>>()?;
        if json_out {
            return Ok(format!(
                "{:#}\n",
                json!({"by": by, "since": since, "usage": rows, "budgets": views})
            ));
        }
        let mut out = format!(
            "What the agent programs reported since {} (Workroom works out no price of its own):\n\n",
            shown(since, &tz)
        );
        if rows.is_empty() {
            out.push_str("No turn has run since then.\n");
        } else {
            out.push_str(&usage_table(&by, &rows));
            if by == "model" {
                out.push_str(LAST_MODEL);
            }
        }
        if !views.is_empty() {
            out.push_str("\nBudgets:\n");
            for v in &views {
                out.push_str(&format!("  {}\n", budget_line(v)));
            }
        }
        Ok(out)
    };
    match run() {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom: {why}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> i64 {
        text.parse::<ZonedDateTime>()
            .unwrap_or_else(|e| panic!("{text}: {e}"))
            .timestamp()
            .as_second()
    }

    fn tz(name: &str) -> TimeZone {
        zone(Some(name)).unwrap()
    }

    fn text(scope: &str, measure: &str, limit: &str, period: &str) -> BudgetText {
        BudgetText {
            scope: scope.into(),
            measure: measure.into(),
            limit: limit.into(),
            period: period.into(),
            ..BudgetText::default()
        }
    }

    #[test]
    fn a_day_a_week_and_a_month_start_where_the_calendar_of_the_time_zone_says() {
        let berlin = tz("Europe/Berlin");
        let now = at("2026-12-15T10:30:00+01:00[Europe/Berlin]");
        assert_eq!(
            bounds(Period::Day, &berlin, now).unwrap(),
            (
                at("2026-12-15T00:00:00+01:00[Europe/Berlin]"),
                Some(at("2026-12-16T00:00:00+01:00[Europe/Berlin]"))
            )
        );
        // 15 December 2026 is a Tuesday: its week began on Monday the 14th.
        assert_eq!(
            bounds(Period::Week, &berlin, now).unwrap(),
            (
                at("2026-12-14T00:00:00+01:00[Europe/Berlin]"),
                Some(at("2026-12-21T00:00:00+01:00[Europe/Berlin]"))
            )
        );
        // December ends in the next year.
        assert_eq!(
            bounds(Period::Month, &berlin, now).unwrap(),
            (
                at("2026-12-01T00:00:00+01:00[Europe/Berlin]"),
                Some(at("2027-01-01T00:00:00+01:00[Europe/Berlin]"))
            )
        );
        assert_eq!(bounds(Period::Total, &berlin, now).unwrap(), (0, None));
        // A Monday is the first day of its own week, and a Sunday the last of the week before.
        let monday = at("2026-12-14T00:00:00+01:00[Europe/Berlin]");
        assert_eq!(bounds(Period::Week, &berlin, monday).unwrap().0, monday);
        assert_eq!(
            bounds(Period::Week, &berlin, monday - 1).unwrap(),
            (at("2026-12-07T00:00:00+01:00[Europe/Berlin]"), Some(monday))
        );
    }

    #[test]
    fn the_first_and_last_second_of_a_month_are_in_that_month_whatever_its_length() {
        let utc = tz("UTC");
        for (first, next) in [
            ("2027-01-01", "2027-02-01"),
            ("2027-02-01", "2027-03-01"),
            // a leap year's February
            ("2028-02-01", "2028-03-01"),
            ("2026-12-01", "2027-01-01"),
        ] {
            let (start, end) = (
                at(&format!("{first}T00:00:00+00:00[UTC]")),
                at(&format!("{next}T00:00:00+00:00[UTC]")),
            );
            for now in [start, start + 86_400 * 14, end - 1] {
                assert_eq!(
                    bounds(Period::Month, &utc, now).unwrap(),
                    (start, Some(end)),
                    "{first} at {now}"
                );
            }
            assert_eq!(bounds(Period::Month, &utc, end).unwrap().0, end);
        }
        assert_eq!(
            (at("2028-03-01T00:00:00+00:00[UTC]") - at("2028-02-01T00:00:00+00:00[UTC]")) / 86_400,
            29
        );
    }

    #[test]
    fn the_same_moment_is_in_another_day_and_month_in_another_time_zone() {
        // 23:30 on 30 November in New York is 05:30 on 1 December in Berlin and 13:30 that day in Tokyo.
        let now = at("2026-11-30T23:30:00-05:00[America/New_York]");
        let (ny, tokyo) = (tz("America/New_York"), tz("Asia/Tokyo"));
        assert_eq!(
            bounds(Period::Month, &ny, now).unwrap().0,
            at("2026-11-01T00:00:00-04:00[America/New_York]")
        );
        assert_eq!(
            bounds(Period::Month, &tokyo, now).unwrap().0,
            at("2026-12-01T00:00:00+09:00[Asia/Tokyo]")
        );
        assert_eq!(
            bounds(Period::Day, &tokyo, now).unwrap().0,
            at("2026-12-01T00:00:00+09:00[Asia/Tokyo]")
        );
        assert_eq!(
            bounds(Period::Day, &ny, now).unwrap().1,
            Some(now + 30 * 60)
        );
    }

    #[test]
    fn a_day_in_which_the_clocks_change_is_23_or_25_hours_and_its_week_and_month_follow() {
        let berlin = tz("Europe/Berlin");
        // Clocks go forward on 28 March 2027 (02:00 -> 03:00) and back on 31 October 2027 (03:00 -> 02:00).
        let spring = bounds(
            Period::Day,
            &berlin,
            at("2027-03-28T12:00:00+02:00[Europe/Berlin]"),
        )
        .unwrap();
        assert_eq!(spring.0, at("2027-03-28T00:00:00+01:00[Europe/Berlin]"));
        assert_eq!(spring.1.unwrap() - spring.0, 23 * 3600);
        let autumn = bounds(
            Period::Day,
            &berlin,
            at("2027-10-31T12:00:00+01:00[Europe/Berlin]"),
        )
        .unwrap();
        assert_eq!(autumn.1.unwrap() - autumn.0, 25 * 3600);
        // The hour that comes twice is in the one day both times.
        for twice in [
            "2027-10-31T02:30:00+02:00[Europe/Berlin]",
            "2027-10-31T02:30:00+01:00[Europe/Berlin]",
        ] {
            assert_eq!(bounds(Period::Day, &berlin, at(twice)).unwrap(), autumn);
        }
        // The week of the change is an hour short, and still Monday to Monday at midnight.
        let week = bounds(
            Period::Week,
            &berlin,
            at("2027-03-28T12:00:00+02:00[Europe/Berlin]"),
        )
        .unwrap();
        assert_eq!(
            week,
            (
                at("2027-03-22T00:00:00+01:00[Europe/Berlin]"),
                Some(at("2027-03-29T00:00:00+02:00[Europe/Berlin]"))
            )
        );
        assert_eq!(week.1.unwrap() - week.0, 7 * 86_400 - 3600);
        // March starts in winter time and ends in summer time.
        let month = bounds(
            Period::Month,
            &berlin,
            at("2027-03-30T12:00:00+02:00[Europe/Berlin]"),
        )
        .unwrap();
        assert_eq!(
            month,
            (
                at("2027-03-01T00:00:00+01:00[Europe/Berlin]"),
                Some(at("2027-04-01T00:00:00+02:00[Europe/Berlin]"))
            )
        );
    }

    #[test]
    fn where_the_clocks_skip_midnight_the_day_starts_at_the_first_time_there_is() {
        // In Santiago the clocks went from 24:00 on 5 September 2026 straight to 01:00 on the 6th.
        let santiago = tz("America/Santiago");
        let noon = at("2026-09-06T12:00:00-03:00[America/Santiago]");
        let (start, end) = bounds(Period::Day, &santiago, noon).unwrap();
        assert_eq!(start, at("2026-09-06T01:00:00-03:00[America/Santiago]"));
        assert_eq!(end.unwrap() - start, 23 * 3600);
        // The second before it is the day before.
        assert_eq!(
            bounds(Period::Day, &santiago, start - 1).unwrap().1,
            Some(start)
        );
    }

    #[test]
    fn a_budget_is_read_from_its_table_and_a_wrong_one_is_refused_with_why() {
        let b = Budget::parse(
            "claude-month",
            &text("account:claude", "usd", "12.5", "month"),
        )
        .unwrap();
        assert_eq!(
            (
                b.scope.clone(),
                b.measure,
                b.limit,
                b.period,
                b.warn_at,
                b.tz.clone()
            ),
            (
                Scope::Account("claude".into()),
                Measure::Usd,
                12.5,
                Period::Month,
                80,
                None
            )
        );
        assert_eq!(b.in_words(), "$12.50 this month for account:claude");
        let mut full = text("workflow:acme/build-and-review", "turns", "40", "week");
        full.tz = "Europe/Berlin".into();
        full.warn_at = "50".into();
        let b = Budget::parse("wf", &full).unwrap();
        assert_eq!(
            b.scope,
            Scope::Workflow {
                org: "acme".into(),
                id: "build-and-review".into()
            }
        );
        assert_eq!((b.warn_at, b.tz.as_deref()), (50, Some("Europe/Berlin")));
        assert_eq!(b.scope.text(), "workflow:acme/build-and-review");
        for (id, t, why) in [
            ("Month", text("item", "usd", "1", "day"), "lower-case"),
            ("a", text("", "usd", "1", "day"), "needs its scope"),
            ("a", text("item", "usd", "", "day"), "needs its limit"),
            ("a", text("project:x", "usd", "1", "day"), "scope is"),
            ("a", text("account:", "usd", "1", "day"), "scope is"),
            ("a", text("workflow:acme", "usd", "1", "day"), "scope is"),
            ("a", text("items", "usd", "1", "day"), "scope is"),
            ("a", text("item", "eur", "1", "day"), "measure is"),
            ("a", text("item", "usd", "1", "year"), "period is"),
            ("a", text("item", "usd", "0", "day"), "above 0"),
            ("a", text("item", "usd", "-3", "day"), "above 0"),
            ("a", text("item", "usd", "lots", "day"), "above 0"),
            ("a", text("item", "usd", "inf", "day"), "above 0"),
            ("a", text("item", "turns", "2.5", "day"), "whole number"),
            ("a", text("item", "tokens", "0.5", "day"), "whole number"),
        ] {
            let got = Budget::parse(id, &t).unwrap_err();
            assert!(got.contains(why), "{t:?}: {got}");
        }
        for (warn, why) in [("0", "1 to 100"), ("101", "1 to 100"), ("most", "1 to 100")] {
            let mut t = text("item", "usd", "1", "day");
            t.warn_at = warn.into();
            assert!(Budget::parse("a", &t).unwrap_err().contains(why));
        }
        let mut t = text("item", "usd", "1", "day");
        t.tz = "Europe/Atlantis".into();
        assert!(Budget::parse("a", &t)
            .unwrap_err()
            .contains("not a time zone"));
    }

    #[test]
    fn a_scope_counts_the_turns_it_names_and_no_others() {
        let turn = Turn {
            task_id: 7,
            org: "acme".into(),
            account: "work".into(),
            workflow: "build".into(),
        };
        let m = |scope: &str| Scope::parse(scope).unwrap().matches(&turn);
        assert!(m("account:work") && !m("account:claude") && !m("account:acme"));
        assert!(m("org:acme") && !m("org:default") && !m("org:work"));
        assert!(m("item"));
        assert!(
            m("workflow:acme/build") && !m("workflow:default/build") && !m("workflow:acme/review")
        );
    }

    fn meter() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(db::SCHEMA).unwrap();
        conn
    }

    /// One ended turn: `cost` and `tokens` none is "the program did not say".
    #[allow(clippy::too_many_arguments)]
    fn ran(
        conn: &Connection,
        turn: i64,
        task: i64,
        org: &str,
        account: &str,
        workflow: &str,
        ts: i64,
        cost: Option<f64>,
        tokens: Option<i64>,
    ) {
        let t = Turn {
            task_id: task,
            org: org.into(),
            account: account.into(),
            workflow: workflow.into(),
        };
        meter_start(conn, turn, &t, 1, "claude", "doing", "person", ts).unwrap();
        let r = Reported {
            model: "m".into(),
            tokens: tokens.map(|n| Tokens {
                input: n,
                ..Tokens::default()
            }),
            cost_usd: cost,
            no_cost: if cost.is_none() {
                "it reports no cost".into()
            } else {
                String::new()
            },
            no_tokens: if tokens.is_none() {
                "it reports no tokens".into()
            } else {
                String::new()
            },
        };
        meter_end(conn, turn, "done", &r, ts + 5).unwrap();
    }

    #[test]
    fn a_budget_adds_up_what_its_turns_reported_in_its_period_and_nothing_else() {
        let conn = meter();
        let now = at("2026-12-15T10:00:00+00:00[UTC]");
        let last_month = at("2026-11-30T23:59:59+00:00[UTC]");
        ran(
            &conn,
            1,
            1,
            "acme",
            "claude",
            "build",
            last_month,
            Some(9.0),
            Some(900),
        );
        ran(
            &conn,
            2,
            1,
            "acme",
            "claude",
            "build",
            now - 86_400 * 3,
            Some(1.5),
            Some(100),
        );
        ran(
            &conn,
            3,
            2,
            "acme",
            "work",
            "review",
            now - 3600,
            Some(2.0),
            Some(200),
        );
        ran(
            &conn,
            4,
            3,
            "default",
            "claude",
            "simple",
            now - 60,
            Some(0.25),
            Some(50),
        );
        let b = |scope: &str, measure: &str, limit: &str, period: &str| {
            let mut t = text(scope, measure, limit, period);
            t.tz = "UTC".into();
            Budget::parse("b", &t).unwrap()
        };
        let spent = |b: &Budget, item| status(&conn, b, item, now).unwrap();
        // By account, org, workflow: this month's turns only; `total` takes last month's too.
        assert_eq!(
            spent(&b("account:claude", "usd", "10", "month"), None).spent,
            1.75
        );
        assert_eq!(
            spent(&b("account:claude", "usd", "10", "total"), None).spent,
            10.75
        );
        assert_eq!(spent(&b("org:acme", "usd", "10", "month"), None).spent, 3.5);
        assert_eq!(
            spent(&b("workflow:acme/build", "usd", "10", "month"), None).spent,
            1.5
        );
        assert_eq!(spent(&b("org:acme", "usd", "10", "day"), None).spent, 2.0);
        assert_eq!(
            spent(&b("org:acme", "tokens", "1000", "month"), None).spent,
            300.0
        );
        assert_eq!(
            spent(&b("org:acme", "turns", "10", "month"), None).spent,
            2.0
        );
        // An item budget counts each item alone.
        let item = b("item", "usd", "2", "total");
        assert_eq!(spent(&item, Some(1)).spent, 10.5);
        assert_eq!(spent(&item, Some(2)).spent, 2.0);
        assert_eq!(spent(&item, Some(9)).spent, 0.0);
        // Percent, the warning and the stop.
        let org = b("org:acme", "usd", "4", "month");
        let s = spent(&org, None);
        assert!((s.percent(&org) - 87.5).abs() < 1e-9 && s.warns(&org) && !s.over(&org));
        let tight = b("org:acme", "usd", "3.5", "month");
        assert!(spent(&tight, None).over(&tight) && !spent(&tight, None).warns(&tight));
        let wide = b("org:acme", "usd", "100", "month");
        assert!(!spent(&wide, None).warns(&wide) && !spent(&wide, None).over(&wide));
        // A turn that is still running is a turn, and has reported nothing yet: it is in no sum and in no
        // list of turns that reported nothing.
        let t = Turn {
            task_id: 2,
            org: "acme".into(),
            account: "work".into(),
            workflow: "review".into(),
        };
        meter_start(&conn, 5, &t, 1, "claude", "doing", "person", now - 1).unwrap();
        assert_eq!(
            spent(&b("org:acme", "turns", "10", "month"), None).spent,
            3.0
        );
        let s = spent(&b("org:acme", "usd", "10", "month"), None);
        assert_eq!((s.spent, s.turns, s.unknown.len()), (3.5, 3, 0));
        // A turn whose program never started (the sandbox ended before it) used nothing and counts nowhere: not
        // as a turn, and not as one that reported nothing.
        meter_start(&conn, 6, &t, 1, "claude", "doing", "person", now - 1).unwrap();
        let nothing = Reported {
            no_cost: "the program did not start".into(),
            no_tokens: "the program did not start".into(),
            ..Reported::default()
        };
        meter_end(&conn, 6, NOT_STARTED, &nothing, now).unwrap();
        assert_eq!(
            spent(&b("org:acme", "turns", "10", "month"), None).spent,
            3.0
        );
        let s = spent(&b("org:acme", "usd", "10", "month"), None);
        assert_eq!((s.spent, s.turns, s.unknown.len()), (3.5, 3, 0));
    }

    #[test]
    fn turns_a_person_allowed_hold_for_the_period_and_the_item_they_were_given_for() {
        let conn = meter();
        let now = at("2026-12-15T10:00:00+00:00[UTC]");
        ran(
            &conn,
            1,
            1,
            "acme",
            "claude",
            "build",
            now - 50,
            Some(6.0),
            Some(10),
        );
        ran(
            &conn,
            2,
            2,
            "acme",
            "claude",
            "build",
            now - 40,
            Some(1.0),
            Some(10),
        );
        let mut t = text("org:acme", "usd", "5", "day");
        t.tz = "UTC".into();
        let org = Budget::parse("org", &t).unwrap();
        let s = status(&conn, &org, None, now).unwrap();
        assert!(s.over(&org) && s.allowed_left == 0);
        assert_eq!(view(&conn, &org, now).unwrap()["state"], "stopped");
        let allow = |budget: &str, start: i64, item: i64, turns: i64, used: i64| {
            conn.execute(
                "INSERT INTO budget_allowed (budget, period_start, item, turns, used, ts) VALUES (?1, ?2, ?3, ?4, ?5, 0)",
                params![budget, start, item, turns, used],
            )
            .unwrap();
        };
        // Two allowed today, one of them used; three allowed yesterday are yesterday's.
        allow("org", s.start, 0, 2, 1);
        allow("org", s.start - 86_400, 0, 3, 0);
        allow("other", s.start, 0, 9, 0);
        assert_eq!(status(&conn, &org, None, now).unwrap().allowed_left, 1);
        assert_eq!(view(&conn, &org, now).unwrap()["state"], "allowed");
        assert_eq!(
            status(&conn, &org, None, now + 86_400)
                .unwrap()
                .allowed_left,
            0
        );
        // For a budget of each item, an allowance is the one item's.
        t.scope = "item".into();
        let item = Budget::parse("each", &t).unwrap();
        allow("each", s.start, 1, 4, 0);
        assert_eq!(status(&conn, &item, Some(1), now).unwrap().allowed_left, 4);
        assert_eq!(status(&conn, &item, Some(2), now).unwrap().allowed_left, 0);
        let v = view(&conn, &item, now).unwrap();
        let states: Vec<_> = v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| (i["item"].as_i64().unwrap(), i["state"].as_str().unwrap()))
            .collect();
        assert_eq!(states, [(1, "allowed"), (2, "ok")]);
    }

    #[test]
    fn a_turn_that_reported_no_cost_is_unknown_and_never_zero() {
        let conn = meter();
        let now = at("2026-12-15T10:00:00+00:00[UTC]");
        ran(
            &conn,
            1,
            1,
            "acme",
            "copilot",
            "build",
            now - 50,
            None,
            None,
        );
        ran(
            &conn,
            2,
            1,
            "acme",
            "copilot",
            "build",
            now - 40,
            None,
            None,
        );
        ran(
            &conn,
            3,
            1,
            "acme",
            "claude",
            "build",
            now - 30,
            Some(1.0),
            Some(10),
        );
        let mut t = text("account:copilot", "usd", "5", "month");
        t.tz = "UTC".into();
        let b = Budget::parse("b", &t).unwrap();
        let s = status(&conn, &b, None, now).unwrap();
        assert_eq!(
            s.unknown,
            [Unknown {
                account: "copilot".into(),
                turns: 2,
                why: "it reports no cost".into()
            }]
        );
        assert!(!s.over(&b) && !s.warns(&b));
        let v = view(&conn, &b, now).unwrap();
        assert!(v["spent"].is_null() && v["percent"].is_null(), "{v}");
        assert_eq!(v["unmeasured"][0]["turns"], 2);
        assert!(budget_line(&v).contains("cannot be measured"));
        // In an organization's budget the reported part is a number, and the rest is said beside it.
        t.scope = "org:acme".into();
        let org = Budget::parse("b", &t).unwrap();
        let v = view(&conn, &org, now).unwrap();
        assert_eq!(
            (v["spent"].as_f64(), v["percent"].as_f64()),
            (Some(1.0), Some(20.0))
        );
        assert_eq!(v["unmeasured"][0]["account"], "copilot");
        // Turns can always be counted.
        t.measure = "turns".into();
        let turns = Budget::parse("b", &t).unwrap();
        let s = status(&conn, &turns, None, now).unwrap();
        assert_eq!((s.spent, s.unknown.len()), (3.0, 0));
        // What an account's last turn reported.
        assert_eq!(
            account_reported(&conn, "copilot", Measure::Usd).unwrap(),
            Err("it reports no cost".into())
        );
        assert_eq!(
            account_reported(&conn, "claude", Measure::Usd).unwrap(),
            Ok(true)
        );
        assert_eq!(
            account_reported(&conn, "new", Measure::Usd).unwrap(),
            Ok(false)
        );
        assert_eq!(
            account_reported(&conn, "copilot", Measure::Turns).unwrap(),
            Ok(true)
        );
    }

    #[test]
    fn usage_is_added_up_by_account_org_item_model_and_day_with_what_was_not_reported_beside_it() {
        let conn = meter();
        let utc = tz("UTC");
        let day = at("2026-12-14T23:00:00+00:00[UTC]");
        ran(
            &conn,
            1,
            1,
            "acme",
            "claude",
            "build",
            day,
            Some(1.0),
            Some(10),
        );
        ran(
            &conn,
            2,
            1,
            "acme",
            "copilot",
            "build",
            day + 7200,
            None,
            None,
        );
        ran(
            &conn,
            3,
            2,
            "default",
            "claude",
            "simple",
            day + 7300,
            Some(0.5),
            Some(5),
        );
        let by = |by: &str, since: i64| usage(&conn, by, since, &utc).unwrap();
        let accounts = by("account", 0);
        assert_eq!(accounts.len(), 2);
        assert_eq!(
            (
                accounts[0]["account"].as_str(),
                accounts[0]["turns"].as_i64(),
                accounts[0]["cost_usd"].as_f64(),
                accounts[0]["input_tokens"].as_i64()
            ),
            (Some("claude"), Some(2), Some(1.5), Some(15))
        );
        assert!(accounts[1]["cost_usd"].is_null() && accounts[1]["input_tokens"].is_null());
        assert_eq!(
            (
                accounts[1]["turns_without_cost"].as_i64(),
                accounts[1]["turns_without_tokens"].as_i64()
            ),
            (Some(1), Some(1))
        );
        let days = by("day", 0);
        assert_eq!(
            days.iter()
                .map(|d| (d["day"].as_str().unwrap(), d["turns"].as_i64().unwrap()))
                .collect::<Vec<_>>(),
            [("2026-12-14", 1), ("2026-12-15", 2)]
        );
        // In Tokyo all three are on the 15th.
        assert_eq!(usage(&conn, "day", 0, &tz("Asia/Tokyo")).unwrap().len(), 1);
        assert_eq!(by("org", 0).len(), 2);
        assert_eq!(by("item", 0)[0]["item"], 1);
        assert_eq!(by("account", day + 7000)[0]["turns"], 1);
        // The model each turn's program said it used.
        let models = by("model", 0);
        assert_eq!(
            (
                models.len(),
                models[0]["model"].as_str(),
                models[0]["turns"].as_i64()
            ),
            (1, Some("m"), Some(3))
        );
        assert!(usage(&conn, "project", 0, &utc)
            .unwrap_err()
            .contains("by is"));
        assert_eq!(
            since_of("2026-12-15", &utc).unwrap(),
            at("2026-12-15T00:00:00+00:00[UTC]")
        );
        assert_eq!(since_of("1700000000", &utc).unwrap(), 1_700_000_000);
        assert!(since_of("yesterday", &utc).is_err());
        assert!(usage_table("model", &models).starts_with("last model"));
        let table = usage_table("account", &accounts);
        assert!(
            table.contains("unknown")
                && table.contains("1.5000")
                && table.contains("cost: 1, tokens: 1 turns"),
            "{table}"
        );
    }
}
