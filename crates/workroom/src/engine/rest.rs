//! An account that reached its usage limit rests until the limit resets.
//!
//! Claude Code says so in its own words while a turn runs: a `rate_limit_event` line whose `status` is `rejected`
//! (and that is not running on paid overage) names the window (`five_hour`, `seven_day`, ...) and when it resets.
//! The turn then fails. Workroom:
//! - keeps the account as resting until that time (`account_rest`), says so on the item and in the record
//!   (`account.rest`), and shows it with the account (`/api/accounts`);
//! - refuses, with that time, to start another turn on the account while it rests, as a used-up budget does, so no
//!   turn is sent only to be turned away; a person's message to an item on it waits in the item's line instead, and
//!   goes by itself once the limit has reset;
//! - starts the cut turn again by itself once the limit has reset (`resume_after_limit`, looked at with the
//!   schedules), on the same account and in the same conversation, once: with the request as it first was, for
//!   whoever started it, and on the chain of messages between agents it was on. A turn that was such a start
//!   already, and is cut again, is not started a third time. Until then nothing that follows a turn runs for the
//!   cut one: no check, no workflow outcome, no queued or waiting message. A person who starts a turn on the item
//!   meanwhile (on another account), or finishes it, takes that over. When the start is refused at the reset (the
//!   account was limited again meanwhile, a budget is used up), it is tried again later rather than dropped.
//!
//! When the program gives no time, the account rests for an hour.
//!
//! Work moves to another account only where the person said so: `agent.fallback` lists accounts in order, and an
//! item on one of them whose account rests goes on with the next that does not rest and that the settings offer
//! (`fall_back`, before each turn), in a new conversation in the same work; the cut turn then starts again at once
//! instead of at the reset. With no list, or no account free, the item waits for its own account's reset.

use super::*;

/// How long an account rests when the program said it is limited but not until when.
pub const UNKNOWN_REST_SECS: i64 = 3600;
/// The longest rest kept: a later time given by a program is read as this.
pub const MOST_REST_SECS: i64 = 8 * 24 * 3600;
/// How long after the reset the cut turn is started again, so the first request is not early by a clock's skew.
pub const AFTER_RESET_SECS: i64 = 15;
/// How long after a refused start at the reset the cut turn is tried again, and how often, before it is left to
/// the person.
const RETRY_SECS: i64 = 600;
const MOST_TRIES: i64 = 6;

/// A turn that Workroom starts again by itself after its account's usage limit cut it: the chain of messages
/// between agents the cut turn was on (0 when none), so that a message the new turn sends goes one hop further
/// along it.
#[derive(Clone, Debug, Default)]
pub struct AfterLimit {
    pub chain: i64,
    pub hop: i64,
}

/// What the agent is told when the turn its account's usage limit cut starts again.
pub fn again_prompt(request: &str, moved: bool) -> String {
    if moved {
        format!("Your last turn was cut off because the account reached its usage limit. Nothing of the work is lost: go on from where it is. The request was:\n\n{request}")
    } else {
        format!("Your last turn was cut off because the account reached its usage limit. It has reset now. Nothing is lost: go on from where you were. The request was:\n\n{request}")
    }
}

/// Words with which Claude Code ends a turn that its account's usage limit refused, when no event said so. Only these:
/// a bare "limit reached" is also how other programs and model servers say a request's rate or a conversation's
/// length was too much ("Rate limit reached for requests", "context length limit reached"), which is no rest of the
/// account. They are read only from Claude Code (`limit_in_words`).
const LIMIT_WORDS: [&str; 2] = ["hit your limit", "usage limit reached"];

/// What a program said about its account's limit in a turn.
#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    /// The window, as the program names it (`five_hour`, `seven_day`, ...), or empty.
    pub kind: String,
    /// When it resets, in Unix seconds, if the program said.
    pub until: Option<i64>,
}

/// A `rate_limit_event` line of Claude Code: a limit when the account is refused and not on paid overage.
pub fn limit_of(v: &Value) -> Option<Limit> {
    let info = &v["rate_limit_info"];
    if info["status"] != "rejected" || info["isUsingOverage"] == true {
        return None;
    }
    // Seconds in what the program writes; a value in milliseconds is read as such.
    let until = info["resetsAt"]
        .as_f64()
        .map(|t| if t > 1e12 { t / 1000.0 } else { t } as i64);
    Some(Limit {
        kind: info["rateLimitType"].as_str().unwrap_or("").to_string(),
        until,
    })
}

