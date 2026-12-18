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
//!   schedules), on the same account and in the same conversation, once. Until then nothing that follows a turn
//!   runs for the cut one: no check, no workflow outcome, no queued or waiting message. A person who starts a turn
//!   on the item meanwhile (on another account), or finishes it, takes that over.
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

    /// Before a turn: an item whose account rests moves to the account `fallback_to` names, in a new conversation
    /// in the same work, and the record says so (`task.account_fallback`). Returns what its agent is told first.
    pub(super) fn fall_back(&self, task_id: i64, sid: i64) -> R<Option<String>> {
        let Some((from, to, until)) = self.fallback_to(task_id) else {
            return Ok(None);
        };
        self.rec(
            "workroom",
            "task.account_fallback",
            &subject(task_id),
            json!({"from": from, "to": to, "from_rests_until": until, "session": sid}),
        )
        .map_err(|e| no(500, format!("the move to another account could not be written to the record ({e}), so it was not made")))?;
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET kind = ?1 WHERE id = ?2",
                params![to, task_id],
            )?;
            // The conversation is kept by the account it was had with: the other account starts a new one.
            db::exec(
                c,
                "UPDATE sessions SET agent_session = '', agent_cost = '' WHERE id = ?1",
                params![sid],
            )
        })?;
        self.emit(
            task_id,
            sid,
            "note",
            json!({"text": format!("The account {} rests until {} after its usage limit, so this item goes on as {} (agent.fallback), in a new conversation in the same work.",
                    self.account_name(&from), when(until), self.account_name(&to)),
                "fallback": {"from": from, "to": to}}),
        );
        Ok(Some(format!(
            "This item was moved from the account {from}, which reached its usage limit, to {to}. The conversation so far stayed with {from}: this is a new one, in the same work. Look at what is there before you go on."
        )))
    }

    /// Whether a session's last turn was cut by its account's usage limit and waits to start again.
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
    /// reset. Returns what the item is told.
    pub(super) fn rest_after(
        &self,
        task_id: i64,
        sid: i64,
        account: &str,
        limit: &Limit,
        prompt: &str,
    ) -> String {
        let now = now();
        let said = rest_until(limit, now);
        let again = format!(
            "Your last turn was cut off because the account reached its usage limit. It has reset now. Nothing is lost: go on from where you were. The request was:\n\n{prompt}"
        );
        // A rest that lasts longer already is kept: the turn starts again when the account is free.
        let (until, kind) = self
            .db(|c| keep_rest(c, account, said, &limit.kind, now))
            .unwrap_or((said, limit.kind.clone()));
        let _ = self.db(|c| {
            db::exec(
                c,
                "INSERT OR REPLACE INTO resume_after_limit (session_id, task_id, at, since, prompt) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![sid, task_id, until + AFTER_RESET_SECS, now, again],
            )
        });
        self.note(
            task_id,
            "workroom",
            "account.rest",
            json!({"account": account, "kind": kind, "until": until, "said_until": limit.until, "session": sid}),
        );
        format!(
            "The account {} reached its usage limit{}. It rests until {}, and Workroom starts this turn again by itself then. Send a message to take it over sooner.",
            self.account_name(account),
            if kind.is_empty() { String::new() } else { format!(" ({kind})") },
            when(until)
        )
    }

    /// Start again each turn that its account's limit cut, once the limit has reset. A session a person has gone on
    /// with meanwhile (a turn started since, or one running), or whose item is finished, is left as it is.
    pub(super) fn resume_tick(self: &Arc<Self>, now: i64) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "DELETE FROM account_rest WHERE until <= ?1",
                params![now],
            )
        });
        let Ok(due) = self.db(|c| {
            db::rows(
                c,
                "SELECT r.session_id, r.task_id, r.prompt, t.state AS task_state,
                   (SELECT COUNT(*) FROM turns u JOIN sessions s ON s.id = u.session_id
                     WHERE s.task_id = r.task_id AND u.started_ts >= r.since) AS since
                 FROM resume_after_limit r JOIN tasks t ON t.id = r.task_id WHERE r.at <= ?1",
                params![now],
            )
        }) else {
            return;
        };
        for r in due {
            let sid = r["session_id"].as_i64().unwrap_or(0);
            let task_id = r["task_id"].as_i64().unwrap_or(0);
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "DELETE FROM resume_after_limit WHERE session_id = ?1",
                    params![sid],
                )
            });
            let state = r["task_state"].as_str().unwrap_or("");
            let gone_on = r["since"].as_i64().unwrap_or(0) > 0;
            if state != TaskState::Idle
                || gone_on
                || lock(&self.live)
                    .get(&sid)
                    .is_some_and(|l| lock(&l.turn).is_some())
            {
                continue;
            }
            let _ = match self.begin_turn(sid, r["prompt"].as_str().unwrap_or(""), "workroom") {
                Ok(_) => self.emit(
                    task_id,
                    sid,
                    "note",
                    json!({"text": "The account's usage limit has reset: Workroom started the cut turn again."}),
                ),
                Err(e) => self.emit(
                    task_id,
                    sid,
                    "note",
                    json!({"text": format!("The account's usage limit has reset, but the cut turn could not start again: {}", e.text), "error": true}),
                ),
            };
        }
        // Messages that waited for a reset: each item's first goes now, as after a turn.
        let waiting = self
            .db(|c| db::rows(c, "SELECT DISTINCT task_id FROM queued", params![]))
            .unwrap_or_default();
        for w in waiting {
            self.send_queued(w["task_id"].as_i64().unwrap_or(0));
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
