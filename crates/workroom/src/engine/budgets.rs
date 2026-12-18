//! Budgets at work: the check before a turn starts, the meter's row for each turn, and the API.
//!
//! What this file promises:
//!
//! - **A budget is checked when a turn starts, and only then.** Every turn of an agent starts in
//!   `begin_turn_with`, whoever asks for it (the person, a workflow's `start_agent`, Workroom's own retry), and
//!   every one comes through [`Engine::budget_gate`] there. A turn that is running is never ended for a budget:
//!   ending one throws away work that is already paid for, and may leave files half written. So a budget can be
//!   passed by what the turns that were running when it filled up go on to use.
//! - **At or past its limit a budget refuses the turn**, with 409 and why, and writes `budget.stop`. A workflow
//!   whose `start_agent` is refused flags the item for the person, as for any agent that could not be started.
//! - **Past `warn_at` the turn starts**, and the item is told once in the budget's period (`budget.warn`).
//! - **What cannot be measured is said, not counted as 0.** A budget in `usd` or `tokens` adds up what programs
//!   reported. A turn whose program reports none of it starts, and the item is told once in the period that this
//!   budget cannot count it and why (`budget.unmeasured`). The reported part still counts: a budget that is past
//!   its limit by what was reported refuses.
//! - **A person lifts a stop, nobody else.** `POST /api/budgets/ID/allow {"turns": n}` lets `n` more turns
//!   through in the period (`budget.allow`; each turn that uses one writes `budget.pass`), or the person raises
//!   the limit. An allowed turn is used only by a turn that is made: one let through that then cannot start (its
//!   sandbox cannot be made) keeps it, and writes no `budget.pass` or warning; one that is made and whose program
//!   never starts (the meter's `not_started`) gives it back, with `budget.return` beside its `budget.pass`. Workroom never raises one, and never moves work to another account because one is used up
//!   (only an account's own usage limit can, and only with `agent.fallback`: `rest.rs`).
//! - **A command of a workflow is not a turn**: `run_command` calls no model, so no budget counts it, not one in
//!   `turns` either.
//!
//! The budgets are the settings file's as it is now (`Engine::agents`), so a change is used from the next turn.

use std::sync::Arc;

use super::settings_page::{unusable, SAVING_SETTINGS};
use super::*;
use crate::budgets::{self, Budget, BudgetText, Measure, Reported, Tokens, Turn, BUDGET_KEYS};
use crate::settings::{self, Settings};

/// Why a turn of Claude Code on a model server of the person's own has no cost.
pub(super) const SERVER_NO_COST: &str = "this account runs Claude Code on a model server of your own: the cost Claude Code \
    reports is its own estimate from Anthropic's price list, which says nothing about your server, so none is kept";

/// Why a turn of an agent has no value of a measure before it has run, when that is known: none when its program
/// is expected to report one.
fn expected_missing(agent: &AgentEntry, measure: Measure) -> Option<String> {
    let name = agent.kind.name();
    match (measure, agent.kind.protocol()) {
        (Measure::Turns, _) => None,
        (Measure::Usd, Protocol::Acp) => Some(format!(
            "{name} has reported no cost in US dollars: over the Agent Client Protocol a cost is optional, and \
             Workroom works out no price of its own"
        )),
        (Measure::Tokens, Protocol::Acp) => Some(no_acp_tokens(name)),
        (Measure::Usd, _) => agent.server.as_ref().map(|_| SERVER_NO_COST.to_string()),
        (Measure::Tokens, _) => None,
    }
}

/// Why a budget in `measure` for this agent's account could never count a turn, when that is certain before any
/// turn: Claude Code on a model server of the person's own never keeps a cost. (An ACP program's cost is optional:
/// it may report one, so such a budget is saved and says when it cannot count.)
fn refused_measure(agent: &AgentEntry, measure: Measure) -> Option<String> {
    match (measure, agent.kind.protocol()) {
        (Measure::Usd, Protocol::Acp) => None,
        (Measure::Usd, _) => agent.server.as_ref().map(|_| {
            "it runs on a model server of your own, which has no price: no cost is kept for its turns".to_string()
        }),
        _ => None,
    }
}

/// The agent an account id names, among those offered for tasks now.
fn agent_of_account<'a>(agents: &'a crate::settings::Agents, id: &str) -> Option<&'a AgentEntry> {
    std::iter::once(&agents.every)
        .chain(agents.projects.values())
        .chain(agents.choices.values())
        .find(|a| a.id == id)
}

fn no_acp_tokens(name: &str) -> String {
    format!(
        "{name} reports no tokens for a turn: the Agent Client Protocol's settled part says how full the \
         conversation is, not what a turn used"
    )
}

