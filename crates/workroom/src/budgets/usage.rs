//! Usage by account, organization, project or model, and `workroom usage`.

use super::*;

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
