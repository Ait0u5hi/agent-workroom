//! The meter: one row a turn, with what its program reported.

use super::*;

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
