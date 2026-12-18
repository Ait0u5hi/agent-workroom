//! Goals, from the page's side: listed from their files with how many tasks each has, made, changed and removed;
//! the goal a new task is put in; and moving a task into a goal or out of it.
//!
//! The files are the goals (`crate::goals`). A task keeps the id, name and notes of its goal as they were when it was
//! put in it, as it keeps its organization's: what its agent is told cannot change under it.

use serde_json::{json, Value};

use super::agents_page::SAVING_ORG_FILES;
use super::org_files::{cannot_remove, inside, FileEntry};
use super::*;
use crate::goals::{self, Goal};

/// The settings folder and the folder of an organization's goals in it. The organization must be one that can be
/// used: a folder whose `org.md` is wrong gets no goals added, and offers none.
fn places(org: &str) -> R<(PathBuf, PathBuf)> {
    let root = crate::orgs::root()
        .ok_or_else(|| no(409, "no place for goals: set HOME or WORKROOM_CONFIG"))?;
    super::orgs::usable(org)?;
    let dir = goals::goals_of(&root, org);
    Ok((root, dir))
}

fn goal_id(id: &str) -> R<&str> {
    if goals::id_ok(id) {
        Ok(id)
    } else {
        Err(not_found("goal", id))
    }
}

/// The goal a task is put in, as its file says it now. It must be one of the task's organization, and active: a
/// paused or done goal takes no new work.
pub(super) fn goal_for_task(org: &str, id: &str) -> R<Goal> {
    let (_, dir) = places(org)?;
    let g = goals::load(&dir, id).map_err(|why| {
        no(
            400,
            if org == crate::orgs::DEFAULT {
                why
            } else {
                format!("{why} (in the organization {org:?})")
            },
        )
    })?;
    if !g.takes_tasks() {
        return Err(no(
            400,
            format!(
                "the goal {:?} is {}: only an active goal takes new tasks",
                g.name, g.status
            ),
        ));
    }
    Ok(g)
}