/// What [`Engine::budget_gate`] let through, for the turn it was asked about: the budgets the turn goes past on a
/// turn the person allowed, those past their warning, and those that cannot count it, each with its status then.
#[derive(Debug, Default)]
pub(super) struct BudgetPass {
    task_id: i64,
    account: String,
    by: String,
    lifted: Vec<(Budget, budgets::Status)>,
    warned: Vec<(Budget, budgets::Status)>,
    unmeasured: Vec<(Budget, budgets::Status, String)>,
}

/// Give back, without a word, the turns allowed past a budget that [`BudgetPass::take_allowed`] used for a turn that
/// was written but never ran (its thread could not be started): nothing was said of them yet
/// ([`Engine::budget_passed`] comes after).
pub(super) fn untake_allowed(c: &Connection, rows: &[i64]) -> Result<(), String> {
    for id in rows {
        db::exec(
            c,
            "UPDATE budget_allowed SET used = used - 1 WHERE id = ?1 AND used > 0",
            params![id],
        )?;
    }
    Ok(())
}

impl BudgetPass {
    /// A budget's line in the record.
    fn detail(&self, b: &Budget, s: &budgets::Status) -> Value {
        json!({"budget": b.id, "scope": b.scope.text(), "measure": b.measure.word(), "limit": b.limit,
            "period": b.period.word(), "period_start": s.start, "period_end": s.end, "spent": s.spent,
            "percent": (s.percent(b) * 10.0).round() / 10.0, "account": self.account, "by": self.by})
    }

    /// Use one allowed turn of each budget the turn goes past, in the same step that makes the turn: an allowance is
    /// used only by a turn that is there. A failure here makes no turn. Returns the rows of `budget_allowed` it
    /// used, so that a turn whose program then never starts gives them back ([`Engine::budget_give_back`]).
    pub(super) fn take_allowed(&self, c: &Connection) -> Result<Vec<i64>, String> {
        let mut used = Vec::new();
        for (b, s) in &self.lifted {
            let item = if b.scope == budgets::Scope::Item {
                self.task_id
            } else {
                0
            };
            let row = db::one(
                c,
                "SELECT id FROM budget_allowed WHERE budget = ?1 AND period_start = ?2 AND item = ?3 AND used < turns \
                 ORDER BY id LIMIT 1",
                params![b.id, s.start, item],
            )?
            .and_then(|r| r["id"].as_i64());
            if let Some(id) = row {
                db::exec(
                    c,
                    "UPDATE budget_allowed SET used = used + 1 WHERE id = ?1",
                    params![id],
                )?;
                used.push(id);
            }
        }
        Ok(used)
    }
}

/// A currency's name as an agent gave it, when it is short and plain.
fn currency(text: &str) -> String {
    let ok =
        !text.is_empty() && text.len() <= 12 && text.chars().all(|c| c.is_ascii_alphanumeric());
    if ok {
        text.to_string()
    } else {
        "another unit".into()
    }
}

/// What a turn's program reported, from the end of the turn. `cost` is the turn's own share of the total its
/// result named, when it named one.
pub(super) fn reported_of(ctx: &TurnCtx, end: &TurnEnd, cost: Option<f64>) -> Reported {
    reported(ctx.kind, ctx.own_server, &ctx.model, end, cost)
}

/// The same, from what it needs of the turn: the program, whether it ran on a model server of the person's own,
/// and the model chosen for the task (kept when the program named none itself).
fn reported(
    kind: AgentKind,
    own_server: bool,
    chosen: &str,
    end: &TurnEnd,
    cost: Option<f64>,
) -> Reported {
    let name = kind.name();
    let acp = kind.protocol() == Protocol::Acp;
    let model = match end.model.as_str() {
        "" => chosen.to_string(),
        said => said.to_string(),
    };
    let (cost_usd, no_cost) = match (cost, acp) {
        (Some(_), false) if own_server => (None, SERVER_NO_COST.to_string()),
        (Some(c), _) => (Some(c), String::new()),
        (None, false) if end.result.is_none() => (
            None,
            format!("{name} ended without a result message, which is where it reports what a turn cost"),
        ),
        (None, false) => (
            None,
            format!("{name}'s result message named no cost (total_cost_usd)"),
        ),
        (None, true) => (
            None,
            match &end.acp_cost {
                Some((_, unit)) => format!(
                    "{name} reported a cost in {}, not in US dollars, and Workroom converts nothing",
                    currency(unit)
                ),
                None => format!(
                    "{name} reported no cost: over the Agent Client Protocol a cost is optional, and Workroom \
                     works out no price of its own"
                ),
            },
        ),
    };
    let no_tokens = match (end.tokens, acp) {
        (Some(_), _) => String::new(),
        (None, true) => no_acp_tokens(name),
        (None, false) if end.result.is_none() => {
            format!(
                "{name} ended without a result message, which is where it reports a turn's tokens"
            )
        }
        (None, false) => format!("{name}'s result message had no usage"),
    };
    Reported {
        model,
        tokens: end.tokens,
        cost_usd,
        no_cost,
        no_tokens,
    }
}

