//! An agent proposes a follow-up task; the person decides. The tool `propose_task`, on Workroom's own server
//! (`messages/`), keeps a proposal (a title, what the agent should do, and the project it names) for the person, in
//! Needs you. Nothing is made and nothing starts until the person presses Start there; Dismiss drops it.
//!
//! An agent reaches no other project this way. It may name one, by its name: that only says where the person may want
//! the task. Its answer is the same whether the name is a project of the person's or not, so it learns nothing of the
//! person's other projects, and the person picks the project at the start. The task is made as the New task form
//! makes one, by the person, with every check of a task of that project, and runs as that project's agent.
//!
//! In the record: `proposal.make` by the agent (its words in full, with their SHA-256), `proposal.accept` and
//! `proposal.dismiss` by the person.

use super::*;

/// The longest title and prompt, in characters.
const MAX_TITLE: usize = 200;
const MAX_PROMPT: usize = 16_000;
/// How many proposals one turn may make, and how many of one item's may wait for the person.
const MAX_PER_TURN: i64 = 3;
const MAX_OPEN: i64 = 10;

/// The tool, as `tools/list` gives it.
pub(super) fn propose_tool() -> Value {
    json!({
        "name": "propose_task",
        "description": "Propose a follow-up task to the person: work you found that belongs in a task of its own. The person sees it and starts it, or dismisses it; nothing starts by itself, and you are not told which. Name a project only when the work belongs in another project than yours. Name a goal to ask another goal for the work: started, its answer comes back to you.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "title": {"type": "string", "description": format!("a short title, at most {MAX_TITLE} characters")},
                "prompt": {"type": "string", "description": format!("what the agent of that task should do, at most {MAX_PROMPT} characters")},
                "project": {"type": "string", "description": "the name of the project it belongs in, when that is not yours"},
                "goal": {"type": "string", "description": "the name of another goal of your organization to ask for this work, when it is that goal's to do: once the person starts it, it is a request, and its answer comes back to you as a message"},
                "wait": {"type": "boolean", "description": "with goal: whether your item waits for the answer (default true)"},
            },
            "required": ["title", "prompt"],
            "additionalProperties": false,
        },
    })
}

/// The call's words, trimmed, or why they cannot be kept: title, prompt, project named.
fn words_of(args: &Value) -> Result<(String, String, String), String> {
    let text = |key: &str| args[key].as_str().unwrap_or("").trim().to_string();
    let (title, prompt, project) = (text("title"), text("prompt"), text("project"));
    if title.is_empty() || title.chars().count() > MAX_TITLE || title.contains('\n') {
        return Err(format!("title: one line of 1 to {MAX_TITLE} characters"));
    }
    if prompt.is_empty() || prompt.chars().count() > MAX_PROMPT {
        return Err(format!("prompt: 1 to {MAX_PROMPT} characters"));
    }
    if project.chars().count() > MAX_TITLE || text("goal").chars().count() > MAX_TITLE {
        return Err(format!(
            "project and goal: at most {MAX_TITLE} characters each"
        ));
    }
    Ok((title, prompt, project))
}

