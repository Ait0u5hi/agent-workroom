//! Requests between goals: work one goal asks of another. A request is a task made in the goal asked, in one of its
//! organization's projects, that runs through that project's own workflow like any other; its answer comes back to
//! the task that asked.
//!
//! The person makes one from a task (`POST /api/tasks/N/requests`). An agent never reaches another goal by itself: it
//! proposes one with `propose_task` and a `goal`, and the person starts it (`proposals.rs`), as for any task it
//! proposes. The task that asks waits for the answer by default: it is linked as blocked by the request's task
//! (`links.rs`), so its workflow can go on with `unblocked`. When the request's task ends, its summary (the agent's
//! last reply and the files it changed, as `@` hands one on, `referred.rs`) is the answer: it is kept with the
//! request, told in the asking task's conversation, and given to its agent as a message from Workroom, which starts
//! its next turn when it is idle and waited.
//!
//! A request's state is read from its task: `open` (not started), `working`, `needs_input` (it waits on the person),
//! `done`, or `declined` (its task was discarded).

use serde_json::{json, Value};

use super::*;

/// How much of an answer a request keeps and gives on, in bytes.
const MAX_ANSWER: usize = 12_000;

/// Where a request stands, from its task.
fn state_of(req: &Value, task: Option<&Value>) -> &'static str {
    if req["state"] == "answered" {
        return if req["outcome"] == "declined" {
            "declined"
        } else {
            "done"
        };
    }
    match task.and_then(TaskState::of) {
        Some(TaskState::New) => "open",
        Some(TaskState::Working) => "working",
        Some(TaskState::Discarded) => "declined",
        Some(TaskState::Merged) => "done",
        _ => "needs_input",
    }
}

fn cut(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut at = max;
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    format!(
        "{}\n\n[Cut: the answer was longer than {} KB. The task's page has all of it.]",
        &text[..at],
        max / 1000
    )
}

impl Engine {
    /// Ask a goal for something, from task `from`: `{"goal": ID, "project_id": N, "title": "...", "prompt": "...",
    /// "wait": true, "start": true}`. The goal must be an active one of the task's organization, the project one of
    /// that organization's. The task made is started unless `start` is false.
    pub fn make_request(self: &Arc<Self>, from: i64, body: &Value, by: &str) -> R<Value> {
        let asker = self.task(from)?;
        if self.is_chat(from) {
            return Err(no(400, "a quick chat asks no goal: make it a task first"));
        }
        if TaskState::parse(&asker.state).is_some_and(TaskState::closed) {
            return Err(no(409, format!("task {from} has ended")));
        }
        let goal = body["goal"].as_str().unwrap_or("").trim();
        if goal.is_empty() {
            return Err(no(400, "goal is the id of the goal asked"));
        }
        let org = self.org_of_task(from);
        let g = super::goals::goal_for_task(&org, goal)?;
        let project = body["project_id"].as_i64().unwrap_or(asker.project_id);
        let wait = body["wait"] != json!(false);
        let made = self.create_task(&json!({
            "project_id": project,
            "title": body["title"],
            "prompt": body["prompt"],
            "goal": g.id,
        }))?;
        let to = made["id"].as_i64().unwrap_or(0);
        // The task that asks waits for the answer (its workflow can go on with `unblocked`), or uses what it makes.
        let (other, side) = if wait {
            (to, "blocked_by")
        } else {
            (to, "uses")
        };
        let linked = self.add_link(from, &json!({"task": other, "as": side}), by);
        let id = self.db(|c| {
            db::insert(
                c,
                "INSERT INTO requests (from_task, to_task, from_goal, to_goal, org, wait, state, ts) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'open', ?7)",
                params![from, to, asker.goal, g.id, org, wait as i64, now()],
            )
        })?;
        self.rec(
            by,
            "request.make",
            &subject(from),
            json!({"request": id, "from": from, "to": to, "from_goal": asker.goal, "goal": g.id, "name": g.name,
                   "project": project, "wait": wait, "title": body["title"]}),
        )
        .map_err(|e| no(500, e))?;
        self.emit(
            from,
            0,
            "note",
            json!({"text": format!("Asked the goal “{}” for “{}”: task {to}.{}", g.name, made["title"].as_str().unwrap_or(""),
                if wait { " This task waits for its answer." } else { "" }), "request": id}),
        );
        self.emit(0, 0, "state", json!({"request": id}));
        let started = if body["start"] == json!(false) {
            Value::Null
        } else {
            match self.start_task(to) {
                Ok(_) => json!(true),
                Err(e) => json!(e.text),
            }
        };
        Ok(json!({"ok": true, "id": id, "task": to, "started": started,
                  "linked": linked.err().map(|e| e.text)}))
    }

    /// The requests that are open, and those answered in the last day, newest last, each with its state and the
    /// titles of both tasks.
    pub fn requests_view(&self) -> R<Value> {
        Ok(json!({"requests": self.requests_now()}))
    }