/// What a person is told when a budget stopped a turn from starting: why, and what they can do, in words. How a
/// program asks for the same is not in these words (`stop_api`).
fn stop_words(why: &[String], budgets: &[&str]) -> String {
    let (which, its) = match budgets {
        [one] => (format!("the budget {one}"), "its"),
        many => (format!("the budgets {}", many.join(", ")), "their"),
    };
    format!(
        "no turn was started: {}. Nothing that was running was stopped. To go on, raise {its} limit in the \
         settings file, or allow more turns past {which}; then send your message or choose the outcome again.",
        why.join("; ")
    )
}

/// The requests that lift a stop, for a program that calls the API: kept apart from the words a person reads.
fn stop_api(b: &Budget, task_id: i64) -> Value {
    let item = if b.scope == budgets::Scope::Item {
        format!(", \"item\": {task_id}")
    } else {
        String::new()
    };
    json!({
        "allow_more_turns": format!("POST /api/budgets/{}/allow {{\"turns\": N{item}}}", b.id),
        "raise_limit": format!("POST /api/budgets/{} {{\"limit\": N}}", b.id),
    })
}

/// What a person is told after allowing more turns past a budget.
fn allowed_words(left: i64, id: &str, in_period: bool, over: bool) -> String {
    format!(
        "{left} more turn{} may start past the budget {id}{}{}. Send your message again, or choose the item's outcome again, to go on.",
        if left == 1 { "" } else { "s" },
        if in_period { " in this period" } else { "" },
        if over { "" } else { " (it is not used up now, so they are kept until it is)" },
    )
}

impl Engine {
    /// What a budget asks of a turn on this task as this agent.
    pub(super) fn budget_turn(task: &Value, agent: &AgentEntry) -> Turn {
        Turn {
            task_id: task["id"].as_i64().unwrap_or(0),
            org: budgets::org_of(task),
            account: agent.id.clone(),
            workflow: task["workflow"].as_str().unwrap_or("").to_string(),
        }
    }

    /// Once in a budget's period (and, for an `item` budget, once for the item): true the first time.
    fn budget_mark(&self, b: &Budget, start: i64, kind: &str, key: &str) -> bool {
        self.db(|c| {
            db::exec(
                c,
                "INSERT OR IGNORE INTO budget_marks (budget, period_start, kind, key, ts) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![b.id, start, kind, key, now()],
            )
        })
        .is_ok_and(|n| n > 0)
    }

