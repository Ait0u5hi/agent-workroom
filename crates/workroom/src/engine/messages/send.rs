//! send_message: a message checked, held or written, and a call that waits for its answer.

use super::*;

impl Engine {
    /// `send_message`: check it, keep it, record it, and give it to the recipient where it can be given.
    /// Gives what to say, and the answer a waiting call took, which is given once the program has it.
    pub(super) fn send_message(
        self: &Arc<Self>,
        caller: &Caller,
        args: &Value,
    ) -> R<(String, Option<Value>)> {
        let to = args["to"]
            .as_i64()
            .ok_or_else(|| no(400, "to: the item's number, from list_peers"))?;
        // A token in it goes no further: not to the database, the record or the other agent. A message comes over
        // the MCP call, not the agent's output, which is where its program's words are taken out of.
        let text = agent::guards::redact(args["text"].as_str().unwrap_or("").trim()).into_owned();
        if text.is_empty() {
            return Err(no(400, "the message has no text"));
        }
        if text.chars().count() > MAX_CHARS {
            return Err(no(
                400,
                format!("a message is at most {MAX_CHARS} characters; say it in fewer"),
            ));
        }
        let needs_reply = args["needs_reply"].as_bool().unwrap_or(false);
        let reply_to = args["reply_to"].as_i64().unwrap_or(0);
        let (may_send, may_receive) = self.may(caller.task_id);
        if !may_send {
            return Err(no(
                403,
                "your agent does not send messages to other agents (its file says messages: receive)",
            ));
        }
        if needs_reply && !may_receive {
            return Err(no(
                400,
                "no agent messages yours (its file says messages: send), so it cannot ask for an answer; say it as a note",
            ));
        }
        let wait = match &args["wait_seconds"] {
            Value::Null => 0,
            v => v
                .as_i64()
                .filter(|w| (0..=self.wait_most(caller.task_id)).contains(w))
                .ok_or_else(|| {
                    no(
                        400,
                        format!(
                            "wait_seconds is a whole number from 0 to {}",
                            self.wait_most(caller.task_id)
                        ),
                    )
                })?,
        };
        if wait > 0 && !needs_reply {
            return Err(no(
                400,
                "wait_seconds goes with needs_reply: a note has no answer to wait for",
            ));
        }
        if to == caller.task_id {
            return Err(no(400, "that is your own item"));
        }
        if !self.peers(caller.task_id)?.iter().any(|p| p["item"] == to) {
            return Err(no(
                404,
                format!("item {to} is not one you can message: list_peers shows the ones you can"),
            ));
        }
        // Its agent sends nothing (its file says `receive`): it would be started on a question it cannot answer.
        if needs_reply && !self.may(to).0 {
            return Err(no(
                400,
                format!("item {to}'s agent does not send messages (its file says messages: receive), so it cannot answer; send it as a note, without needs_reply"),
            ));
        }
        if reply_to != 0 {
            let answered = self.db(|c| {
                db::one(
                    c,
                    "SELECT id FROM messages WHERE id = ?1 AND to_task = ?2 AND from_task = ?3",
                    params![reply_to, caller.task_id, to],
                )
            })?;
            if answered.is_none() {
                return Err(no(
                    400,
                    format!("message {reply_to} is not one item {to} sent to you"),
                ));
            }
        }
        // The chain this turn is on, when it was given a message, and how far along.
        let (chain, hop) = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT chain, hop FROM message_turns WHERE turn_id = ?1",
                    params![caller.turn_id],
                )
            })?
            .map_or((0, 0), |r| {
                (
                    r["chain"].as_i64().unwrap_or(0),
                    r["hop"].as_i64().unwrap_or(0) + 1,
                )
            });
        let since = now() - PAIR_WINDOW;
        let counts = self.db(|c| {
            let n = |sql: &str, p: &[&dyn rusqlite::ToSql]| -> Result<i64, String> {
                Ok(db::one(c, sql, p)?
                    .and_then(|r| r["n"].as_i64())
                    .unwrap_or(0))
            };
            Ok((
                n(
                    "SELECT COUNT(*) AS n FROM messages WHERE from_turn = ?1",
                    &[&caller.turn_id],
                )?,
                n(
                    "SELECT COUNT(*) AS n FROM messages WHERE from_task = ?1 AND to_task = ?2 AND created_ts >= ?3 AND state != 'dropped'",
                    &[&caller.task_id, &to, &since],
                )?,
                n(
                    "SELECT COUNT(*) AS n FROM messages WHERE to_task = ?1 AND state IN ('waiting', 'held')",
                    &[&to],
                )?,
                n(
                    "SELECT COUNT(*) AS n FROM messages WHERE from_task = ?1 AND to_task = ?2 AND text = ?3 AND (chain = ?4 AND ?4 != 0 OR from_turn = ?5)",
                    &[&caller.task_id, &to, &text, &chain, &caller.turn_id],
                )?,
            ))
        })?;
        let (this_turn, pair, unread, same) = counts;
        if this_turn >= MAX_PER_TURN {
            return Err(no(
                429,
                format!("this turn has sent {MAX_PER_TURN} messages, the most one turn sends; say the rest in your reply"),
            ));
        }
        if same > 0 {
            return Err(no(409, format!("you sent item {to} this text already")));
        }
        if unread >= MAX_UNREAD {
            return Err(no(
                429,
                format!("item {to} has {MAX_UNREAD} messages waiting already"),
            ));
        }
        // Why it is held, twice: in the sending agent's words (its answer), and in the person's, which the message
        // keeps and the page and the bell show.
        let (told, held_why) =
            match held_words(hop >= MAX_HOPS, pair >= PAIR_LIMIT, caller.task_id, to) {
                Some((agent, person)) => (Some(agent), Some(person)),
                None => (None, None),
            };
        let state = if held_why.is_some() {
            "held"
        } else {
            "waiting"
        };
        // Whether the recipient waits in a call for this answer, asked before the answer is kept: once it is, the
        // call can take it, and stop waiting, at once.
        let for_a_call = reply_to != 0 && lock(&self.awaiting).awaits(to, reply_to);
        let row = json!({"from_task": caller.task_id, "from_turn": caller.turn_id, "from_actor": caller.actor,
            "from_name": caller.name, "to_task": to, "text": text, "needs_reply": needs_reply as i64,
            "reply_to": reply_to, "chain": chain, "hop": hop, "state": state,
            "why": held_why.clone().unwrap_or_default()});
        let (id, ended_since) = self.db(|c| write_message(c, &row))?;
        let chain = if chain == 0 { id } else { chain };
        self.rec(
            &caller.actor,
            "message.send",
            &subject(caller.task_id),
            json!({
                "message": id, "from": {"item": caller.task_id, "turn": caller.turn_id, "name": caller.name},
                "to": {"item": to}, "needs_reply": needs_reply, "reply_to": reply_to, "chain": chain, "hop": hop,
                "state": state, "why": held_why.clone().unwrap_or_default(),
                "text": text, "sha256": ledger::hex::sha256_hex(&text),
            }),
        )
        .map_err(|e| {
            let _ = self.db(|c| db::exec(c, "DELETE FROM messages WHERE id = ?1", params![id]));
            no(500, format!("the message was not sent: the record could not take it ({e})"))
        })?;
        let shown = json!({"id": id, "from": caller.task_id, "from_name": caller.name, "to": to, "text": clip(&text, 4000),
            "needs_reply": needs_reply, "reply_to": reply_to, "state": state, "why": held_why.clone().unwrap_or_default()});
        let mut out_event = shown.clone();
        out_event["dir"] = json!("out");
        self.emit(caller.task_id, 0, "message", out_event);
        let mut in_event = shown;
        in_event["dir"] = json!("in");
        self.emit(to, 0, "message", in_event);
        // The recipient ended after it was found among the peers, before the message was written: its messages were
        // closed as it ended, before this one was there. It is closed now, as they were, so that it does not wait for
        // good and the sender hears it.
        if ended_since {
            self.messages_to_ended(to);
            let state = self
                .row("messages", id)
                .map(|m| m["state"].clone())
                .unwrap_or(json!(state));
            return Ok((
                json!({"id": id, "state": state,
                    "said": format!("item {to} ended before it was given your message")})
                .to_string(),
                None,
            ));
        }
        if let Some(why) = held_why {
            let to_title = self.task(to).ok().map(|t| t.title).unwrap_or_default();
            self.notice(notices::Notice {
                key: format!("held-{id}"),
                kind: "held",
                task_id: to,
                room_id: 0,
                title: format!(
                    "A message from {} to “{to_title}” is held for you",
                    caller.name
                ),
                body: why,
            });
            return Ok((
                json!({"id": id, "state": "held", "said": told.unwrap_or_default()}).to_string(),
                None,
            ));
        }
        let said = self.deliver_answer(id, for_a_call);
        let state = self
            .row("messages", id)
            .map(|m| m["state"].clone())
            .unwrap_or(json!(state));
        if wait > 0 {
            let (answer, why) = self.wait_for_reply(caller, id, to, wait);
            let told = answer.as_ref().map(|m| self.told_all(&[m]));
            return Ok((
                json!({"id": id, "state": state, "said": said, "waited": why, "reply": told})
                    .to_string(),
                answer,
            ));
        }
        Ok((
            json!({"id": id, "state": state, "said": said}).to_string(),
            None,
        ))
    }

    /// `send_message` with `wait_seconds`: wait for the recipient's answer to message `id`, and give it to the caller
    /// as the call's result. Comes back sooner when the recipient waits for the person, has ended, or ended its turn
    /// with the message given and no answer, or when the recipient itself waits for an answer from the caller (each
    /// would otherwise wait for the other). Gives the answer, as the agent is told a message, and what ended the
    /// wait, in words. The answer is taken for the call, not yet given: it is given once the program has it
    /// ([`Engine::reply_sent`]).
    fn wait_for_reply(
        &self,
        caller: &Caller,
        id: i64,
        to: i64,
        wait: i64,
    ) -> (Option<Value>, String) {
        // The recipient waits for the caller, itself or through others: none may wait for another for good.
        let begun = lock(&self.awaiting).begin(caller.task_id, id, to);
        if let Err(ring) = begun {
            return (None, not_waited(to, &ring));
        }
        let watch = self.reply_watch(caller, id, to);
        let out = wait_loop(&watch, Duration::from_secs(wait as u64), &PACE);
        lock(&self.awaiting).end(caller.task_id, id);
        // An answer that came as the wait ended is not lost: it waits for the caller's next step or turn.
        if out.0.is_none() {
            if let Some(live) = self
                .running_session(caller.task_id)
                .ok()
                .flatten()
                .and_then(|s| {
                    lock(&self.live)
                        .get(&s["id"].as_i64().unwrap_or(0))
                        .cloned()
                })
            {
                self.steer_messages(&live);
            }
        }
        out
    }

    /// One waiting call's look at the database, for [`wait_loop`].
    fn reply_watch<'a>(&'a self, caller: &'a Caller, id: i64, to: i64) -> ReplyWatch<'a> {
        ReplyWatch {
            engine: self,
            caller,
            id,
            to,
        }
    }

    /// Does this message start an idle recipient? One that asks for an answer, or answers one the recipient sent
    /// that asked.
    pub(super) fn wakes(&self, m: &Value) -> bool {
        // The answer to a request its item waits for (`requests.rs`) is what it waited for, as an answer is.
        if m["needs_reply"] == json!(1) || m["from_actor"] == "request:wait" {
            return true;
        }
        let reply_to = m["reply_to"].as_i64().unwrap_or(0);
        reply_to != 0
            && self.row("messages", reply_to).is_ok_and(|asked| {
                asked["needs_reply"] == json!(1)
                    && asked["from_task"] == m["to_task"]
                    && asked["to_task"] == m["from_task"]
            })
    }
}
