//! Messages waiting in a task's queue while a turn runs or its account rests.

use super::*;

/// At most this many messages wait in a task.
pub(super) const MAX_QUEUED: usize = 20;
/// The words of one waiting message, as a changed one may hold.
const MAX_QUEUED_TEXT: usize = 200_000;

impl Engine {
    /// The messages that wait in a task, oldest first, without their attachments' contents.
    pub(in crate::engine) fn queued(&self, task_id: i64) -> R<Vec<Value>> {
        self.db(|c| queued_in(c, task_id))
    }

    /// Send a waiting message now: the running turn is stopped, and the message goes when it has ended.
    pub fn queued_now(self: &Arc<Self>, task_id: i64, id: i64) -> R<Value> {
        let n = self.db(|c| {
            c.execute(
                "UPDATE queued SET now = 1 WHERE id = ?1 AND task_id = ?2",
                params![id, task_id],
            )
            .map_err(|e| e.to_string())
        })?;
        if n == 0 {
            return Err(no(404, "that message is not waiting any more"));
        }
        if let Some(s) = self.running_session(task_id)? {
            // Claude Code takes it into the running turn without stopping it; any other agent is stopped first.
            let live = lock(&self.live)
                .get(&s["id"].as_i64().unwrap_or(0))
                .cloned();
            if live.is_none_or(|live| self.steer(&live, Some(id)) == 0) {
                self.stop(task_id)?;
            }
        } else {
            self.send_queued(task_id);
        }
        self.emit(
            task_id,
            0,
            "queue",
            json!({"queued": self.queued(task_id)?}),
        );
        self.task_view(task_id)
    }

    /// Take a waiting message back: it is not sent. Its words are given back, for the page to put in the box.
    pub fn queued_drop(&self, task_id: i64, id: i64) -> R<Value> {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT text FROM queued WHERE id = ?1 AND task_id = ?2",
                params![id, task_id],
            )
        })?;
        let Some(row) = row else {
            return Err(no(404, "that message is not waiting any more"));
        };
        self.db(|c| db::exec(c, "DELETE FROM queued WHERE id = ?1", params![id]))?;
        self.rec(
            "person",
            "prompt.unqueue",
            &subject(task_id),
            json!({"queued": id}),
        )
        .map_err(|e| no(500, e))?;
        self.emit(
            task_id,
            0,
            "queue",
            json!({"queued": self.queued(task_id)?}),
        );
        Ok(json!({"text": row["text"]}))
    }

    /// Move a waiting message to another place in the line: `to` counts from 0, the first to go.
    pub fn queued_move(&self, task_id: i64, id: i64, body: &Value) -> R<Value> {
        let to = body["to"]
            .as_u64()
            .ok_or_else(|| no(400, "to is the place, counted from 0"))?;
        let mut order: Vec<i64> = self
            .queued(task_id)?
            .iter()
            .filter_map(|q| q["id"].as_i64())
            .collect();
        let Some(at) = order.iter().position(|q| *q == id) else {
            return Err(no(404, "that message is not waiting any more"));
        };
        order.remove(at);
        let to = usize::try_from(to).unwrap_or(usize::MAX).min(order.len());
        order.insert(to, id);
        self.db(|c| {
            for (i, q) in order.iter().enumerate() {
                db::exec(
                    c,
                    "UPDATE queued SET pos = ?1 WHERE id = ?2 AND task_id = ?3",
                    params![i as i64 + 1, q, task_id],
                )?;
            }
            Ok(())
        })?;
        self.rec(
            "person",
            "prompt.queue.move",
            &subject(task_id),
            json!({"queued": id, "to": to}),
        )
        .map_err(|e| no(500, e))?;
        self.emit(
            task_id,
            0,
            "queue",
            json!({"queued": self.queued(task_id)?}),
        );
        self.task_view(task_id)
    }

    /// Change the words of a waiting message. Its attachments stay with it.
    pub fn queued_edit(&self, task_id: i64, id: i64, body: &Value) -> R<Value> {
        let text = body["text"].as_str().unwrap_or("").trim().to_string();
        if text.is_empty() {
            return Err(no(400, "a waiting message needs text; remove it instead"));
        }
        if text.len() > MAX_QUEUED_TEXT {
            return Err(no(413, "that message is too long"));
        }
        let n = self.db(|c| {
            c.execute(
                "UPDATE queued SET text = ?1 WHERE id = ?2 AND task_id = ?3",
                params![text, id, task_id],
            )
            .map_err(|e| e.to_string())
        })?;
        if n == 0 {
            return Err(no(404, "that message is not waiting any more"));
        }
        self.rec(
            "person",
            "prompt.queue.edit",
            &subject(task_id),
            json!({"queued": id, "text": clip(&text, 2000)}),
        )
        .map_err(|e| no(500, e))?;
        self.emit(
            task_id,
            0,
            "queue",
            json!({"queued": self.queued(task_id)?}),
        );
        self.task_view(task_id)
    }

    /// After a turn: the first waiting message is sent, when the task is free for it. A turn that failed holds the
    /// messages back, unless the person asked for one to go now, so that nothing goes on from a state no one has seen.
    /// On a workflow of the person's own the message goes as one written now would: not while the workflow acts on
    /// the item (the end of that run sends it, `flow_done`), and through the step's `comment` list where it has
    /// one. An item that waits for the person (its step asked, or the workflow stopped) keeps it in the line, shown,
    /// until the person sends it.
    pub(in crate::engine) fn send_queued(self: &Arc<Self>, task_id: i64) {
        // An update from the base asked for while the turn ran goes first: the message goes to the updated files.
        self.update_waiting(task_id);
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if task["state"] != TaskState::Idle || !matches!(self.running_session(task_id), Ok(None)) {
            return;
        }
        if self.not_while_flowing(task_id).is_err() {
            return;
        }
        // Its account rests: the message waits for the reset, when `resume_tick` sends it.
        if self.resting(&self.agent_id(task_id)).is_some() && self.fallback_to(task_id).is_none() {
            return;
        }
        let Ok(Some(next)) = self.db(|c| {
            db::one(
                c,
                "SELECT * FROM queued WHERE task_id = ?1 ORDER BY now DESC, pos, id LIMIT 1",
                params![task_id],
            )
        }) else {
            return;
        };
        let last = self.last_author_turn(task_id).ok().filter(|v| !v.is_null());
        let last_state = last
            .as_ref()
            .and_then(|t| t["state"].as_str())
            .unwrap_or("done")
            .to_string();
        let now = next["now"].as_i64() == Some(1);
        // One that waited for the account's reset goes after it, also when the cut turn that was to go first was
        // not started again, failed or was stopped: the person was told it goes by itself.
        let after_rest = next["rest"].as_i64() == Some(1);
        if !now && !after_rest && last_state != "done" {
            return;
        }
        if !now && !actions::Flow::of(&task).waiting_for_person().is_empty() {
            return;
        }
        let id = next["id"].as_i64().unwrap_or(0);
        let mut extra = Extra::stored_in(&next);
        let text = next["text"].as_str().unwrap_or("").to_string();
        if self.takes_comment(&task).unwrap_or(false) {
            // The step's list is what happens with the message. The item is held for it before the message leaves
            // the line, so that no reader finds the message gone and nothing at work on the item.
            let Ok(claim) = self.flow_claim(task_id) else {
                return;
            };
            // What goes is the message as it is when it leaves the line, with any change the person made till then.
            let Ok(Some(taken)) = self.db(|c| take_queued(c, id)) else {
                return;
            };
            let text = taken["text"].as_str().unwrap_or("").to_string();
            let extra = Extra::stored_in(&taken);
            if let Err(e) = self.flow_comment_held(claim, &task, &text, &extra) {
                self.emit(task_id, 0, "note", json!({"text": format!("A waiting message could not be sent: {}. It is back in the box.", e.text), "error": true, "text_back": text}));
            }
            if let Ok(q) = self.queued(task_id) {
                self.emit(task_id, 0, "queue", json!({"queued": q}));
            }
            return;
        }
        // The message leaves the line as its turn begins (`begin_turn_with`), not before.
        extra.queued = Some(id);
        let started = self.author_session(task_id).and_then(|s| {
            self.begin_turn_with(s["id"].as_i64().unwrap_or(0), &text, "person", extra)
        });
        if let Err(e) = started {
            // Given back to the person, as it is now, unless another turn took it or the person dropped it meanwhile.
            if let Ok(Some(taken)) = self.db(|c| take_queued(c, id)) {
                let text = taken["text"].as_str().unwrap_or("");
                self.emit(task_id, 0, "note", json!({"text": format!("A waiting message could not be sent: {}. It is back in the box.", e.text), "error": true, "text_back": text}));
            }
        }
        if let Ok(q) = self.queued(task_id) {
            self.emit(task_id, 0, "queue", json!({"queued": q}));
        }
    }
}

