//! Links between tasks, in any projects: one task `blocks` another, `relates` to it, or `uses` what it makes.
//!
//! A link is a record the program keeps, not an agent's words: the page and the API show it, and a task's workflow
//! can hang a list on `unblocked`, which runs once every task that blocks it has ended (`actions::blocked`). Only
//! `blocks` changes what happens; `relates` and `uses` are for reading. A link that would make a task wait on
//! itself through others is refused.

use serde_json::{json, Value};

use super::*;

/// How many links one task may have, in both directions.
pub const MAX_LINKS: i64 = 50;

/// What a task's page sends for a new link (the kinds stored are `blocks`, `relates` and `uses`: `from_task`
/// blocks, relates to, or uses `to_task`), from that task's side: the stored kind, and whether the task is its
/// `from_task`.
fn from_side(word: &str) -> Option<(&'static str, bool)> {
    Some(match word {
        "blocks" => ("blocks", true),
        "blocked_by" => ("blocks", false),
        "relates" => ("relates", true),
        "uses" => ("uses", true),
        "used_by" => ("uses", false),
        _ => return None,
    })
}

/// A link from one task's side, in the words the page shows.
fn seen_from(kind: &str, from_here: bool) -> &'static str {
    match (kind, from_here) {
        ("blocks", true) => "blocks",
        ("blocks", false) => "blocked_by",
        ("uses", true) => "uses",
        ("uses", false) => "used_by",
        _ => "relates",
    }
}

impl Engine {
    /// A task that can be linked: one that is there, is not a quick chat, and was not discarded.
    fn linkable(&self, task_id: i64) -> R<rows::Task> {
        let task = self.task(task_id)?;
        if self.is_chat(task_id) {
            return Err(no(400, "a quick chat has no links: make it a task first"));
        }
        if task.state == TaskState::Discarded.as_str() {
            return Err(no(409, format!("task {task_id} was discarded")));
        }
        Ok(task)
    }

    /// Whether `from` reaches `to` along links of kind `blocks`.
    fn blocks_reach(&self, from: i64, to: i64) -> R<bool> {
        let edges = self.db(|c| {
            db::rows(
                c,
                "SELECT from_task, to_task FROM links WHERE kind = 'blocks'",
                [],
            )
        })?;
        let mut next: HashMap<i64, Vec<i64>> = HashMap::new();
        for e in edges {
            next.entry(e["from_task"].as_i64().unwrap_or(0))
                .or_default()
                .push(e["to_task"].as_i64().unwrap_or(0));
        }
        let (mut seen, mut todo) = (HashSet::new(), vec![from]);
        while let Some(at) = todo.pop() {
            if at == to {
                return Ok(true);
            }
            if seen.insert(at) {
                todo.extend(next.get(&at).cloned().unwrap_or_default());
            }
        }
        Ok(false)
    }