    /// Before a turn starts: every budget that counts it is asked. One at or past its limit, with no turn the
    /// person allowed left, refuses the turn. Called under the lock that starts turns one at a time, so two turns
    /// cannot both take the last allowed one.
    ///
    /// What lets the turn start is only decided here: the turn may still not start (its sandbox cannot be made,
    /// the message it was to send has gone), so an allowed turn is used, and `budget.pass`, `budget.warn` and
    /// `budget.unmeasured` are written, by [`Engine::budget_passed`] once the turn is there.
    pub(super) fn budget_gate(&self, task: &Value, agent: &AgentEntry, by: &str) -> R<BudgetPass> {
        let all = self.agents().budgets.clone();
        let turn = Self::budget_turn(task, agent);
        let task_id = turn.task_id;
        let mut pass = BudgetPass {
            task_id,
            account: turn.account.clone(),
            by: by.to_string(),
            ..BudgetPass::default()
        };
        if all.is_empty() {
            return Ok(pass);
        }
        let now = now();
        let mut stops: Vec<(Budget, budgets::Status)> = Vec::new();
        let BudgetPass {
            lifted,
            warned,
            unmeasured,
            ..
        } = &mut pass;
        for b in all.iter().filter(|b| b.scope.matches(&turn)) {
            let item = (b.scope == budgets::Scope::Item).then_some(task_id);
            let s = self.db(|c| budgets::status(c, b, item, now)).map_err(|e| {
                // A budget that cannot be worked out stops the turn: it is not passed over as if there were none.
                no(
                    409,
                    format!(
                        "the budget {} could not be checked, so no turn it counts starts: {}",
                        b.id, e.text
                    ),
                )
            })?;
            if s.over(b) {
                if s.allowed_left > 0 {
                    lifted.push((b.clone(), s));
                } else {
                    stops.push((b.clone(), s));
                }
                continue;
            }
            if s.warns(b) {
                warned.push((b.clone(), s.clone()));
            }
            // Only for an agent whose program is one that may not report: what Claude Code reports is known.
            let missing = match agent.kind.protocol() {
                Protocol::Acp => {
                    match self.db(|c| budgets::account_reported(c, &agent.id, b.measure))? {
                        Ok(true) => None,
                        Ok(false) => expected_missing(agent, b.measure),
                        Err(why) => Some(why),
                    }
                }
                _ => expected_missing(agent, b.measure),
            };
            if let Some(why) = missing {
                unmeasured.push((b.clone(), s, why));
            }
        }
        if !stops.is_empty() {
            let why: Vec<String> = stops
                .iter()
                .map(|(b, s)| {
                    format!(
                        "the budget {} ({}) is used up: {} of {} counted{}",
                        b.id,
                        b.in_words(),
                        b.measure.amount(s.spent),
                        b.measure.amount(b.limit),
                        match s.end {
                            Some(end) => format!(
                                ", until {}",
                                budgets::zone(b.tz.as_deref())
                                    .map(|tz| budgets::shown(end, &tz))
                                    .unwrap_or_default()
                            ),
                            None => String::new(),
                        }
                    )
                })
                .collect();
            let text = stop_words(
                &why,
                &stops.iter().map(|(b, _)| b.id.as_str()).collect::<Vec<_>>(),
            );
            let api = stop_api(&stops[0].0, task_id);
            for (b, s) in &stops {
                self.note(task_id, "workroom", "budget.stop", pass.detail(b, s));
            }
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": format!("Budget: {text}"), "error": true,
                    "budget": {"stop": stops.iter().map(|(b, _)| b.id.clone()).collect::<Vec<_>>(), "api": api}}),
            );
            let mut refusal = no(409, text);
            refusal.api = Some(api);
            return Err(refusal);
        }
        Ok(pass)
    }

    /// What [`Engine::budget_gate`] decided, said once the turn it let through is there: `budget.pass` for each
    /// allowed turn it used ([`BudgetPass::take_allowed`], in the step that makes the turn), and the budgets' warnings.
    pub(super) fn budget_passed(&self, pass: &BudgetPass) {
        let task_id = pass.task_id;
        let key = |b: &Budget| match b.scope {
            budgets::Scope::Item => task_id.to_string(),
            _ => String::new(),
        };
        for (b, s) in &pass.lifted {
            let mut d = pass.detail(b, s);
            d["allowed_turns_left"] = json!(s.allowed_left - 1);
            self.note(task_id, "workroom", "budget.pass", d);
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": format!(
                    "Budget {} ({}) is used up; this turn is one you allowed past it. {} more may start.",
                    b.id, b.in_words(), s.allowed_left - 1
                ), "budget": {"pass": b.id}}),
            );
        }
        for (b, s) in &pass.warned {
            if self.budget_mark(b, s.start, "warn", &key(b)) {
                self.note(task_id, "workroom", "budget.warn", pass.detail(b, s));
                self.notice(notices::Notice {
                    key: format!("budget-{}-{}-{}", b.id, s.start, key(b)),
                    kind: "budget",
                    task_id,
                    room_id: 0,
                    title: format!("Budget {} is {:.0}% used", b.id, s.percent(b)),
                    body: format!(
                        "{} of {} ({}). At the limit no turn it counts starts.",
                        b.measure.amount(s.spent),
                        b.measure.amount(b.limit),
                        b.in_words()
                    ),
                });
                self.emit(
                    task_id,
                    0,
                    "note",
                    json!({"text": format!(
                        "Budget {} ({}) is {:.0}% used: {} of {}. The turn starts. At the limit no turn it counts starts.",
                        b.id, b.in_words(), s.percent(b), b.measure.amount(s.spent), b.measure.amount(b.limit)
                    ), "budget": {"warn": b.id}}),
                );
            }
        }
        for (b, s, why) in &pass.unmeasured {
            if self.budget_mark(
                b,
                s.start,
                "unmeasured",
                &format!("{}/{}", key(b), pass.account),
            ) {
                let mut d = pass.detail(b, s);
                d["why"] = json!(why);
                self.note(task_id, "workroom", "budget.unmeasured", d);
                self.emit(
                    task_id,
                    0,
                    "note",
                    json!({"text": format!(
                        "Budget {} ({}) cannot count this turn, so it does not stop it: {why}. A budget in turns can.",
                        b.id, b.in_words()
                    ), "budget": {"unmeasured": b.id}}),
                );
            }
        }
    }

    /// A turn whose program never started (the meter's `not_started`) used nothing, and no budget counts it: the
    /// turns a person allowed past a stop that it took ([`BudgetPass::take_allowed`]) are given back, each with
    /// `budget.return` in the record beside the `budget.pass` its start wrote, and a note on the item.
    pub(super) fn budget_give_back(&self, task_id: i64, turn_id: i64, rows: &[i64]) {
        for id in rows {
            let back = self.db(|c| {
                let n = db::exec(
                    c,
                    "UPDATE budget_allowed SET used = used - 1 WHERE id = ?1 AND used > 0",
                    params![id],
                )?;
                if n == 0 {
                    return Ok(None);
                }
                db::one(
                    c,
                    "SELECT a.budget, a.period_start, a.item, (SELECT COALESCE(SUM(turns - used), 0) FROM budget_allowed o \
                     WHERE o.budget = a.budget AND o.period_start = a.period_start AND o.item = a.item) AS left \
                     FROM budget_allowed a WHERE a.id = ?1",
                    params![id],
                )
            });
            let row = match back {
                Ok(Some(row)) => row,
                Ok(None) => continue,
                Err(e) => {
                    eprintln!(
                        "workroom: the turn allowed past a budget that turn {turn_id} took could not be given back: {}",
                        e.text
                    );
                    continue;
                }
            };
            let budget = row["budget"].as_str().unwrap_or("").to_string();
            let left = row["left"].as_i64().unwrap_or(0);
            self.note(
                task_id,
                "workroom",
                "budget.return",
                json!({"budget": budget, "period_start": row["period_start"], "turn": turn_id,
                    "allowed_turns_left": left, "why": budgets::NOT_STARTED}),
            );
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": format!(
                    "The turn's program never started, so it is not one of the turns you allowed past budget {budget}: {left} more may start."
                ), "budget": {"return": budget}}),
            );
        }
    }

    /// The meter's row of a turn that has started.
    pub(super) fn meter_begin(&self, turn_id: i64, task: &Value, agent: &AgentEntry, by: &str) {
        let turn = Self::budget_turn(task, agent);
        let done = self.db(|c| {
            budgets::meter_start(
                c,
                turn_id,
                &turn,
                task["project_id"].as_i64().unwrap_or(0),
                agent.kind.word(),
                task["step"].as_str().unwrap_or(""),
                by,
                now(),
            )
        });
        if let Err(e) = done {
            eprintln!("workroom: turn {turn_id} is not in the meter: {}", e.text);
        }
    }

    /// The meter's row of a turn that has ended, with what its program reported.
    pub(super) fn meter_finish(&self, turn_id: i64, state: &str, reported: &Reported) {
        if let Err(e) = self.db(|c| budgets::meter_end(c, turn_id, state, reported, now())) {
            eprintln!(
                "workroom: what turn {turn_id} used is not in the meter: {}",
                e.text
            );
        }
    }

    // ------------------------------------------------------------------ the API

    /// `GET /api/budgets`: each budget with how much of it is used in its period now.
    pub fn budgets_view(&self) -> R<Value> {
        let agents = self.agents();
        let now = now();
        let mut out = Vec::new();
        for b in &agents.budgets {
            let mut v = self.db(|c| budgets::view(c, b, now))?;
            // An account's budget whose program is not expected to report its measure says so before any turn.
            if let budgets::Scope::Account(id) = &b.scope {
                let agent = agent_of_account(&agents, id);
                let known = agent.is_some()
                    || agents.account(id).is_some()
                    || AgentKind::of_default_login(id).is_some();
                if !known {
                    v["problem"] = json!(format!(
                        "there is no account {id}: this budget counts nothing"
                    ));
                }
                let reported = self.db(|c| budgets::account_reported(c, id, b.measure))?;
                let missing = match (agent, reported) {
                    (Some(a), Ok(false)) => expected_missing(a, b.measure),
                    (Some(a), Err(why)) if a.kind.protocol() == Protocol::Acp => Some(why),
                    _ => None,
                };
                if let Some(why) = missing {
                    v["cannot_measure"] = json!(why);
                    if v["unmeasured"].as_array().is_none_or(Vec::is_empty) {
                        v["spent"] = Value::Null;
                        v["percent"] = Value::Null;
                    }
                }
            }
            out.push(v);
        }
        // For the form: which measure each account offered for tasks cannot be counted, and why, before any turn.
        let mut cannot = serde_json::Map::new();
        for a in std::iter::once(&agents.every)
            .chain(agents.projects.values())
            .chain(agents.choices.values())
        {
            let why = |m: Measure| expected_missing(a, m).map_or(Value::Null, |w| json!(w));
            let refused = |m: Measure| json!(refused_measure(a, m).is_some());
            cannot.insert(
                a.id.clone(),
                json!({"usd": why(Measure::Usd), "tokens": why(Measure::Tokens),
                    "usd_refused": refused(Measure::Usd), "tokens_refused": refused(Measure::Tokens)}),
            );
        }
        Ok(json!({
            "budgets": out,
            "cannot": cannot,
            "file": settings::file_path().map(|p| p.display().to_string()),
            "keys": BUDGET_KEYS,
            "problem": self.agents_problem(),
        }))
    }

    /// `GET /api/usage?by=account|org|item|model|day&since=`: what the meter holds, added up. Without `since`, this
    /// month in the machine's time zone.
    /// `tz` is the zone whose calendar `since` (a day) and the days of `by=day` are in: the page sends the browser's,
    /// so its days are the person's own. Without it, the machine's; and the machine's too for a name this machine's
    /// time zone database does not have (an older one, or none), so the page still shows the usage: the answer's
    /// `tz` says which zone was counted in, and `tz_unknown` the name that was not.
    pub fn usage_view(&self, by: Option<&str>, since: Option<&str>, tz: Option<&str>) -> R<Value> {
        let asked = tz.map(str::trim).filter(|t| !t.is_empty());
        let (tz, unknown) = match asked.map(|name| (name, budgets::zone(Some(name)))) {
            Some((_, Ok(zone))) => (zone, None),
            Some((name, Err(_))) => (jiff::tz::TimeZone::system(), Some(name)),
            None => (jiff::tz::TimeZone::system(), None),
        };
        let by = by.unwrap_or("account");
        let since = match since {
            Some(text) => budgets::since_of(text, &tz).map_err(|e| no(400, e))?,
            None => {
                budgets::bounds(budgets::Period::Month, &tz, now())
                    .map_err(|e| no(500, e))?
                    .0
            }
        };
        let rows = {
            let conn = lock(&self.db);
            budgets::usage(&conn, by, since, &tz).map_err(|e| no(400, e))?
        };
        let zone = tz.iana_name();
        let mut answer = json!({"by": by, "since": since, "tz": zone, "usage": rows,
            "note": "Sums are of what the agent programs reported. A turn that reported no cost or no tokens is counted beside them, not as 0."});
        if let Some(name) = unknown {
            answer["tz_unknown"] = json!(name);
        }
        Ok(answer)
    }

    /// An account's budget in a measure its program never reports could never count a turn: refused, with the
    /// measure that can. Only where that is certain before any turn (`refused_measure`); a measure a program may
    /// or may not report is saved, and the budget's row says when it cannot count.
    fn measurable(&self, b: &Budget) -> R<()> {
        let budgets::Scope::Account(id) = &b.scope else {
            return Ok(());
        };
        let agents = self.agents();
        let Some(agent) = agent_of_account(&agents, id) else {
            return Ok(());
        };
        match refused_measure(agent, b.measure) {
            Some(why) => Err(no(
                400,
                format!(
                    "not saved: a budget in dollars for {} could never count a turn: {why}. Count its turns or tokens instead",
                    agents.name_of(agent)
                ),
            )),
            None => Ok(()),
        }
    }

    fn save_budgets(
        self: &Arc<Self>,
        before: &Settings,
        after: &Settings,
        action: &str,
        detail: Value,
    ) -> R<PathBuf> {
        self.save_settings(
            before,
            after,
            super::settings_page::SettingsChange {
                check_key: None,
                action,
                subject: "settings",
                detail,
            },
        )
    }

    /// A new budget: `{"id", "scope", "measure", "limit", "period", "tz", "warn_at"}`.
    pub fn add_budget(self: &Arc<Self>, body: &Value) -> R<Value> {
        let id = body["id"].as_str().unwrap_or("").trim().to_string();
        budgets::id_ok(&id).map_err(|why| no(400, why))?;
        let text = text_of(body, None);
        let budget =
            Budget::parse(&id, &text).map_err(|why| no(400, format!("not saved: {why}")))?;
        self.measurable(&budget)?;
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        if before.budget_text(&id).is_some() {
            return Err(no(409, format!("there is a budget {id} already")));
        }
        let mut after = before.clone();
        after.put_budget(&id, Some(&text));
        let file = self.save_budgets(&before, &after, "settings.budget.add", budget.json())?;
        Ok(json!({
            "ok": true, "budget": budget.json(),
            "said": format!("Budget {id} saved to {}: {}. It is checked before each turn it counts, from the next one.",
                file.display(), budget.in_words()),
        }))
    }

    /// A budget changed in place. A key the body leaves out stays as it is; an empty value takes it out.
    pub fn change_budget(self: &Arc<Self>, id: &str, body: &Value) -> R<Value> {
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let was = before
            .budget_text(id)
            .ok_or_else(|| not_found("budget", id))?;
        let text = text_of(body, Some(&was));
        let budget =
            Budget::parse(id, &text).map_err(|why| no(400, format!("not saved: {why}")))?;
        if Budget::parse(id, &was).is_ok_and(|w| w == budget) {
            return Ok(json!({"ok": true, "same": true, "budget": budget.json()}));
        }
        self.measurable(&budget)?;
        let mut after = before.clone();
        after.put_budget(id, Some(&text));
        let mut detail = budget.json();
        detail["was"] = Budget::parse(id, &was)
            .map(|w| w.json())
            .unwrap_or(Value::Null);
        let file = self.save_budgets(&before, &after, "settings.budget.change", detail)?;
        Ok(json!({
            "ok": true, "budget": budget.json(),
            "said": format!("Budget {id} saved to {}: {}.", file.display(), budget.in_words()),
        }))
    }

    /// A budget taken out of the file. The meter keeps what it counted.
    pub fn remove_budget(self: &Arc<Self>, id: &str) -> R<Value> {
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let was = before
            .budget_text(id)
            .ok_or_else(|| not_found("budget", id))?;
        let mut after = before.clone();
        after.put_budget(id, None);
        let detail = json!({"id": id, "scope": was.scope, "measure": was.measure, "limit": was.limit,
            "period": was.period, "tz": was.tz, "warn_at": was.warn_at});
        let file = self.save_budgets(&before, &after, "settings.budget.remove", detail)?;
        Ok(json!({
            "ok": true,
            "said": format!("Budget {id} taken out of {}. Nothing is checked against it from the next turn on; what was metered stays.", file.display()),
        }))
    }

    /// `POST /api/budgets/ID/allow {"turns": n}`: `n` more turns may start past this budget's limit in the
    /// period it is in now. For an `item` budget, `{"item": N}` says for which item.
    pub fn allow_budget(self: &Arc<Self>, id: &str, body: &Value) -> R<Value> {
        let agents = self.agents();
        let b = agents
            .budgets
            .iter()
            .find(|b| b.id == id)
            .ok_or_else(|| not_found("budget", id))?;
        let turns = body["turns"]
            .as_i64()
            .filter(|n| (1..=1000).contains(n))
            .ok_or_else(|| {
                no(
                    400,
                    "send {\"turns\": N}: how many more turns may start, from 1 to 1000",
                )
            })?;
        let item = match (&b.scope, body["item"].as_i64()) {
            (budgets::Scope::Item, Some(n)) => {
                self.row("tasks", n).map_err(named_in_body)?;
                n
            }
            (budgets::Scope::Item, None) => {
                return Err(no(
                    400,
                    "this budget counts each item alone: send {\"turns\": N, \"item\": ID} to say for which item",
                ))
            }
            _ => 0,
        };
        let _one = lock(&self.starting);
        let s = self.db(|c| budgets::status(c, b, (item > 0).then_some(item), now()))?;
        let detail = json!({"budget": b.id, "scope": b.scope.text(), "measure": b.measure.word(), "limit": b.limit,
            "period": b.period.word(), "period_start": s.start, "period_end": s.end, "spent": s.spent,
            "turns": turns, "item": if item > 0 { json!(item) } else { Value::Null }});
        let subject = if item > 0 {
            subject(item)
        } else {
            "settings".to_string()
        };
        // Written to the record first: a turn that goes past a limit goes by an allowance that is in the record.
        self.rec("person", "budget.allow", &subject, detail)
            .map_err(|e| {
                no(
                    500,
                    format!("not allowed: it could not be written to the record ({e})"),
                )
            })?;
        self.db(|c| {
            db::exec(
                c,
                "INSERT INTO budget_allowed (budget, period_start, item, turns, ts) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![b.id, s.start, item, turns, now()],
            )
        })?;
        let left = s.allowed_left + turns;
        Ok(json!({
            "ok": true, "budget": b.id, "allowed_turns_left": left, "period_end": s.end,
            "said": allowed_words(left, id, b.period != budgets::Period::Total, s.over(b)),
        }))
    }
}