impl Engine {
    /// `propose_task`: kept for the person, never made or started here.
    pub(super) fn propose_task(&self, task_id: i64, turn_id: i64, args: &Value) -> R<String> {
        let (title, prompt, named) = words_of(args).map_err(|e| no(400, e))?;
        // A goal it asks: kept as the agent named it; the person's Start finds it among the organization's goals.
        let goal = args["goal"].as_str().unwrap_or("").trim().to_string();
        let wait = args["wait"] != json!(false);
        if !goal.is_empty() && self.is_chat(task_id) {
            return Err(no(400, "a quick chat asks no goal"));
        }
        let (this_turn, open) = self.db(|c| {
            let n = |sql: &str, id: i64| {
                db::one(c, sql, params![id]).map(|r| r.and_then(|r| r["n"].as_i64()).unwrap_or(0))
            };
            Ok((
                n(
                    "SELECT COUNT(*) AS n FROM proposals WHERE from_turn = ?1",
                    turn_id,
                )?,
                n(
                    "SELECT COUNT(*) AS n FROM proposals WHERE from_task = ?1 AND state = 'open'",
                    task_id,
                )?,
            ))
        })?;
        if this_turn >= MAX_PER_TURN {
            return Err(no(
                429,
                format!("one turn proposes at most {MAX_PER_TURN} tasks"),
            ));
        }
        if open >= MAX_OPEN {
            return Err(no(
                429,
                format!("{MAX_OPEN} of this item's proposals wait for the person already"),
            ));
        }
        // Where the person may want it: the project named, when the person has one by that name, else the item's
        // own. A quick chat has none of its own: the person picks.
        let task = self.task(task_id)?;
        let own = if self.is_chat(task_id) {
            0
        } else {
            task.project_id
        };
        let project = if named.is_empty() {
            own
        } else {
            self.db(|c| {
                db::one(
                    c,
                    "SELECT id FROM projects WHERE lower(name) = lower(?1) AND kind != ?2 ORDER BY id LIMIT 1",
                    params![named, chats::CHATS],
                )
            })?
            .and_then(|r| r["id"].as_i64())
            .unwrap_or(own)
        };
        let id = self.db(|c| {
            db::insert(
                c,
                "INSERT INTO proposals (from_task, from_turn, project_id, project_named, title, prompt, ts, goal, wait) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![task_id, turn_id, project, named, title, prompt, now(), goal, if wait { "1" } else { "" }],
            )
        })?;
        let sha = ledger::hex::sha256_hex(&prompt);
        self.note(
            task_id,
            &self.agent_actor(task_id),
            "proposal.make",
            json!({"proposal": id, "turn": turn_id, "title": title, "prompt": prompt, "sha256": sha,
                "project_named": named, "project": project, "goal": goal}),
        );
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": if goal.is_empty() { format!("The agent proposed a task, \u{201c}{title}\u{201d}. It waits for you in Needs you: start it or dismiss it.") }
                else { format!("The agent proposes to ask the goal \u{201c}{goal}\u{201d} for \u{201c}{title}\u{201d}. It waits for you in Needs you: start it or dismiss it.") },
                "proposal": id}),
        );
        Ok(format!(
            "Proposed as #{id}. The person sees it and decides; nothing starts by itself."
        ))
    }

    /// The proposals that wait for the person, oldest first, each with the title of the item it came from.
    pub(super) fn open_proposals(&self) -> Vec<Value> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT p.id, p.from_task, p.project_id, p.project_named, p.title, p.prompt, p.ts, p.goal, p.wait, t.title AS from_title \
                 FROM proposals p LEFT JOIN tasks t ON t.id = p.from_task WHERE p.state = 'open' ORDER BY p.id",
                params![],
            )
        })
        .unwrap_or_default()
    }

    /// The person starts a proposed task: made as the New task form makes one (in `project_id` when the body names
    /// one, else the project the proposal names), and started unless the body says `"start": false`.
    pub fn accept_proposal(self: &Arc<Self>, id: i64, body: &Value) -> R<Value> {
        let p = self.row("proposals", id)?;
        if p["state"] != "open" {
            return Err(no(
                409,
                format!(
                    "proposal {id} was {} already",
                    p["state"].as_str().unwrap_or("")
                ),
            ));
        }
        let project = body["project_id"]
            .as_i64()
            .or_else(|| p["project_id"].as_i64())
            .filter(|p| *p != 0)
            .ok_or_else(|| no(400, "choose the project the task belongs in"))?;
        let from = p["from_task"].as_i64().unwrap_or(0);
        let asked = p["goal"].as_str().unwrap_or("").trim().to_string();
        // A proposal that names a goal is a request to it: made by the person's Start, answered back to the item.
        let (task_id, request) = if asked.is_empty() {
            let made = self.create_task(&json!({
                "project_id": project,
                "title": p["title"],
                "prompt": p["prompt"],
            }))?;
            (made["id"].as_i64().unwrap_or(0), Value::Null)
        } else {
            let goal = body["goal"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| self.goal_named(from, &asked));
            let r = self.make_request(from, &json!({"goal": goal, "project_id": project, "title": p["title"], "prompt": p["prompt"],
                "wait": p["wait"] == "1", "start": false}), "person")?;
            (r["task"].as_i64().unwrap_or(0), r["id"].clone())
        };
        let taken = self.db(|c| {
            db::exec(
                c,
                "UPDATE proposals SET state = 'accepted', task_made = ?1, decided_ts = ?2 WHERE id = ?3 AND state = 'open'",
                params![task_id, now(), id],
            )
        })?;
        if taken != 1 {
            return Err(no(409, format!("proposal {id} was decided already")));
        }
        self.rec(
            "person",
            "proposal.accept",
            &subject(task_id),
            json!({"proposal": id, "from": p["from_task"], "project": project, "task": task_id, "request": request}),
        )
        .map_err(|e| no(500, e))?;
        self.emit(0, 0, "state", json!({"proposal": id}));
        let started = if body["start"] == json!(false) {
            Value::Null
        } else {
            match self.start_task(task_id) {
                Ok(_) => json!(true),
                // Made, not started: the person starts it from the task, as any task that could not start.
                Err(e) => json!(e.text),
            }
        };
        Ok(json!({"ok": true, "task": task_id, "started": started, "request": request}))
    }

    /// The person drops a proposal.
    pub fn dismiss_proposal(&self, id: i64) -> R<Value> {
        let p = self.row("proposals", id)?;
        let taken = self.db(|c| {
            db::exec(
                c,
                "UPDATE proposals SET state = 'dismissed', decided_ts = ?1 WHERE id = ?2 AND state = 'open'",
                params![now(), id],
            )
        })?;
        if taken != 1 {
            if p["state"] == "dismissed" {
                return Ok(json!({"ok": true, "already": true}));
            }
            return Err(no(
                409,
                format!(
                    "proposal {id} was {} already",
                    p["state"].as_str().unwrap_or("")
                ),
            ));
        }
        let from = p["from_task"].as_i64().unwrap_or(0);
        self.rec(
            "person",
            "proposal.dismiss",
            &subject(from),
            json!({"proposal": id, "title": p["title"]}),
        )
        .map_err(|e| no(500, e))?;
        self.emit(0, 0, "state", json!({"proposal": id}));
        Ok(json!({"ok": true}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proposal_is_one_line_of_title_and_words_for_the_agent() {
        let (t, p, n) =
            words_of(&json!({"title": " Fix the login ", "prompt": "Look at it.\nThen fix it."}))
                .unwrap();
        assert_eq!(
            (t.as_str(), p.as_str(), n.as_str()),
            ("Fix the login", "Look at it.\nThen fix it.", "")
        );
        for bad in [
            json!({"prompt": "x"}),
            json!({"title": "x"}),
            json!({"title": "two\nlines", "prompt": "x"}),
            json!({"title": "x".repeat(MAX_TITLE + 1), "prompt": "x"}),
            json!({"title": "x", "prompt": "x".repeat(MAX_PROMPT + 1)}),
        ] {
            assert!(words_of(&bad).is_err(), "{bad}");
        }
        let tool = propose_tool();
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        assert_eq!(tool["inputSchema"]["required"], json!(["title", "prompt"]));
    }
}
