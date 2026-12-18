//! Messages given to their recipients: a wake of an idle agent, a running turn steered, a new turn's prompt, read_messages.

use super::*;

impl Engine {
    /// Give a waiting message to its recipient where it can be given now: into a Claude Code turn that is running,
    /// or by starting the recipient's agent when it is idle and the message wakes it. Otherwise it waits. Says what
    /// happened, in words for the sender.
    pub(in crate::engine) fn deliver(self: &Arc<Self>, id: i64) -> String {
        self.deliver_answer(id, false)
    }

    /// [`Engine::deliver`], for a message that answers one its recipient waited for in a call when it was sent
    /// (`for_a_call`). That call can take it before it is given here, as soon as it is kept: then the sender is told
    /// what it is told when the call still waits, not that it was given already.
    pub(super) fn deliver_answer(self: &Arc<Self>, id: i64, for_a_call: bool) -> String {
        let Ok(m) = self.row("messages", id) else {
            return "the message is gone".into();
        };
        if for_a_call && m["state"] == "delivered" {
            return awaited_words(m["to_task"].as_i64().unwrap_or(0));
        }
        if m["state"] != "waiting" {
            return format!("the message is {}", m["state"].as_str().unwrap_or(""));
        }
        let to = m["to_task"].as_i64().unwrap_or(0);
        if self.row("tasks", to).is_err() {
            return "the item is gone".into();
        }
        if !self.receives(to) {
            return format!("item {to}'s agent takes no messages now; your message waits for an agent there that does");
        }
        if let Ok(Some(s)) = self.running_session(to) {
            let reply_to = m["reply_to"].as_i64().unwrap_or(0);
            let awaited = reply_to != 0 && lock(&self.awaiting).awaits(to, reply_to);
            let live = lock(&self.live)
                .get(&s["id"].as_i64().unwrap_or(0))
                .cloned();
            // The others that wait go into the turn as ever; an answer a call waits for is left to that call.
            let steered = live.map_or(0, |live| self.steer_messages(&live));
            if awaited {
                return awaited_words(to);
            }
            if steered > 0
                && self
                    .row("messages", id)
                    .is_ok_and(|m| m["state"] == "delivered")
            {
                return format!("given to item {to}'s agent in the turn it is working on now");
            }
            return if self.wakes(&m) {
                format!("item {to}'s agent is working; your message starts its next turn when this one ends")
            } else {
                format!("item {to}'s agent is working; it is given your message at its next turn")
            };
        }
        if !self.wakes(&m) {
            return format!("item {to}'s agent is given your message at its next turn, or when it reads its messages");
        }
        match self.wake(to) {
            Ok(()) => format!("item {to}'s agent was idle and has started on your message"),
            Err(why) => format!("{why}; your message waits for its next turn"),
        }
    }

    /// Start a turn of the recipient's agent with every message that waits for it, when one of them wakes it and
    /// nothing holds the item. The messages are taken before the turn starts, so the turn's own start does not give
    /// them twice; the turn takes them, and their chain, as it is made ([`composer::Extra::woken`]); they are put
    /// back when it does not start.
    fn wake(self: &Arc<Self>, task_id: i64) -> Result<(), String> {
        let task = self.row("tasks", task_id).map_err(|e| e.text)?;
        if task["state"] == TaskState::New {
            return Err(format!("item {task_id} has not been started"));
        }
        if self.ended(&task) {
            return Err(format!("item {task_id} has ended"));
        }
        if !actions::Flow::of(&task).waiting_for_person().is_empty() {
            return Err(format!("item {task_id} waits for the person"));
        }
        if self.not_while_flowing(task_id).is_err() {
            return Err(format!("item {task_id}'s workflow is acting on it"));
        }
        if !self.receives(task_id) {
            return Err(format!("item {task_id}'s agent takes no messages now"));
        }
        let waiting = self.waiting_for(task_id);
        if !waiting.iter().any(|m| self.wakes(m)) {
            return Err("nothing that wakes it waits".into());
        }
        let ids: Vec<i64> = waiting.iter().filter_map(|m| m["id"].as_i64()).collect();
        let mut taken = Vec::new();
        for id in &ids {
            let n = self
                .db(|c| {
                    db::exec(
                        c,
                        "UPDATE messages SET state = 'delivered', delivered_ts = ?1 WHERE id = ?2 AND state = 'waiting'",
                        params![now(), id],
                    )
                })
                .unwrap_or(0);
            if n == 1 {
                taken.push(*id);
            }
        }
        let given: Vec<&Value> = waiting
            .iter()
            .filter(|m| taken.contains(&m["id"].as_i64().unwrap_or(0)))
            .collect();
        if given.is_empty() {
            return Err("its messages were given meanwhile".into());
        }
        // The turn takes the messages' chain on as it is made, before it can run: a message its agent sends at once
        // must find it, or it would start a new chain and the hop limit would never hold.
        let extra = composer::Extra {
            messages: self.told_all(&given),
            woken: given.iter().map(|m| (*m).clone()).collect(),
            ..Default::default()
        };
        let first = given[0]["id"].as_i64().unwrap_or(0);
        let senders: Vec<String> = given
            .iter()
            .map(|m| {
                format!(
                    "{} (item {})",
                    m["from_name"].as_str().unwrap_or(""),
                    m["from_task"]
                )
            })
            .collect();
        let text = format!(
            "Started by {} from {}.",
            if given.len() == 1 {
                format!("message {first}")
            } else {
                format!("{} messages", given.len())
            },
            senders.join(", ")
        );
        let started = self.author_session(task_id).and_then(|s| {
            actions::with_principal(&format!("message:{first}"), || {
                self.begin_turn_with(s["id"].as_i64().unwrap_or(0), &text, "workroom", extra)
            })
        });
        match started {
            Ok(_) => Ok(()),
            Err(e) => {
                for id in &taken {
                    let _ = self.db(|c| untaken_back(c, *id));
                }
                Err(format!(
                    "item {task_id}'s agent could not be started: {}",
                    e.text
                ))
            }
        }
    }

