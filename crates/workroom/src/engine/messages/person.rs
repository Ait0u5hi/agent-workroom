//! The person's side: an item's messages, and a held one let go or dropped.

use super::*;

impl Engine {
    // ------------------------------------------------------------------ the person's side

    /// The messages an item sent and was sent, oldest first, with how many wait and are held.
    pub fn task_messages(&self, task_id: i64) -> R<Value> {
        self.row("tasks", task_id)?;
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM (SELECT * FROM messages WHERE to_task = ?1 OR from_task = ?1 ORDER BY id DESC LIMIT 500) ORDER BY id",
                params![task_id],
            )
        })?;
        let held = rows
            .iter()
            .filter(|m| m["to_task"] == task_id && m["state"] == "held")
            .count();
        let waiting = rows
            .iter()
            .filter(|m| m["to_task"] == task_id && m["state"] == "waiting")
            .count();
        let list: Vec<Value> = rows
            .into_iter()
            .map(|mut m| {
                m["dir"] = json!(if m["to_task"] == task_id { "in" } else { "out" });
                m["needs_reply"] = json!(m["needs_reply"] == json!(1));
                m
            })
            .collect();
        Ok(json!({
            "messages": list, "held": held, "waiting": waiting,
            "reach": self.agents().messages_reach,
            "peers": self.peers(task_id).unwrap_or_default(),
        }))
    }

    /// The person lets a held message go: it is given as any message is, and its chain starts again from it.
    pub fn release_message(self: &Arc<Self>, id: i64) -> R<Value> {
        let m = self.row("messages", id)?;
        if m["state"] != "held" {
            return Err(no(
                409,
                format!(
                    "message {id} is not held: it is {}",
                    m["state"].as_str().unwrap_or("")
                ),
            ));
        }
        let to = m["to_task"].as_i64().unwrap_or(0);
        let task = self.row("tasks", to)?;
        if self.ended(&task) {
            return Err(no(
                409,
                format!("item {to} has ended; drop the message instead"),
            ));
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE messages SET state = 'waiting', chain = id, hop = 0 WHERE id = ?1 AND state = 'held'",
                params![id],
            )
        })?;
        self.rec(
            "person",
            "message.release",
            &subject(to),
            json!({"message": id, "from": m["from_task"], "to": to}),
        )
        .map_err(|e| no(500, e))?;
        for item in [to, m["from_task"].as_i64().unwrap_or(0)] {
            self.emit(
                item,
                0,
                "message_state",
                json!({"id": id, "state": "waiting", "by": "person"}),
            );
        }
        let said = self.deliver(id);
        let state = self.row("messages", id)?["state"].clone();
        Ok(json!({"id": id, "state": state, "said": said}))
    }

    /// An item that has ended (merged, discarded, or in a final step of its workflow) is given no more messages:
    /// each one that waits for it, or is held for it, is closed as dropped, with why, in the record as Workroom's,
    /// and both items' pages are told. Otherwise a sender that asked for an answer would wait for one that never
    /// comes, and the message would count against the item for good.
    pub(in crate::engine) fn messages_to_ended(&self, task_id: i64) {
        let open = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT * FROM messages WHERE to_task = ?1 AND state IN ('waiting', 'held') ORDER BY id",
                    params![task_id],
                )
            })
            .unwrap_or_default();
        if open.is_empty() || !self.row("tasks", task_id).is_ok_and(|t| self.ended(&t)) {
            return;
        }
        let why = format!("item {task_id} ended before it was given this message");
        for m in open {
            let id = m["id"].as_i64().unwrap_or(0);
            let closed = self
                .db(|c| {
                    db::exec(
                        c,
                        "UPDATE messages SET state = 'dropped', why = ?2 WHERE id = ?1 AND state IN ('waiting', 'held')",
                        params![id, why],
                    )
                })
                .unwrap_or(0);
            if closed == 0 {
                continue;
            }
            if let Err(e) = self.rec(
                "workroom",
                "message.drop",
                &subject(task_id),
                json!({"message": id, "from": m["from_task"], "to": task_id, "was": m["state"], "why": why}),
            ) {
                eprintln!("workroom: message {id} was closed but the record could not take it: {e}");
            }
            for item in [task_id, m["from_task"].as_i64().unwrap_or(0)] {
                self.emit(
                    item,
                    0,
                    "message_state",
                    json!({"id": id, "state": "dropped", "by": "workroom", "why": why}),
                );
            }
        }
    }

    /// The person drops a held or waiting message: it is kept, as dropped, and never given.
    pub fn drop_message(&self, id: i64) -> R<Value> {
        let m = self.row("messages", id)?;
        if !["held", "waiting"].contains(&m["state"].as_str().unwrap_or("")) {
            return Err(no(
                409,
                format!(
                    "message {id} cannot be dropped: it is {}",
                    m["state"].as_str().unwrap_or("")
                ),
            ));
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE messages SET state = 'dropped' WHERE id = ?1 AND state IN ('held', 'waiting')",
                params![id],
            )
        })?;
        let to = m["to_task"].as_i64().unwrap_or(0);
        self.rec(
            "person",
            "message.drop",
            &subject(to),
            json!({"message": id, "from": m["from_task"], "to": to, "was": m["state"]}),
        )
        .map_err(|e| no(500, e))?;
        for item in [to, m["from_task"].as_i64().unwrap_or(0)] {
            self.emit(
                item,
                0,
                "message_state",
                json!({"id": id, "state": "dropped", "by": "person"}),
            );
        }
        Ok(json!({"id": id, "state": "dropped"}))
    }
}
