//! How a call that waits for its answer looks for it: its pace, how the recipient stands, and the loop.

use super::*;

/// How a waiting call looks for its answer: how often, and how long the recipient may be idle, with the question not
/// yet given to a turn of its, before the call stops waiting (the turn a question starts begins a moment after the
/// recipient's last one ends).
pub(super) struct Pace {
    pub(super) step: Duration,
    pub(super) grace: Duration,
}

pub(super) const PACE: Pace = Pace {
    step: Duration::from_millis(WAIT_STEP_MS),
    grace: Duration::from_secs(3),
};

/// How the recipient of a waiting call's question stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Recipient {
    /// A turn of its runs: the answer may still come.
    Working,
    /// No turn of its runs, and none has had the question: one may start on it. What to say when the call stops
    /// waiting for that.
    Idle(String),
    /// No answer will come while the call waits, for this reason.
    Done(String),
}

/// What a waiting call looks at, each step ([`wait_loop`]).
pub(super) trait Watch {
    /// Why the call can take no answer any more: the caller's turn has ended, or its program gave up on the call.
    fn caller_gone(&self) -> Option<String>;
    /// The answer, taken for the call, when it has come. An error is a look that could not be made this time.
    fn take_answer(&self) -> Result<Option<Value>, String>;
    /// How the recipient stands.
    fn recipient(&self) -> Recipient;
}

/// Wait up to `wait` for the answer, looking every `pace.step`. Gives the answer, when it came, and what ended the
/// wait, in words. A recipient that has been idle for `pace.grace` with the question not given to it is waited for no
/// longer; the time counts from the first look that found it idle, not from the start of the wait, so a recipient
/// that has just ended a turn, before the turn the question starts, is not given up on at once. A look the database
/// refuses is a look that found nothing: the call waits a step, and still ends when its time is up. Once the caller is
/// gone (its turn ended, or its program gave up on the call) no answer is taken: it waits for the caller as any
/// message does.
pub(super) fn wait_loop(
    watch: &impl Watch,
    wait: Duration,
    pace: &Pace,
) -> (Option<Value>, String) {
    let started = std::time::Instant::now();
    let until = started + wait;
    let mut idle_since: Option<std::time::Instant> = None;
    let mut failed = false;
    loop {
        // Nobody to give it to: the answer is left to wait, for the caller's turn or its next.
        if let Some(why) = watch.caller_gone() {
            return (None, why);
        }
        match watch.take_answer() {
            Ok(Some(m)) => {
                let secs = started.elapsed().as_secs();
                return (Some(m), format!("answered after {secs} s"));
            }
            Ok(None) => {}
            Err(e) => {
                if !failed {
                    eprintln!("workroom: a waiting call could not look for its answer: {e}");
                    failed = true;
                }
            }
        }
        match watch.recipient() {
            Recipient::Done(why) => return (None, why),
            Recipient::Working => idle_since = None,
            Recipient::Idle(why) => {
                let since = *idle_since.get_or_insert_with(std::time::Instant::now);
                if since.elapsed() >= pace.grace {
                    return (None, why);
                }
            }
        }
        if std::time::Instant::now() >= until {
            return (
                None,
                format!(
                    "no answer within {} s; it comes to you later, as a message",
                    wait.as_secs()
                ),
            );
        }
        std::thread::sleep(pace.step);
    }
}

/// A waiting call's [`Watch`] on the database: the caller, its question `id`, and the item `to` it asked.
pub(super) struct ReplyWatch<'a> {
    pub(super) engine: &'a Engine,
    pub(super) caller: &'a Caller,
    pub(super) id: i64,
    pub(super) to: i64,
}

impl Watch for ReplyWatch<'_> {
    fn caller_gone(&self) -> Option<String> {
        if !self.caller.call.waits() {
            return Some("stopped waiting: the call was given up; the answer comes to you later, as a message".into());
        }
        let ended = self
            .engine
            .row("turns", self.caller.turn_id)
            .is_ok_and(|t| t["state"] != "running");
        ended.then(|| {
            "stopped waiting: your turn has ended; the answer comes to you later, as a message"
                .into()
        })
    }

    fn take_answer(&self) -> Result<Option<Value>, String> {
        let (e, caller, to, id) = (self.engine, self.caller, self.to, self.id);
        loop {
            let found = e
                .db(|c| {
                    db::one(
                        c,
                        "SELECT * FROM messages WHERE to_task = ?1 AND from_task = ?2 AND reply_to = ?3 AND state = 'waiting' ORDER BY id LIMIT 1",
                        params![caller.task_id, to, id],
                    )
                })
                .map_err(|e| e.text)?;
            let Some(m) = found else {
                return Ok(None);
            };
            let taken = e
                .db(|c| {
                    db::exec(
                        c,
                        "UPDATE messages SET state = 'delivered', delivered_ts = ?1 WHERE id = ?2 AND state = 'waiting'",
                        params![now(), m["id"].as_i64().unwrap_or(0)],
                    )
                })
                .map_err(|e| e.text)?;
            if taken == 1 {
                return Ok(Some(m));
            }
            // Another giving took it first: it is no longer there to find, so look again.
        }
    }

    fn recipient(&self) -> Recipient {
        let (e, to) = (self.engine, self.to);
        if let Some(why) = e.waits_for_person(to) {
            return Recipient::Done(format!("stopped waiting: item {to}'s agent {why}; the answer comes to you later, as a message"));
        }
        let task = e.row("tasks", to).unwrap_or_default();
        if e.ended(&task) {
            return Recipient::Done(format!("stopped waiting: item {to} has ended"));
        }
        if !e.receives(to) {
            return Recipient::Done(format!("stopped waiting: item {to}'s agent takes no messages now; your message waits for an agent there that does"));
        }
        if matches!(e.running_session(to), Ok(Some(_))) {
            return Recipient::Working;
        }
        // The question was given to a turn of the recipient's, and that turn has ended: it did not answer. Taken for
        // a turn that has not begun yet (a wake marks it before the turn is made) is not yet given.
        let given_to = e
            .row("messages", self.id)
            .ok()
            .filter(|m| m["state"] == "delivered")
            .and_then(|m| m["delivered_turn"].as_i64())
            .filter(|t| *t != 0);
        if let Some(turn) = given_to {
            if e.row("turns", turn).is_ok_and(|t| t["state"] != "running") {
                return Recipient::Done(format!(
                    "stopped waiting: item {to}'s agent ended its turn without answering"
                ));
            }
        }
        Recipient::Idle(format!("stopped waiting: item {to}'s agent did not start on your message; it is given it at its next turn"))
    }
}