/// A failed turn's last words that say the account's limit refused it. Only Claude Code's words are known: another
/// kind of agent saying something like them is not taken for its account's usage limit.
pub fn limit_in_words(kind: AgentKind, text: &str) -> bool {
    let low = text.to_lowercase();
    kind == AgentKind::Claude && LIMIT_WORDS.iter().any(|w| low.contains(w))
}

/// The time an account rests until: what the program said, kept between 5 seconds and `MOST_REST_SECS` from now.
pub fn rest_until(limit: &Limit, now: i64) -> i64 {
    limit
        .until
        .unwrap_or(now + UNKNOWN_REST_SECS)
        .clamp(now + 5, now + MOST_REST_SECS)
}

/// Keep that an account rests until `until`, after a limit of the window `kind`: an account that rests until later
/// already (a seven-day window, while a turn that gave no time asks for an hour) keeps the later rest and its window.
/// Returns until when, and after which window, it rests now.
pub fn keep_rest(
    c: &Connection,
    account: &str,
    until: i64,
    kind: &str,
    now: i64,
) -> Result<(i64, String), String> {
    db::exec(
        c,
        "INSERT INTO account_rest (account, until, kind, since) VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT (account) DO UPDATE SET \
           kind = CASE WHEN excluded.until > account_rest.until THEN excluded.kind ELSE account_rest.kind END, \
           since = CASE WHEN excluded.until > account_rest.until THEN excluded.since ELSE account_rest.since END, \
           until = MAX(account_rest.until, excluded.until)",
        params![account, until, kind, now],
    )?;
    let row = db::one(
        c,
        "SELECT until, kind FROM account_rest WHERE account = ?1",
        params![account],
    )?
    .unwrap_or(Value::Null);
    Ok((
        row["until"].as_i64().unwrap_or(until),
        row["kind"].as_str().unwrap_or(kind).to_string(),
    ))
}

/// A time as the person reads it, in this machine's time zone.
pub fn when(ts: i64) -> String {
    crate::budgets::zone(None)
        .map(|tz| crate::budgets::shown(ts, &tz))
        .unwrap_or_else(|_| ts.to_string())
}

impl Engine {
    /// Until when an account rests, if it does now.
    pub(super) fn resting(&self, account: &str) -> Option<(i64, String)> {
        let now = now();
        self.db(|c| {
            db::rows(
                c,
                "SELECT until, kind FROM account_rest WHERE account = ?1 AND until > ?2",
                params![account, now],
            )
        })
        .ok()?
        .first()
        .map(|r| {
            (
                r["until"].as_i64().unwrap_or(0),
                r["kind"].as_str().unwrap_or("").to_string(),
            )
        })
    }

    /// Whether an account's rest has ended less than `AFTER_RESET_SECS` ago.
    fn just_reset(&self, account: &str, now: i64) -> bool {
        self.db(|c| {
            db::rows(
                c,
                "SELECT 1 FROM account_rest WHERE account = ?1 AND until <= ?2 AND until + ?3 > ?2",
                params![account, now, AFTER_RESET_SECS],
            )
        })
        .is_ok_and(|r| !r.is_empty())
    }

    /// Where an item whose account rests goes on, by `agent.fallback`: the next account of the list after its own
    /// (going round) that does not rest and that the settings offer for the item's project. None when its account
    /// does not rest, is not in the list, or no other account can take it.
    pub(super) fn fallback_to(&self, task_id: i64) -> Option<(String, String, i64)> {
        let from = self.agent_id(task_id);
        let (until, _) = self.resting(&from)?;
        let order = self.agents().fallback.clone();
        let at = order.iter().position(|a| *a == from)?;
        let task = self.row("tasks", task_id).ok()?;
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .ok()?;
        let path = project["path"].as_str().unwrap_or("");
        let to = order[at + 1..]
            .iter()
            .chain(order[..at].iter())
            .find(|a| self.resting(a).is_none() && self.agent_of_kind(path, a).is_some())?;
        Some((from, to.clone(), until))
    }