    pub(super) fn requests_now(&self) -> Vec<Value> {
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT r.*, f.title AS from_title, f.project_id AS from_project, f.goal_name AS from_goal_name, \
                     t.title AS to_title, t.project_id AS to_project, t.goal_name AS to_goal_name, t.state AS to_state \
                     FROM requests r LEFT JOIN tasks f ON f.id = r.from_task LEFT JOIN tasks t ON t.id = r.to_task \
                     WHERE r.state = 'open' OR r.answered_ts >= ?1 ORDER BY r.id",
                    params![now() - 86_400],
                )
            })
            .unwrap_or_default();
        rows.into_iter()
            .map(|mut r| {
                let task = json!({"state": r["to_state"]});
                r["status"] = json!(state_of(&r, Some(&task)));
                r["wait"] = json!(r["wait"] == json!(1));
                if let Some(o) = r.as_object_mut() {
                    o.remove("answer");
                    o.remove("to_state");
                }
                r
            })
            .collect()
    }

    /// The requests a task made and was made for, each with its state and, once answered, the answer.
    pub fn task_requests(&self, task_id: i64) -> R<Value> {
        self.task(task_id)?;
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT r.*, t.state AS to_state FROM requests r LEFT JOIN tasks t ON t.id = r.to_task \
                 WHERE r.from_task = ?1 OR r.to_task = ?1 ORDER BY r.id",
                params![task_id],
            )
        })?;
        Ok(json!({"requests": rows.into_iter().map(|mut r| {
            let task = json!({"state": r["to_state"]});
            r["status"] = json!(state_of(&r, Some(&task)));
            r["wait"] = json!(r["wait"] == json!(1));
            r
        }).collect::<Vec<_>>()}))
    }

    /// A task has ended: a request it was made for is answered, and the answer goes back to the task that asked.
    pub(in crate::engine) fn request_ended(&self, task_id: i64) {
        let open = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT * FROM requests WHERE to_task = ?1 AND state = 'open'",
                    params![task_id],
                )
            })
            .unwrap_or_default();
        if open.is_empty() {
            return;
        }
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        let declined = task["state"] == TaskState::Discarded.as_str();
        let title = task["title"].as_str().unwrap_or("").to_string();
        let goal = task["goal_name"].as_str().unwrap_or("").to_string();
        let answer = if declined {
            format!("The request “{title}” to the goal “{goal}” was declined: its task was discarded without an answer.")
        } else {
            let summary = self
                .task_summary(task_id)
                .map(|s| s.text)
                .unwrap_or_default();
            format!(
                "The answer to your request “{title}”, made in the goal “{goal}” (task {task_id}):\n\n{}",
                cut(&summary, MAX_ANSWER)
            )
        };
        for r in open {
            let id = r["id"].as_i64().unwrap_or(0);
            let from = r["from_task"].as_i64().unwrap_or(0);
            let taken = self
                .db(|c| {
                    db::exec(
                        c,
                        "UPDATE requests SET state = 'answered', outcome = ?1, answer = ?2, answered_ts = ?3 WHERE id = ?4 AND state = 'open'",
                        params![if declined { "declined" } else { "done" }, answer, now(), id],
                    )
                })
                .unwrap_or(0);
            if taken != 1 {
                continue;
            }
            let _ = self.rec(
                "workroom",
                "request.answer",
                &subject(from),
                json!({"request": id, "from": from, "to": task_id, "outcome": if declined { "declined" } else { "done" },
                       "sha256": ledger::hex::sha256_hex(&answer)}),
            );
            self.emit(0, 0, "state", json!({"request": id}));
            let Ok(asker) = self.row("tasks", from) else {
                continue;
            };
            if TaskState::is_closed(&asker) {
                continue;
            }
            self.emit(
                from,
                0,
                "note",
                json!({"text": if declined { format!("The goal “{goal}” declined the request “{title}”: its task was discarded.") }
                    else { format!("The goal “{goal}” answered the request “{title}” (task {task_id}). Its agent is given the answer.") },
                    "request": id}),
            );
            // The answer goes to the asking task's agent as a message from Workroom: one it waited for starts its next
            // turn when it is idle.
            let row = json!({"from_task": task_id, "from_turn": 0,
                "from_actor": if r["wait"] == json!(1) { "request:wait" } else { "request" },
                "from_name": format!("Workroom, with the answer of the goal “{goal}”"), "to_task": from, "text": answer,
                "needs_reply": 0, "reply_to": 0, "chain": 0, "hop": 0, "state": "waiting", "why": ""});
            let Ok((mid, _)) = self.db(|c| messages::write_message(c, &row)) else {
                continue;
            };
            self.emit(
                from,
                0,
                "message",
                json!({"id": mid, "from": task_id, "from_name": row["from_name"], "to": from,
                "text": clip(&answer, 4000), "dir": "in", "state": "waiting"}),
            );
            if let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) {
                std::thread::spawn(move || {
                    me.deliver(mid);
                });
            }
        }
    }
}

impl Engine {
    /// The id of the goal an agent named, by its id or its name, among the goals of its task's organization; the
    /// words as they were when none matches (the person's Start then says it is not a goal).
    pub(super) fn goal_named(&self, task_id: i64, named: &str) -> String {
        let org = self.org_of_task(task_id);
        let goals = self.goals_view(&org).ok();
        let list = goals
            .as_ref()
            .and_then(|v| v["goals"].as_array())
            .cloned()
            .unwrap_or_default();
        list.iter()
            .find(|g| g["id"] == named)
            .or_else(|| {
                list.iter().find(|g| {
                    g["name"]
                        .as_str()
                        .is_some_and(|n| n.eq_ignore_ascii_case(named))
                })
            })
            .and_then(|g| g["id"].as_str())
            .unwrap_or(named)
            .to_string()
    }
}