    /// The messages that wait for an item, oldest first.
    fn waiting_for(&self, task_id: i64) -> Vec<Value> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM messages WHERE to_task = ?1 AND state = 'waiting' ORDER BY id",
                params![task_id],
            )
        })
        .unwrap_or_default()
    }

    /// Several messages as one text for an agent.
    pub(super) fn told_all(&self, messages: &[&Value]) -> String {
        messages
            .iter()
            .map(|m| {
                let title = self
                    .row("tasks", m["from_task"].as_i64().unwrap_or(0))
                    .map(|t| t["title"].as_str().unwrap_or("").to_string())
                    .unwrap_or_default();
                told(m, &title)
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Messages were given to a turn: they are marked so, in the record, and the turn takes their chain on.
    pub(super) fn given(&self, task_id: i64, turn_id: i64, messages: &[&Value], how: &str) {
        self.taken_by_turn(turn_id, messages);
        for m in messages {
            self.told_given(task_id, turn_id, m, how);
        }
    }

    /// Messages are the turn's: marked given to it, and the turn takes their chain on (the furthest hop). Nothing is
    /// said of it yet.
    fn taken_by_turn(&self, turn_id: i64, messages: &[&Value]) {
        for m in messages {
            let id = m["id"].as_i64().unwrap_or(0);
            let (chain, hop) = (
                m["chain"].as_i64().unwrap_or(0),
                m["hop"].as_i64().unwrap_or(0),
            );
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE messages SET state = 'delivered', delivered_turn = ?1, delivered_ts = ?2 WHERE id = ?3",
                    params![turn_id, now(), id],
                )?;
                db::exec(
                    c,
                    "INSERT INTO message_turns (turn_id, chain, hop) VALUES (?1, ?2, ?3) \
                     ON CONFLICT (turn_id) DO UPDATE SET chain = excluded.chain, hop = excluded.hop \
                     WHERE excluded.hop >= message_turns.hop",
                    params![turn_id, chain, hop],
                )
            });
        }
    }

    /// A message given to a turn, in the record and on both items' pages.
    fn told_given(&self, task_id: i64, turn_id: i64, m: &Value, how: &str) {
        let id = m["id"].as_i64().unwrap_or(0);
        self.note(
            task_id,
            "workroom",
            "message.deliver",
            json!({"message": id, "turn": turn_id, "how": how}),
        );
        let state = json!({"id": id, "state": "delivered", "how": how});
        self.emit(task_id, 0, "message_state", state.clone());
        let from = m["from_task"].as_i64().unwrap_or(0);
        self.emit(from, 0, "message_state", state);
    }

    /// The messages a turn that is being made is given: those a wake took for it ([`composer::Extra::woken`]), then
    /// those that wait for the item, told before what started the turn. They are the turn's, chain and hop included,
    /// before it can run. That they were given is said by [`Engine::messages_told`] once the turn has started; if it
    /// does not start, [`Engine::messages_back`] puts them back to wait.
    pub(in crate::engine) fn messages_for_turn(
        &self,
        task_id: i64,
        turn_id: i64,
        extra: &mut composer::Extra,
    ) -> Vec<(Value, &'static str)> {
        let mut handed: Vec<(Value, &'static str)> = std::mem::take(&mut extra.woken)
            .into_iter()
            .map(|m| (m, "wake"))
            .collect();
        if let Some((told, waiting)) = self.messages_at_turn_start(task_id) {
            extra.messages = if extra.messages.is_empty() {
                told
            } else {
                format!("{}\n\n{told}", extra.messages)
            };
            handed.extend(waiting.into_iter().map(|m| (m, "turn_start")));
        }
        let all: Vec<&Value> = handed.iter().map(|(m, _)| m).collect();
        self.taken_by_turn(turn_id, &all);
        handed
    }

    /// The turn [`Engine::messages_for_turn`] gave messages to has started: each giving is in the record.
    pub(in crate::engine) fn messages_told(
        &self,
        task_id: i64,
        turn_id: i64,
        handed: &[(Value, &'static str)],
    ) {
        for (m, how) in handed {
            self.told_given(task_id, turn_id, m, how);
        }
    }

    /// The turn [`Engine::messages_for_turn`] gave messages to did not start: they wait again, for the next turn,
    /// and the turn's chain is gone with it. Nothing was said of them.
    pub(in crate::engine) fn messages_back(&self, turn_id: i64, handed: &[(Value, &'static str)]) {
        for (m, _) in handed {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE messages SET state = 'waiting', delivered_turn = 0, delivered_ts = 0 \
                     WHERE id = ?1 AND state = 'delivered' AND delivered_turn = ?2",
                    params![m["id"].as_i64().unwrap_or(0), turn_id],
                )
            });
        }
        if !handed.is_empty() {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "DELETE FROM message_turns WHERE turn_id = ?1",
                    params![turn_id],
                )
            });
        }
    }

    /// Give the messages that wait for a running Claude Code turn to it, as a person's message is given: it reads
    /// them in once its tool calls end. Returns how many went in.
    pub(in crate::engine) fn steer_messages(&self, live: &Live) -> usize {
        let Some(ctx) = lock(&live.steerable).clone() else {
            return 0;
        };
        if !self.receives(ctx.task_id) {
            return 0;
        }
        // An answer a call of this turn waits for goes to that call, not into the turn.
        let waiting: Vec<Value> = {
            let awaiting = lock(&self.awaiting);
            self.waiting_for(ctx.task_id)
                .into_iter()
                .filter(|m| !awaiting.awaits(ctx.task_id, m["reply_to"].as_i64().unwrap_or(0)))
                .collect()
        };
        let mut given = Vec::new();
        for m in &waiting {
            let id = m["id"].as_i64().unwrap_or(0);
            let taken = self
                .db(|c| {
                    db::exec(
                        c,
                        "UPDATE messages SET state = 'delivered', delivered_ts = ?1 WHERE id = ?2 AND state = 'waiting'",
                        params![now(), id],
                    )
                })
                .unwrap_or(0);
            if taken == 1 {
                given.push(m);
            }
        }
        if given.is_empty() {
            return 0;
        }
        let text = self.told_all(&given);
        let message = json!({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": text}]},
            "parent_tool_use_id": null});
        if let Err(why) = self.send(live, &ctx, &message) {
            // The turn is ending: the messages wait for the next one.
            for m in &given {
                let _ = self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE messages SET state = 'waiting', delivered_ts = 0 WHERE id = ?1",
                        params![m["id"].as_i64().unwrap_or(0)],
                    )
                });
            }
            eprintln!("workroom: a message could not go into the running turn: {why}");
            return 0;
        }
        self.given(ctx.task_id, ctx.turn_id, &given, "steer");
        given.len()
    }

    /// At the start of any turn: the messages that wait for the item are taken, to be told to its agent before
    /// what started the turn. Gives the text to put first and the messages, when there are any.
    fn messages_at_turn_start(&self, task_id: i64) -> Option<(String, Vec<Value>)> {
        if !self.receives(task_id) {
            return None;
        }
        let waiting = self.waiting_for(task_id);
        let mut given = Vec::new();
        for m in &waiting {
            let taken = self
                .db(|c| {
                    db::exec(
                        c,
                        "UPDATE messages SET state = 'delivered', delivered_ts = ?1 WHERE id = ?2 AND state = 'waiting'",
                        params![now(), m["id"].as_i64().unwrap_or(0)],
                    )
                })
                .unwrap_or(0);
            if taken == 1 {
                given.push(m);
            }
        }
        if given.is_empty() {
            return None;
        }
        let text = format!(
            "Other agents sent you messages while you were not working:\n\n{}",
            self.told_all(&given)
        );
        Some((text, given.into_iter().cloned().collect()))
    }

    /// `read_messages`: every message that waits for the caller's item, given now.
    pub(super) fn read_messages(&self, caller: &Caller) -> R<String> {
        if !self.receives(caller.task_id) {
            return Ok(
                "No agent messages yours (its file says messages: send); none are given to it."
                    .into(),
            );
        }
        let waiting = self.waiting_for(caller.task_id);
        let mut given = Vec::new();
        for m in &waiting {
            let taken = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE messages SET state = 'delivered', delivered_ts = ?1 WHERE id = ?2 AND state = 'waiting'",
                    params![now(), m["id"].as_i64().unwrap_or(0)],
                )
            })?;
            if taken == 1 {
                given.push(m);
            }
        }
        if given.is_empty() {
            return Ok("No messages wait for you.".into());
        }
        self.given(caller.task_id, caller.turn_id, &given, "read");
        Ok(self.told_all(&given))
    }

    /// After a turn has ended on an item: a message that waits and wakes it starts its next turn, when nothing else
    /// started one.
    pub(in crate::engine) fn messages_after_turn(self: &Arc<Self>, task_id: i64) {
        if !self.receives(task_id) || !matches!(self.running_session(task_id), Ok(None)) {
            return;
        }
        let waiting = self.waiting_for(task_id);
        if waiting.iter().any(|m| self.wakes(m)) {
            if let Err(why) = self.wake(task_id) {
                eprintln!("workroom: messages for item {task_id} wait: {why}");
            }
        }
    }
}