/// Take a waiting message out of the line, and give its row as it was then: `None` when it is not waiting any more.
/// What is sent is what this gives, so that a change the person made until it left the line is what goes.
pub(in crate::engine) fn take_queued(c: &Connection, id: i64) -> Result<Option<Value>, String> {
    db::one(
        c,
        "DELETE FROM queued WHERE id = ?1 RETURNING *",
        params![id],
    )
}

/// Put a message that [`take_queued`] took back in the line, as it was and where it was: what was to send it did not.
pub(in crate::engine) fn queued_back(c: &Connection, row: &Value) -> Result<(), String> {
    db::exec(
        c,
        "INSERT INTO queued (id, task_id, text, extra, now, created_ts, pos, rest) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            row["id"].as_i64(),
            row["task_id"].as_i64(),
            row["text"].as_str().unwrap_or(""),
            row["extra"].as_str().unwrap_or(""),
            row["now"].as_i64().unwrap_or(0),
            row["created_ts"].as_i64().unwrap_or(0),
            row["pos"].as_i64().unwrap_or(0),
            row["rest"].as_i64().unwrap_or(0)
        ],
    )
    .map(|_| ())
}

/// The messages that wait in a task, oldest first, without their attachments' contents.
pub(in crate::engine) fn queued_in(c: &Connection, task_id: i64) -> Result<Vec<Value>, String> {
    let rows = db::rows(
        c,
        "SELECT id, text, extra, now, created_ts FROM queued WHERE task_id = ?1 ORDER BY pos, id",
        params![task_id],
    )?;
    Ok(rows
        .into_iter()
        .map(|mut r| {
            let extra = r["extra"]
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .map(|v| Extra::from_stored(&v))
                .unwrap_or_default();
            r["attachments"] = extra.shown();
            if let Some(o) = r.as_object_mut() {
                o.remove("extra");
            }
            r
        })
        .collect())
}