    /// Before a turn: an item whose account rests moves to the account `fallback_to` named, in a new conversation
    /// in the same work. Only the item's row and its conversation change here, which the turn's start gives back as
    /// they were when no turn starts after all (`agent_back`); the move is said (`fallback_said`) once the turn is
    /// there. To an account of another kind of agent, the item's model and thinking level, which name the first
    /// program's, are left to the new program's own. Returns whether the kind changed.
    pub(super) fn fall_back(&self, task_id: i64, sid: i64, from: &str, to: &str) -> R<bool> {
        let task = self.row("tasks", task_id)?;
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let path = project["path"].as_str().unwrap_or("");
        let kind = |a: &str| self.agent_of_kind(path, a).map(|e| e.kind);
        let other_kind = kind(from) != kind(to);
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET kind = ?1, model = CASE WHEN ?3 THEN '' ELSE model END, \
                 effort = CASE WHEN ?3 THEN '' ELSE effort END WHERE id = ?2",
                params![to, task_id, other_kind],
            )?;
            // The conversation is kept by the account it was had with: the other account starts a new one.
            db::exec(
                c,
                "UPDATE sessions SET agent_session = '', agent_cost = '' WHERE id = ?1",
                params![sid],
            )
        })?;
        Ok(other_kind)
    }

    /// What the agent of an item that moved to another account is told first.
    pub(super) fn fallback_told(from: &str, to: &str) -> String {
        format!(
            "This item was moved from the account {from}, which reached its usage limit, to {to}. The conversation so far stayed with {from}: this is a new one, in the same work. Look at what is there before you go on."
        )
    }

    /// The move of an item to another account (`fall_back`), said once its turn has begun: in the record
    /// (`task.account_fallback`) and on the item.
    pub(super) fn fallback_said(
        &self,
        task_id: i64,
        sid: i64,
        (from, to, until): &(String, String, i64),
        other_kind: bool,
    ) {
        self.note(
            task_id,
            "workroom",
            "task.account_fallback",
            json!({"from": from, "to": to, "from_rests_until": until, "session": sid, "model_reset": other_kind}),
        );
        let reset = if other_kind {
            " It is another kind of agent, so the item's model and thinking level are its own defaults."
        } else {
            ""
        };
        self.emit(
            task_id,
            sid,
            "note",
            json!({"text": format!("The account {} rests until {} after its usage limit, so this item goes on as {} (agent.fallback), in a new conversation in the same work.{reset}",
                    self.account_name(from), when(*until), self.account_name(to)),
                "fallback": {"from": from, "to": to}}),
        );
    }

    /// The session's turn was cut by its account's usage limit and starts again after the reset.
    pub(super) fn waits_for_reset(&self, sid: i64) -> bool {
        self.db(|c| {
            db::rows(
                c,
                "SELECT 1 FROM resume_after_limit WHERE session_id = ?1",
                params![sid],
            )
        })
        .is_ok_and(|r| !r.is_empty())
    }

    /// A turn starts on the item: no cut turn of it starts again later.
    pub(super) fn drop_resume(&self, task_id: i64) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "DELETE FROM resume_after_limit WHERE task_id = ?1",
                params![task_id],
            )
        });
    }

    /// Before a turn starts: an account that rests refuses it, with until when.
    pub(super) fn rest_gate(&self, task_id: i64, account: &str) -> R<()> {
        let Some((until, kind)) = self.resting(account) else {
            return Ok(());
        };
        let window = if kind.is_empty() {
            String::new()
        } else {
            format!(" ({kind})")
        };
        let text = format!(
            "the account {} reached its usage limit{window} and rests until {}. Start this again after that, or give the item another account",
            self.account_name(account),
            when(until)
        );
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("Not started: {text}."), "error": true, "rest": {"account": account, "until": until}}),
        );
        Err(no(409, text))
    }

    /// A turn failed on its account's limit: the account rests, and the turn is started again once the limit has
    /// reset, unless it was such a start already (`ctx.extra.after_limit`). Returns what the item is told, and
    /// whether the turn is to start again.
    pub(super) fn rest_after(&self, ctx: &TurnCtx, account: &str, limit: &Limit) -> (String, bool) {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let now = now();
        let said = rest_until(limit, now);
        // A rest that lasts longer already is kept: the turn starts again when the account is free.
        let (until, kind) = self
            .db(|c| keep_rest(c, account, said, &limit.kind, now))
            .unwrap_or((said, limit.kind.clone()));
        // Started again once already: not again, and the request is what was asked first, never the words that
        // started it again around it.
        let again = ctx.extra.after_limit.is_none();
        if again {
            let request = &ctx.prompt;
            let (chain, hop) = self.chain_of(ctx.turn_id);
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "INSERT OR REPLACE INTO resume_after_limit (session_id, task_id, at, since, prompt, request, by, principal, chain, hop, tries, cut_turn) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, ?11)",
                    params![sid, task_id, until + AFTER_RESET_SECS, now, again_prompt(request, false), request, ctx.by,
                        ctx.principal.clone().unwrap_or_default(), chain, hop, ctx.turn_id],
                )
            });
        }
        self.note(
            task_id,
            "workroom",
            "account.rest",
            json!({"account": account, "kind": kind, "until": until, "said_until": limit.until, "session": sid,
                "starts_again": again}),
        );
        let window = if kind.is_empty() {
            String::new()
        } else {
            format!(" ({kind})")
        };
        let told = if again {
            format!(
                "The account {} reached its usage limit{window}. It rests until {}, and Workroom starts this turn again by itself then. A message you send meanwhile waits for the reset and goes after it; to go on sooner, give the item another account.",
                self.account_name(account),
                when(until)
            )
        } else {
            format!(
                "The account {} reached its usage limit{window} again, in the turn Workroom started again after it. It rests until {}, and Workroom does not start this turn a third time: send a message to go on (it waits for the reset and goes after it), or give the item another account.",
                self.account_name(account),
                when(until)
            )
        };
        (told, again)
    }

    /// The chain of messages between agents a turn is on, and how far along: (0, 0) when none.
    fn chain_of(&self, turn_id: i64) -> (i64, i64) {
        self.db(|c| {
            db::one(
                c,
                "SELECT chain, hop FROM message_turns WHERE turn_id = ?1",
                params![turn_id],
            )
        })
        .ok()
        .flatten()
        .map_or((0, 0), |r| {
            (
                r["chain"].as_i64().unwrap_or(0),
                r["hop"].as_i64().unwrap_or(0),
            )
        })
    }

    /// What goes with the start again of a turn its account's usage limit cut, made at once on another account.
    pub(super) fn after_limit_of(&self, ctx: &TurnCtx) -> composer::Extra {
        let (chain, hop) = self.chain_of(ctx.turn_id);
        composer::Extra {
            after_limit: Some(AfterLimit { chain, hop }),
            ..Default::default()
        }
    }

    /// A start again of a cut turn is on the cut turn's chain of messages, as a turn given a message is.
    pub(super) fn resume_chain(&self, turn_id: i64, chain: i64, hop: i64) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "INSERT INTO message_turns (turn_id, chain, hop) VALUES (?1, ?2, ?3) \
                 ON CONFLICT (turn_id) DO UPDATE SET chain = excluded.chain, hop = excluded.hop \
                 WHERE excluded.hop >= message_turns.hop",
                params![turn_id, chain, hop],
            )
        });
    }

    /// Start again each turn that its account's limit cut, once the limit has reset. A session a person has gone on
    /// with meanwhile (a turn started since, or one running), or whose item is finished, is left as it is, and its
    /// row goes. One whose account rests again (another turn's limit moved the reset later) waits for that reset;
    /// one whose start is refused otherwise (a budget, the consent) is tried again later, a few times. The row goes
    /// when the turn has begun (`begin_turn_with`).
    pub(super) fn resume_tick(self: &Arc<Self>, now: i64) {
        // A rest is kept for the margin after its reset too, so that what waited for it goes only then.
        let _ = self.db(|c| {
            db::exec(
                c,
                "DELETE FROM account_rest WHERE until + ?2 <= ?1",
                params![now, AFTER_RESET_SECS],
            )
        });
        let Ok(due) = self.db(|c| {
            db::rows(
                c,
                "SELECT r.session_id, r.task_id, r.prompt, r.request, r.by, r.principal, r.chain, r.hop, r.tries,
                   t.state AS task_state,
                   (SELECT COUNT(*) FROM turns u JOIN sessions s ON s.id = u.session_id
                     WHERE s.task_id = r.task_id AND u.started_ts >= r.since AND u.id > r.cut_turn) AS since
                 FROM resume_after_limit r JOIN tasks t ON t.id = r.task_id WHERE r.at <= ?1",
                params![now],
            )
        }) else {
            return;
        };
        for r in due {
            let sid = r["session_id"].as_i64().unwrap_or(0);
            let task_id = r["task_id"].as_i64().unwrap_or(0);
            let drop_row = || {
                let _ = self.db(|c| {
                    db::exec(
                        c,
                        "DELETE FROM resume_after_limit WHERE session_id = ?1",
                        params![sid],
                    )
                });
            };
            let state = r["task_state"].as_str().unwrap_or("");
            let gone_on = r["since"].as_i64().unwrap_or(0) > 0;
            if state != TaskState::Idle
                || gone_on
                || lock(&self.live)
                    .get(&sid)
                    .is_some_and(|l| lock(&l.turn).is_some())
            {
                drop_row();
                continue;
            }
            // The account rests again, until later: the turn waits for that reset, unless `agent.fallback` moves it.
            if let Some((until, _)) = self.resting(&self.agent_id(task_id)) {
                if self.fallback_to(task_id).is_none() {
                    let _ = self.db(|c| {
                        db::exec(
                            c,
                            "UPDATE resume_after_limit SET at = ?1 WHERE session_id = ?2",
                            params![until + AFTER_RESET_SECS, sid],
                        )
                    });
                    continue;
                }
            }
            let text = |k: &str| r[k].as_str().unwrap_or("").to_string();
            // A row from before the request was kept has only the prompt to send.
            let request = text("request");
            let prompt = if request.is_empty() {
                text("prompt")
            } else {
                again_prompt(&request, false)
            };
            let by = match text("by") {
                by if by.is_empty() => "workroom".to_string(),
                by => by,
            };
            let extra = composer::Extra {
                after_limit: Some(AfterLimit {
                    chain: r["chain"].as_i64().unwrap_or(0),
                    hop: r["hop"].as_i64().unwrap_or(0),
                }),
                ..Default::default()
            };
            let start = || self.begin_turn_with(sid, &prompt, &by, extra);
            let principal = text("principal");
            let started = if principal.is_empty() {
                start()
            } else {
                actions::with_principal(&principal, start)
            };
            match started {
                Ok(_) => {
                    self.emit(
                        task_id,
                        sid,
                        "note",
                        json!({"text": "The account's usage limit has reset: Workroom started the cut turn again."}),
                    );
                }
                Err(e) => {
                    let tries = r["tries"].as_i64().unwrap_or(0) + 1;
                    if tries >= MOST_TRIES {
                        drop_row();
                        self.emit(
                            task_id,
                            sid,
                            "note",
                            json!({"text": format!("The account's usage limit has reset, but the cut turn could not start again: {}. Workroom has stopped trying: send a message to go on.", e.text), "error": true}),
                        );
                    } else {
                        let _ = self.db(|c| {
                            db::exec(
                                c,
                                "UPDATE resume_after_limit SET at = ?1, tries = ?2 WHERE session_id = ?3",
                                params![now + RETRY_SECS, tries, sid],
                            )
                        });
                        // Said once: the tries after it say nothing more until the last.
                        if tries == 1 {
                            self.emit(
                                task_id,
                                sid,
                                "note",
                                json!({"text": format!("The account's usage limit has reset, but the cut turn could not start again: {}. Workroom tries again every {} minutes, {} times more, or send a message to go on.", e.text, RETRY_SECS / 60, MOST_TRIES - tries), "error": true}),
                            );
                        }
                    }
                }
            }
        }
        // Messages that waited for a reset: each item's first goes now, as after a turn, once the margin after the
        // reset has passed, as the cut turn does (an account whose rest has ended is free again for anything else).
        let waiting = self
            .db(|c| db::rows(c, "SELECT DISTINCT task_id FROM queued", params![]))
            .unwrap_or_default();
        for w in waiting {
            let task_id = w["task_id"].as_i64().unwrap_or(0);
            if self.just_reset(&self.agent_id(task_id), now) {
                continue;
            }
            self.send_queued(task_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_account_is_a_limit_and_an_allowed_one_or_overage_is_not() {
        let ev = |s: &str| serde_json::from_str::<Value>(s).unwrap();
        assert_eq!(
            limit_of(&ev(
                r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1790578200,"rateLimitType":"five_hour"}}"#
            )),
            Some(Limit {
                kind: "five_hour".into(),
                until: Some(1790578200)
            })
        );
        assert_eq!(
            limit_of(&ev(r#"{"rate_limit_info":{"status":"rejected","resetsAt":1790578200000,"rateLimitType":"seven_day"}}"#))
                .and_then(|l| l.until),
            Some(1790578200)
        );
        assert_eq!(
            limit_of(&ev(r#"{"rate_limit_info":{"status":"rejected"}}"#)),
            Some(Limit {
                kind: String::new(),
                until: None
            })
        );
        for s in [
            r#"{"rate_limit_info":{"status":"allowed","resetsAt":1790578200}}"#,
            r#"{"rate_limit_info":{"status":"allowed_warning","resetsAt":1790578200}}"#,
            r#"{"rate_limit_info":{"status":"rejected","isUsingOverage":true}}"#,
        ] {
            assert_eq!(limit_of(&ev(s)), None, "{s}");
        }
    }

    #[test]
    fn a_shorter_rest_does_not_shorten_a_longer_one() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(db::SCHEMA).unwrap();
        let week = 1_000_000 + 5 * 24 * 3600;
        assert_eq!(
            keep_rest(&c, "claude", week, "seven_day", 1_000_000).unwrap(),
            (week, "seven_day".to_string())
        );
        // A later turn's limit that gave no time asks for an hour: the five days stay, with their window.
        assert_eq!(
            keep_rest(&c, "claude", 1_000_100 + UNKNOWN_REST_SECS, "", 1_000_100).unwrap(),
            (week, "seven_day".to_string())
        );
        // A rest that lasts longer still takes its place, with its own window.
        assert_eq!(
            keep_rest(&c, "claude", week + 60, "five_hour", 1_000_200).unwrap(),
            (week + 60, "five_hour".to_string())
        );
        // Each account rests on its own.
        assert_eq!(
            keep_rest(&c, "b", 1_000_300, "", 1_000_200).unwrap(),
            (1_000_300, String::new())
        );
    }

    #[test]
    fn a_rest_is_kept_between_five_seconds_and_eight_days() {
        let now = 1_000_000;
        let at = |until| {
            rest_until(
                &Limit {
                    kind: String::new(),
                    until,
                },
                now,
            )
        };
        assert_eq!(at(Some(now + 600)), now + 600);
        assert_eq!(at(None), now + UNKNOWN_REST_SECS);
        assert_eq!(at(Some(now - 5)), now + 5);
        assert_eq!(at(Some(now + 90 * 24 * 3600)), now + MOST_REST_SECS);
    }

    #[test]
    fn the_programs_words_for_a_limit_are_known() {
        let claude = AgentKind::Claude;
        assert!(limit_in_words(
            claude,
            "You've hit your limit · resets 3pm (America/Chicago)"
        ));
        assert!(limit_in_words(
            claude,
            "Claude AI usage limit reached|1790578200"
        ));
        assert!(!limit_in_words(claude, "API Error: 500 internal"));
    }

    #[test]
    fn a_requests_rate_or_a_conversations_length_is_no_rest_of_the_account() {
        for text in [
            "API Error: 429 Rate limit reached for requests",
            "Error: context length limit reached",
            "Rate limit reached for gpt-5 in organization org-x on tokens per min",
        ] {
            assert!(!limit_in_words(AgentKind::Claude, text), "{text}");
        }
        // Only Claude Code's own words are read: another program saying them is not its account's limit.
        for kind in [
            AgentKind::Copilot,
            AgentKind::Antigravity,
            AgentKind::Hermes,
            AgentKind::Acp,
        ] {
            assert!(!limit_in_words(kind, "You've hit your limit"), "{kind:?}");
            assert!(!limit_in_words(kind, "usage limit reached"), "{kind:?}");
        }
    }
}