/// A budget's values from the page's JSON: strings or numbers. With `was`, a key the body does not hold keeps
/// its value.
fn text_of(body: &Value, was: Option<&BudgetText>) -> BudgetText {
    let pick = |key: &str, old: Option<&String>| match body.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Null) | None => old.cloned().unwrap_or_default(),
        Some(_) => "?".into(),
    };
    BudgetText {
        scope: pick("scope", was.map(|w| &w.scope)),
        measure: pick("measure", was.map(|w| &w.measure)),
        limit: pick("limit", was.map(|w| &w.limit)),
        period: pick("period", was.map(|w| &w.period)),
        tz: pick("tz", was.map(|w| &w.tz)),
        warn_at: pick("warn_at", was.map(|w| &w.warn_at)),
    }
}

/// What a result message of Claude Code adds to the turn's tokens: its `usage` is of that one answer.
pub(super) fn add_claude_usage(end: &mut TurnEnd, result: &Value) {
    if let Some(t) = Tokens::of_claude(&result["usage"]) {
        end.tokens = Some(end.tokens.unwrap_or_default().plus(t));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_is_worded_for_a_person_and_the_requests_are_kept_apart() {
        let text = stop_words(
            &["the budget local-turns (...) is used up: 3 of 3 counted".into()],
            &["local-turns"],
        );
        assert!(
            text.contains("raise its limit in the settings file, or allow more turns past the budget local-turns;"),
            "{text}"
        );
        assert!(
            !text.contains("POST") && !text.contains("/api/") && !text.contains('{'),
            "{text}"
        );
        let two = stop_words(&["a".into(), "b".into()], &["one", "two"]);
        assert!(
            two.contains("raise their limit") && two.contains("past the budgets one, two;"),
            "{two}"
        );
        // No space before the full stop, with a period or without one.
        let total = allowed_words(2, "local-turns", false, true);
        assert!(
            total.starts_with("2 more turns may start past the budget local-turns. Send"),
            "{total}"
        );
        let month = allowed_words(1, "m", true, false);
        assert!(
            month.starts_with("1 more turn may start past the budget m in this period (it is not used up now, so they are kept until it is). Send"),
            "{month}"
        );
    }

    #[test]
    fn a_change_keeps_what_the_body_leaves_out_and_takes_numbers_as_they_are_written() {
        let was = BudgetText {
            scope: "org:acme".into(),
            measure: "usd".into(),
            limit: "5".into(),
            period: "month".into(),
            tz: "UTC".into(),
            warn_at: String::new(),
        };
        let raised = text_of(&json!({"limit": 7.5, "tz": ""}), Some(&was));
        assert_eq!(
            (
                raised.limit.as_str(),
                raised.tz.as_str(),
                raised.scope.as_str()
            ),
            ("7.5", "", "org:acme")
        );
        let new = text_of(
            &json!({"scope": " item ", "limit": 3, "warn_at": "90", "measure": true}),
            None,
        );
        assert_eq!(
            (
                new.scope.as_str(),
                new.limit.as_str(),
                new.warn_at.as_str(),
                new.measure.as_str()
            ),
            ("item", "3", "90", "?")
        );
    }

    #[test]
    fn what_a_program_did_not_report_is_unknown_with_the_reason_and_never_zero() {
        let tokens = Tokens {
            input: 1,
            output: 2,
            cache_read: 3,
            cache_write: 4,
        };
        let with_result = || TurnEnd {
            result: Some(json!({"subtype": "success"})),
            tokens: Some(tokens),
            model: "model-a".into(),
            ..TurnEnd::default()
        };
        // Claude Code, signed in: its cost and tokens as reported, and the model that answered.
        let r = reported(
            AgentKind::Claude,
            false,
            "chosen",
            &with_result(),
            Some(0.25),
        );
        assert_eq!(
            (
                r.cost_usd,
                r.tokens,
                r.model.as_str(),
                r.no_cost.as_str(),
                r.no_tokens.as_str()
            ),
            (Some(0.25), Some(tokens), "model-a", "", "")
        );
        // A cost of 0 that was reported is 0; no cost reported is unknown.
        assert_eq!(
            reported(AgentKind::Claude, false, "", &with_result(), Some(0.0)).cost_usd,
            Some(0.0)
        );
        let r = reported(AgentKind::Claude, false, "", &with_result(), None);
        assert!(
            r.cost_usd.is_none() && r.no_cost.contains("named no cost"),
            "{r:?}"
        );
        // On a model server of the person's own, Claude Code's estimate is not kept; its tokens are.
        let r = reported(AgentKind::Claude, true, "", &with_result(), Some(0.25));
        assert!(
            r.cost_usd.is_none()
                && r.no_cost.contains("model server of your own")
                && r.tokens == Some(tokens)
        );
        // No result at all: nothing is known, and the model is the one chosen for the task.
        let r = reported(
            AgentKind::Claude,
            false,
            "chosen",
            &TurnEnd::default(),
            None,
        );
        assert!(r.cost_usd.is_none() && r.tokens.is_none() && r.model == "chosen");
        assert!(
            r.no_cost.contains("without a result message")
                && r.no_tokens.contains("without a result message")
        );
        // An ACP agent: no cost, a cost in another unit, a cost in dollars; never tokens.
        let r = reported(AgentKind::Copilot, false, "", &TurnEnd::default(), None);
        assert!(
            r.cost_usd.is_none()
                && r.no_cost.contains("Copilot CLI reported no cost")
                && r.no_tokens.contains("reports no tokens")
        );
        let credits = TurnEnd {
            acp_cost: Some((3.0, "credits".into())),
            ..TurnEnd::default()
        };
        let r = reported(AgentKind::Antigravity, false, "", &credits, None);
        assert!(
            r.cost_usd.is_none() && r.no_cost.contains("a cost in credits, not in US dollars"),
            "{r:?}"
        );
        let odd = TurnEnd {
            acp_cost: Some((3.0, "<b>very long unit name</b>".into())),
            ..TurnEnd::default()
        };
        assert!(reported(AgentKind::Acp, false, "", &odd, None)
            .no_cost
            .contains("a cost in another unit"));
        let r = reported(AgentKind::Acp, false, "", &TurnEnd::default(), Some(0.02));
        assert_eq!((r.cost_usd, r.no_cost.as_str()), (Some(0.02), ""));
        // Before a turn: what is expected of each program.
        assert!(no_acp_tokens("X").starts_with("X reports no tokens"));
    }

    #[test]
    fn the_result_messages_of_one_turn_add_up_and_a_result_without_usage_adds_nothing() {
        let mut end = TurnEnd::default();
        add_claude_usage(&mut end, &json!({"total_cost_usd": 0.1}));
        assert_eq!(end.tokens, None);
        let usage = json!({"usage": {"input_tokens": 10, "output_tokens": 20, "cache_read_input_tokens": 300,
            "cache_creation_input_tokens": 40}});
        add_claude_usage(&mut end, &usage);
        add_claude_usage(&mut end, &usage);
        assert_eq!(
            end.tokens,
            Some(Tokens {
                input: 20,
                output: 40,
                cache_read: 600,
                cache_write: 80
            })
        );
    }
}