impl Engine {
    /// How many tasks of an organization each of its goals has: open ones (neither merged nor discarded) and
    /// finished ones (merged), by goal id.
    fn goal_counts(&self, org: &str) -> R<HashMap<String, (i64, i64)>> {
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT goal, state FROM tasks WHERE goal != '' AND (org = ?1 OR (?1 = 'default' AND org = ''))",
                params![org],
            )
        })?;
        let mut out: HashMap<String, (i64, i64)> = HashMap::new();
        for r in rows {
            let e = out
                .entry(r["goal"].as_str().unwrap_or("").to_string())
                .or_default();
            match r["state"].as_str().unwrap_or("") {
                "merged" => e.1 += 1,
                "discarded" => {}
                _ => e.0 += 1,
            }
        }
        Ok(out)
    }

    /// An organization's goals, from their files, each with how many tasks it has, or with what is wrong with its
    /// file when it cannot be used.
    pub fn goals_view(&self, org: &str) -> R<Value> {
        let (root, dir) = places(org)?;
        let counts = self.goal_counts(org)?;
        let goals: Vec<Value> = goals::list(&dir)
            .into_iter()
            .map(|l| {
                let (open, finished) = counts.get(&l.id).copied().unwrap_or_default();
                let mut v = match l.goal {
                    Ok(g) => {
                        let mut v = g.json();
                        v["ok"] = json!(true);
                        v
                    }
                    Err(why) => json!({"id": l.id, "ok": false, "problem": why}),
                };
                v["file"] = json!(inside(&root, &l.file));
                v["open"] = json!(open);
                v["finished"] = json!(finished);
                v
            })
            .collect();
        Ok(json!({
            "org": org,
            "folder": inside(&root, &dir),
            "goals": goals,
            "statuses": goals::STATUSES,
        }))
    }

    /// Every goal of every organization that can be used, for the Overview and the New task form.
    pub fn all_goals(&self) -> R<Value> {
        let root = super::orgs::root()?;
        let mut out = Vec::new();
        for l in crate::orgs::list(&root) {
            let Ok(org) = &l.org else { continue };
            // `orgs/default` is listed apart from the built-in organization, and is not one.
            if l.folder != crate::orgs::folder_of(&root, &l.id) {
                continue;
            }
            let Ok(view) = self.goals_view(&org.id) else {
                continue;
            };
            for mut g in view["goals"].as_array().cloned().unwrap_or_default() {
                g["org"] = json!(org.id);
                g["org_name"] = json!(org.name);
                out.push(g);
            }
        }
        Ok(json!({"goals": out, "statuses": goals::STATUSES}))
    }

    /// A new goal, in a file named after it. The record gets all of it; a file the record could not take is taken
    /// back.
    pub fn add_goal(&self, org: &str, body: &Value) -> R<Value> {
        let _one = lock(&SAVING_ORG_FILES);
        let (root, dir) = places(org)?;
        // As a named agent's: the id is made from the name, and a taken one gets `-2`, `-3` and so on.
        let stem = goals::id_from(body["name"].as_str().unwrap_or(""));
        let mut id = stem.clone();
        let mut n = 2;
        while dir.join(format!("{id}.md")).exists() {
            id = format!(
                "{}-{n}",
                stem.chars()
                    .take(36)
                    .collect::<String>()
                    .trim_end_matches('-')
            );
            n += 1;
        }
        let g = Goal::from_json(&id, body);
        g.check().map_err(|why| no(400, why))?;
        let file = goals::save(&dir, &g).map_err(|why| no(500, why))?;
        let mut detail = g.json();
        detail["file"] = json!(inside(&root, &file));
        detail["org"] = json!(org);
        self.record_written(
            &file,
            None,
            FileEntry {
                action: "goal.add",
                subject: "goals",
                detail,
            },
        )?;
        self.emit(0, 0, "state", json!({"goals": org}));
        Ok(json!({"ok": true, "goal": g.json()}))
    }

    /// A goal changed in place: its file is written again. Its tasks keep the notes they were given.
    pub fn change_goal(&self, org: &str, id: &str, body: &Value) -> R<Value> {
        let id = goal_id(id)?;
        let _one = lock(&SAVING_ORG_FILES);
        let (root, dir) = places(org)?;
        let file = dir.join(format!("{id}.md"));
        let before = std::fs::read_to_string(&file).map_err(|_| not_found("goal", id))?;
        let g = Goal::from_json(id, body);
        g.check().map_err(|why| no(400, why))?;
        if before == g.render() {
            return Ok(json!({"ok": true, "goal": g.json(), "same": true}));
        }
        goals::save(&dir, &g).map_err(|why| no(500, why))?;
        let mut detail = g.json();
        detail["file"] = json!(inside(&root, &file));
        detail["org"] = json!(org);
        self.record_written(
            &file,
            Some(&before),
            FileEntry {
                action: "goal.change",
                subject: "goals",
                detail,
            },
        )?;
        self.emit(0, 0, "state", json!({"goals": org}));
        Ok(json!({"ok": true, "goal": g.json()}))
    }

    /// A goal taken away: its file is removed, and the record keeps what it said. Its tasks keep its name.
    pub fn remove_goal(&self, org: &str, id: &str) -> R<Value> {
        let id = goal_id(id)?;
        let _one = lock(&SAVING_ORG_FILES);
        let (root, dir) = places(org)?;
        let file = dir.join(format!("{id}.md"));
        let before = std::fs::read_to_string(&file).map_err(|_| not_found("goal", id))?;
        let detail = json!({"id": id, "org": org, "file": inside(&root, &file), "text": before});
        self.remove_recorded(
            &[&file],
            FileEntry {
                action: "goal.remove",
                subject: "goals",
                detail,
            },
            cannot_remove,
        )?;
        self.emit(0, 0, "state", json!({"goals": org}));
        Ok(json!({"ok": true}))
    }

    /// Put a task in a goal of its organization (`{"goal": "ID"}`), or take it out of the one it is in
    /// (`{"goal": ""}`). The task keeps the goal's notes as they are now; its agent is told them from its next
    /// turn. A quick chat belongs to no goal.
    pub fn set_task_goal(&self, task_id: i64, body: &Value) -> R<Value> {
        let task = self.task(task_id)?;
        if self.is_chat(task_id) {
            return Err(no(
                400,
                "a quick chat belongs to no goal: make it a task first",
            ));
        }
        if task.state == TaskState::Discarded.as_str() {
            return Err(no(409, "the task was discarded"));
        }
        let Some(want) = body["goal"].as_str().map(str::trim) else {
            return Err(no(
                400,
                "goal is the id of a goal, or empty to take the task out of its goal",
            ));
        };
        let org = self.org_of_task(task_id);
        let (id, name, notes) = if want.is_empty() {
            (String::new(), String::new(), String::new())
        } else {
            let g = goal_for_task(&org, want)?;
            (g.id, g.name, g.notes)
        };
        if id == task.goal && notes == task.goal_notes && name == task.goal_name {
            return Ok(json!({"ok": true, "same": true}));
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET goal = ?1, goal_name = ?2, goal_notes = ?3 WHERE id = ?4",
                params![id, name, notes, task_id],
            )
        })?;
        let mut detail = json!({"goal": id, "org": org, "was": task.goal});
        if !name.is_empty() {
            detail["name"] = json!(name);
        }
        if !notes.is_empty() {
            // What its agent will be told, in full.
            detail["notes"] = json!(notes);
        }
        if let Err(e) = self.rec("person", "task.goal", &subject(task_id), detail) {
            // A change that is not in the record is not made.
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET goal = ?1, goal_name = ?2, goal_notes = ?3 WHERE id = ?4",
                    params![task.goal, task.goal_name, task.goal_notes, task_id],
                )
            });
            return Err(no(500, e));
        }
        self.emit(task_id, 0, "state", json!({"goal": id}));
        Ok(json!({"ok": true, "goal": id}))
    }
}