    /// The links of a task, each from its side (`as`: blocks, blocked_by, relates, uses, used_by), with the task at
    /// the other end: its title, state, project, and whether it has ended. `blocked` is whether a task that blocks
    /// this one has not ended.
    pub fn task_links(&self, task_id: i64) -> R<Value> {
        self.task(task_id)?;
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT l.id, l.from_task, l.to_task, l.kind, l.by, l.ts, t.id AS other, t.title, t.state, t.step, \
                 t.workflow_sha, t.project_id, p.name AS project FROM links l \
                 JOIN tasks t ON t.id = CASE WHEN l.from_task = ?1 THEN l.to_task ELSE l.from_task END \
                 LEFT JOIN projects p ON p.id = t.project_id \
                 WHERE (l.from_task = ?1 OR l.to_task = ?1) AND t.state != 'discarded' ORDER BY l.id",
                params![task_id],
            )
        })?;
        let mut blocked = false;
        let links: Vec<Value> = rows
            .into_iter()
            .map(|r| {
                let from_here = r["from_task"].as_i64() == Some(task_id);
                let kind = r["kind"].as_str().unwrap_or("");
                let ended = self.has_ended(&r);
                let seen = seen_from(kind, from_here);
                if seen == "blocked_by" && !ended {
                    blocked = true;
                }
                json!({
                    "id": r["id"], "as": seen, "kind": kind, "by": r["by"], "ts": r["ts"],
                    "task": {"id": r["other"], "title": r["title"], "state": r["state"], "step": r["step"],
                             "project_id": r["project_id"], "project": r["project"], "ended": ended},
                })
            })
            .collect();
        Ok(
            json!({"links": links, "blocked": blocked, "kinds": ["blocks", "blocked_by", "relates", "uses", "used_by"]}),
        )
    }

    /// Link a task to another (`{"task": N, "as": "blocks"}`, from this task's side). Refused: a task linked to
    /// itself, the same link twice, a quick chat or a discarded task, more than [`MAX_LINKS`] on either task, and a
    /// `blocks` that would close a loop (a task that would wait on itself).
    pub fn add_link(&self, task_id: i64, body: &Value, by: &str) -> R<Value> {
        let word = body["as"].as_str().unwrap_or("");
        let Some((kind, from_here)) = from_side(word) else {
            return Err(no(
                400,
                "as is blocks, blocked_by, relates, uses or used_by: what this task is to the other",
            ));
        };
        let Some(other) = body["task"].as_i64() else {
            return Err(no(400, "task is the number of the other task"));
        };
        if other == task_id {
            return Err(no(400, "a task is not linked to itself"));
        }
        let here = self.linkable(task_id)?;
        let there = self.linkable(other)?;
        let (from, to) = if from_here {
            (task_id, other)
        } else {
            (other, task_id)
        };
        let same = self.db(|c| {
            db::one(
                c,
                "SELECT id FROM links WHERE kind = ?3 AND ((from_task = ?1 AND to_task = ?2) \
                 OR (?3 = 'relates' AND from_task = ?2 AND to_task = ?1))",
                params![from, to, kind],
            )
        })?;
        if same.is_some() {
            return Err(no(409, "these two tasks already have that link"));
        }
        for id in [task_id, other] {
            let n = self
                .db(|c| {
                    db::one(
                        c,
                        "SELECT COUNT(*) AS n FROM links WHERE from_task = ?1 OR to_task = ?1",
                        params![id],
                    )
                })?
                .map_or(0, |r| r["n"].as_i64().unwrap_or(0));
            if n >= MAX_LINKS {
                return Err(no(
                    409,
                    format!("task {id} has {MAX_LINKS} links, the most a task may have"),
                ));
            }
        }
        if kind == "blocks" && self.blocks_reach(to, from)? {
            return Err(no(
                409,
                format!(
                    "“{}” already waits, through the tasks it blocks, on “{}”: this link would make each wait on the other",
                    if from_here { &there.title } else { &here.title },
                    if from_here { &here.title } else { &there.title },
                ),
            ));
        }
        let ts = now();
        let id = self.db(|c| {
            db::exec(
                c,
                "INSERT INTO links (from_task, to_task, kind, by, ts) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![from, to, kind, by, ts],
            )?;
            Ok(c.last_insert_rowid())
        })?;
        let detail = json!({"link": id, "from": from, "to": to, "kind": kind});
        if let Err(e) = self.rec(by, "link.add", &subject(task_id), detail) {
            // A link that is not in the record is not made.
            let _ = self
                .db(|c| db::exec(c, "DELETE FROM links WHERE id = ?1", params![id]).map(|_| ()));
            return Err(no(500, e));
        }
        for t in [from, to] {
            self.emit(t, 0, "state", json!({"links": id}));
        }
        // A blocker that has ended already: the task it blocks may be due its `unblocked` now.
        if kind == "blocks" {
            self.unblocked_soon(to);
        }
        Ok(json!({"ok": true, "id": id, "from": from, "to": to, "kind": kind}))
    }

    /// Remove a link. A task that waited only on the blocker taken away may be due its `unblocked` now.
    pub fn remove_link(&self, link_id: i64, by: &str) -> R<Value> {
        let Some(l) =
            self.db(|c| db::one(c, "SELECT * FROM links WHERE id = ?1", params![link_id]))?
        else {
            return Err(not_found("link", link_id));
        };
        let (from, to) = (
            l["from_task"].as_i64().unwrap_or(0),
            l["to_task"].as_i64().unwrap_or(0),
        );
        self.db(|c| db::exec(c, "DELETE FROM links WHERE id = ?1", params![link_id]).map(|_| ()))?;
        let detail = json!({"link": link_id, "from": from, "to": to, "kind": l["kind"]});
        if let Err(e) = self.rec(by, "link.remove", &subject(from), detail) {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "INSERT INTO links (id, from_task, to_task, kind, by, ts) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![link_id, from, to, l["kind"].as_str().unwrap_or(""), l["by"].as_str().unwrap_or(""), l["ts"].as_i64().unwrap_or(0)],
                )
                .map(|_| ())
            });
            return Err(no(500, e));
        }
        for t in [from, to] {
            self.emit(t, 0, "state", json!({"links": link_id}));
        }
        if l["kind"] == "blocks" {
            self.unblocked_soon(to);
        }
        Ok(json!({"ok": true}))
    }

    /// Every link between tasks that are not discarded, for the page's state: each `blocks` link says whether its
    /// blocker has ended (`ended`), so the page can say what is blocked without asking per task.
    pub(super) fn state_links(&self) -> Value {
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT l.id, l.from_task, l.to_task, l.kind, f.state, f.step, f.workflow_sha FROM links l \
                     JOIN tasks f ON f.id = l.from_task JOIN tasks t ON t.id = l.to_task \
                     WHERE f.state != 'discarded' AND t.state != 'discarded' ORDER BY l.id",
                    [],
                )
            })
            .unwrap_or_default();
        json!(rows
            .into_iter()
            .map(|r| {
                let mut v = json!({"id": r["id"], "from": r["from_task"], "to": r["to_task"], "kind": r["kind"]});
                if r["kind"] == "blocks" {
                    v["ended"] = json!(self.has_ended(&r));
                }
                v
            })
            .collect::<Vec<_>>())
    }
}
