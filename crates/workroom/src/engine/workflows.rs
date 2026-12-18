//! Workflows, from the page's side: an organization's workflow files listed, read, written and removed; which
//! workflow a task is on and which step it is in; a person's move of a task; and a project's board.
//!
//! The files are the workflows (`crate::workflows`). The engine keeps of them only what a task was made with:
//! the task's row holds the workflow's id and the SHA-256 of its file as it was then, and `workflow_versions`
//! holds that file's text and parsed form under the hash. A task follows that version to its end, so a file that
//! is changed, broken or deleted afterwards changes nothing for it.
//!
//! Nothing here runs a workflow: `actions/` does. A task's step changes in three ways: by a person's move
//! (`move_task`), which is written to the record as `task.move`; by an action of its workflow (`actions.rs`),
//! which is written as `task.move` by the workflow; and, for a task on the built-in workflow, by following the
//! task's state (`follow_builtin`), which is what a person did with the task and is in the record as that.

use serde_json::{json, Value};

use super::agents_page::SAVING_ORG_FILES;
use super::orgs::{root, usable};
use super::*;
use crate::workflows::{self, Listed, Said, BUILTIN};

fn said_json(said: &[Said]) -> Value {
    said.iter().map(Said::json).collect()
}

/// A refusal that says everything that is wrong with a text, each with its line.
fn refused(said: &[Said]) -> Refusal {
    let lines: Vec<String> = said.iter().take(10).map(Said::line_text).collect();
    no(400, format!("not saved: {}", lines.join("; ")))
}

use super::org_files::{cannot_remove, inside, FileEntry};

fn subject_of(org: &str, id: &str) -> String {
    format!("workflow/{org}/{id}")
}

/// A workflow's id as a request names it. One that cannot be an id is not found, whatever it would lead to as
/// a path.
fn workflow_id(id: &str) -> R<&str> {
    if workflows::word_ok(id) {
        Ok(id)
    } else {
        Err(not_found("workflow", id))
    }
}

/// One workflow for a list: what it says, or what is wrong with it.
fn listed_json(l: &Listed) -> Value {
    let mut v = json!({
        "id": l.id,
        "builtin": l.builtin(),
        "file": l.file.as_ref().map(|f| f.display().to_string()),
        "sha": l.sha,
    });
    match &l.read {
        Ok(p) => {
            v["ok"] = json!(true);
            v["name"] = json!(p.workflow.name);
            v["about"] = json!(p.workflow.about);
            v["start"] = json!(p.workflow.start);
            v["steps"] = json!(p.workflow.steps.len());
            v["warnings"] = said_json(&p.warnings);
        }
        Err(wrong) => {
            v["ok"] = json!(false);
            v["problem"] = json!(workflows::first(wrong));
            v["problems"] = said_json(wrong);
        }
    }
    v
}

/// The steps of a stored version as a board has them: by category in the fixed order, then in the file's order.
pub(super) fn board_steps(parsed: &Value) -> Vec<Value> {
    let mut steps: Vec<Value> = parsed["steps"].as_array().cloned().unwrap_or_default();
    steps.sort_by_key(|s| workflows::category_rank(s["category"].as_str().unwrap_or("")));
    steps
}

pub(super) fn step_of<'a>(parsed: &'a Value, id: &str) -> Option<&'a Value> {
    parsed["steps"].as_array()?.iter().find(|s| s["id"] == id)
}

/// A task's count of visits to each step, from its row.
pub(super) fn visits_of(task: &Value) -> Value {
    task["visits"]
        .as_str()
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

/// Keep a task on the built-in workflow in the step its state gives it. Called with every change of a task's
/// state; a task on a workflow of the person's own is left where it is.
pub(super) fn follow_builtin(c: &Connection, task_id: i64, state: TaskState) -> Result<(), String> {
    let Some(task) = db::one(
        c,
        "SELECT workflow, step, visits FROM tasks WHERE id = ?1",
        params![task_id],
    )?
    else {
        return Ok(());
    };
    let to = state.step();
    if task["workflow"] != BUILTIN || task["step"] == to {
        return Ok(());
    }
    let mut visits = visits_of(&task);
    visits[to] = json!(visits[to].as_i64().unwrap_or(0) + 1);
    db::exec(
        c,
        "UPDATE tasks SET step = ?1, visits = ?2 WHERE id = ?3",
        params![to, visits.to_string(), task_id],
    )
    .map(|_| ())
}

/// The step an item of a workflow of the person's own goes back to when a message reopens it from the final step
/// `from`: where that step's `reopen` word leads, when the file gives it one (as `simple` does); else the last step
/// the item was in where work is done, an `active` step whose agent may change the work (`been` is the steps it
/// came to, oldest first); else the first such step in the file. None where the workflow has no such step. A
/// review or a check is never assumed: the item goes where its own workflow does its work, and on from there.
pub(super) fn reopen_step(parsed: &Value, from: &str, been: &[String]) -> Option<String> {
    let works = |s: &Value| {
        s["category"] == "active"
            && s["access"] != workflows::ACCESS_READ
            && s["final"] != json!(true)
    };
    let said = step_of(parsed, from)
        .and_then(|s| s["outcomes"]["reopen"].as_str())
        .and_then(|to| step_of(parsed, to))
        .filter(|s| s["final"] != json!(true));
    said.or_else(|| {
        been.iter()
            .rev()
            .filter_map(|id| step_of(parsed, id))
            .find(|s| works(s))
    })
    .or_else(|| parsed["steps"].as_array()?.iter().find(|s| works(s)))
    .and_then(|s| s["id"].as_str())
    .map(str::to_string)
}

/// What a new task is put on.
pub(super) struct Placed {
    pub id: String,
    pub sha: String,
    pub step: String,
    pub visits: String,
}

impl Engine {
    /// The workflow a project names for its new tasks, when it names one.
    fn workflow_named_by(&self, project: &Value) -> Option<String> {
        self.agents()
            .workflows
            .get(project["path"].as_str().unwrap_or(""))
            .cloned()
    }

    /// The workflow a new task of a project gets where the task names none: the project's own, else its
    /// organization's `default.yaml`, else the built-in one.
    fn default_workflow(&self, project: &Value, org: &str) -> String {
        self.workflow_named_by(project).unwrap_or_else(|| {
            crate::orgs::root()
                .map_or(BUILTIN, |root| workflows::default_of(&root, org))
                .to_string()
        })
    }

    /// One workflow of an organization as its file is now. The built-in one needs no settings folder.
    pub(super) fn load_workflow(&self, org: &str, id: &str) -> Option<Listed> {
        match crate::orgs::root() {
            Some(root) => {
                let l = workflows::load(&root, org, id);
                if let Some(l) = &l {
                    self.file_seen(&root, org, l);
                }
                l
            }
            None => workflows::load(Path::new(""), org, BUILTIN).filter(|_| id == BUILTIN),
        }
    }

    /// The version of a workflow file that Workroom wrote itself, or wrote to the record: a later look at the
    /// same file finds nothing new. None: the file is gone.
    fn file_kept(&self, org: &str, id: &str, sha: Option<&str>) {
        let _ = self.db(|c| match sha {
            Some(sha) => db::exec(
                c,
                "INSERT INTO workflow_files (org, id, sha, seen_ts) VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT (org, id) DO UPDATE SET sha = ?3, seen_ts = ?4",
                params![org, id, sha, now()],
            ),
            None => db::exec(
                c,
                "DELETE FROM workflow_files WHERE org = ?1 AND id = ?2",
                params![org, id],
            ),
        });
    }

    /// A workflow file was read. When it is not the version Workroom last saw (someone changed it in an editor,
    /// or put it there), its text is written to the record as `workflow.change` by `file`, once: every version a
    /// task can be made on is in the record, whoever wrote it. No watcher looks for changes: this is asked where
    /// a file is read anyway (a list, a view, a new task, a schedule's look at the clock).
    pub(super) fn file_seen(&self, root: &Path, org: &str, l: &Listed) {
        let Some(file) = &l.file else {
            return;
        };
        let known = |c: &Connection| {
            db::one(
                c,
                "SELECT sha FROM workflow_files WHERE org = ?1 AND id = ?2",
                params![org, l.id],
            )
        };
        // Most looks find nothing new, and take no lock.
        let same = |row: &Option<Value>| row.as_ref().is_some_and(|r| r["sha"] == l.sha.as_str());
        if self.db(known).is_ok_and(|row| same(&row)) {
            return;
        }
        // The lock a change through the API is written under: its file is not taken for a hand's work between
        // the write and the record.
        let _one = lock(&SAVING_ORG_FILES);
        let Ok(row) = self.db(known) else {
            return;
        };
        // Read again under the lock: the look that brought us here may be older than a change through the API.
        let now_sha = std::fs::read_to_string(file).map(|t| ledger::hex::sha256_hex(&t));
        if same(&row) || now_sha.as_deref().ok() != Some(l.sha.as_str()) {
            return;
        }
        let mut detail = json!({
            "org": org, "id": l.id, "file": inside(root, file), "sha": l.sha, "text": l.text,
            "usable": l.read.is_ok(), "principal": "file",
            "was": row.as_ref().map(|r| r["sha"].clone()),
        });
        if let Err(wrong) = &l.read {
            detail["problem"] = json!(workflows::first(wrong));
        }
        // Kept only once it is in the record: a record that could not be written is tried again at the next look.
        if self
            .rec("file", "workflow.change", &subject_of(org, &l.id), detail)
            .is_ok()
        {
            self.file_kept(org, &l.id, Some(&l.sha));
        }
    }

    /// Keep a version of a workflow under its hash, when it is not kept already.
    fn keep_version(&self, l: &Listed) -> R<()> {
        let parsed = l.usable().map_err(|why| no(409, why))?.json().to_string();
        self.db(|c| {
            db::exec(
                c,
                "INSERT OR IGNORE INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![l.sha, l.id, l.text, parsed, now()],
            )
        })?;
        Ok(())
    }

    /// The parsed form of a kept version.
    /// Does the step the task is in give an agent the work to read only (`access: read`)? A task on the built-in
    /// workflow, and a step that does not say, lets its agent change the work. When the task's own workflow
    /// cannot be read the question has no answer, and no turn starts on a guess.
    pub(super) fn step_reads(&self, task: &Value) -> R<bool> {
        if matches!(task["workflow"].as_str(), None | Some("") | Some(BUILTIN)) {
            return Ok(false);
        }
        let parsed = self.version(task["workflow_sha"].as_str().unwrap_or(""))?;
        Ok(step_of(&parsed, task["step"].as_str().unwrap_or(""))
            .is_some_and(|s| s["access"] == crate::workflows::ACCESS_READ))
    }

    pub(super) fn version(&self, sha: &str) -> R<Value> {
        let row = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT parsed FROM workflow_versions WHERE sha = ?1",
                    params![sha],
                )
            })?
            .ok_or_else(|| {
                no(
                    500,
                    format!("the workflow version {sha} is not in the database"),
                )
            })?;
        serde_json::from_str(row["parsed"].as_str().unwrap_or("")).map_err(|e| {
            no(
                500,
                format!("the workflow version {sha} cannot be read: {e}"),
            )
        })
    }

    /// Where a new task starts: on the workflow it names, else its project's default, as the file is now. A
    /// workflow that is not there or cannot be used refuses the task; it is never made on another one. A quick
    /// chat is on the built-in workflow.
    pub(super) fn place_new_task(
        &self,
        project: &Value,
        org: &str,
        named: Option<&str>,
        chat: bool,
        step: Option<&str>,
    ) -> R<Placed> {
        let id = match named {
            _ if chat => BUILTIN.to_string(),
            Some(id) => id.to_string(),
            None => self.default_workflow(project, org),
        };
        let how = if named.is_some() {
            "name another, or none"
        } else if self.workflow_named_by(project).is_some() {
            "this project names it: mend the file, or name another (workroom config project DIR set workflow ID)"
        } else {
            "it is this organization's default.yaml: mend the file, or name another workflow for the task"
        };
        let l = self
            .load_workflow(org, &id)
            .filter(|_| workflows::word_ok(&id))
            .ok_or_else(|| {
                no(
                    400,
                    format!("the organization {org:?} has no workflow {id:?}: {how}"),
                )
            })?;
        let w = l.usable().map_err(|why| {
            no(
                400,
                format!("the workflow {id:?} cannot be used: {why}. {how}"),
            )
        })?;
        // The step it is made in: the workflow's start, or one the maker names that an item may be moved into.
        let step = match step {
            None => w.start.clone(),
            Some(to) => match w.steps.iter().find(|s| s.id == to) {
                Some(s) if s.manual && !s.is_final() => to.to_string(),
                Some(_) => {
                    return Err(no(
                        400,
                        format!("an item cannot be made in the step {to:?} of {id:?}: it ends the work or only the workflow's own moves lead to it"),
                    ))
                }
                None => {
                    return Err(no(
                        400,
                        format!("the workflow {id:?} has no step {to:?}"),
                    ))
                }
            },
        };
        self.keep_version(&l)?;
        Ok(Placed {
            id,
            sha: l.sha,
            visits: json!({ step.as_str(): 1 }).to_string(),
            step,
        })
    }

    /// The person's projects of an organization that name a workflow, by their ids.
    fn projects_naming(&self, org: &str, id: &str) -> R<Vec<Value>> {
        let all = self.db(|c| db::rows(c, "SELECT * FROM projects ORDER BY id", []))?;
        Ok(all
            .into_iter()
            .filter(|p| {
                p["kind"] != chats::CHATS
                    && self.org_of_project(p) == org
                    && self.workflow_named_by(p).as_deref() == Some(id)
            })
            .collect())
    }

    /// Every workflow of an organization as its files are now, the built-in one first.
    pub fn workflows_view(&self, org: &str) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let default = workflows::default_of(&root, org);
        let all = workflows::list(&root, org);
        for l in &all {
            self.file_seen(&root, org, l);
        }
        let listed: Vec<Value> = all
            .iter()
            .map(|l| {
                let mut v = listed_json(l);
                // The built-in one is never the file of its name.
                v["default"] = json!(l.id == default && (l.builtin() || l.id != BUILTIN));
                v
            })
            .collect();
        Ok(json!({
            "org": org,
            "folder": workflows::folder_of(&root, org).display().to_string(),
            "default": default,
            "categories": workflows::CATEGORIES,
            "workflows": listed,
        }))
    }

    /// One workflow: its text as it is, what it says, its arrows and its layout. One whose file is wrong is shown
    /// with its text and what is wrong, so it can be mended here.
    pub fn workflow_view(&self, org: &str, id: &str) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let id = workflow_id(id)?;
        let l = workflows::load(&root, org, id).ok_or_else(|| not_found("workflow", id))?;
        self.file_seen(&root, org, &l);
        let mut v = listed_json(&l);
        v["org"] = json!(org);
        v["text"] = json!(l.text);
        v["default"] = json!(workflows::default_of(&root, org) == id);
        v["projects"] = json!(self
            .projects_naming(org, id)?
            .iter()
            .map(|p| p["id"].clone())
            .collect::<Vec<_>>());
        match &l.read {
            Ok(p) => {
                let (positions, problem) = workflows::read_layout(&root, org, &p.workflow);
                v["workflow"] = p.workflow.json();
                v["edges"] = p.workflow.edges_json();
                v["layout"] = json!({"schema": 1, "positions": workflows::positions_json(&positions), "problem": problem});
            }
            Err(_) => {
                v["workflow"] = Value::Null;
                v["edges"] = json!([]);
                v["layout"] = json!({"schema": 1, "positions": {}, "problem": null});
            }
        }
        Ok(v)
    }

    /// A new workflow from its text. Its id is the `id` the text has (or the one given, which the text must
    /// then have). With `"check": true` the text is read and nothing is written: the answer says what a file
    /// with it would be.
    pub fn add_workflow(&self, org: &str, body: &Value) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let text = body["text"]
            .as_str()
            .ok_or_else(|| no(400, "send the workflow's text as {\"text\": \"...\"}"))?;
        let id = match body["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => id.to_string(),
            None => text
                .lines()
                .find_map(|l| l.strip_prefix("id:"))
                .map(|rest| {
                    let rest = rest.split(" #").next().unwrap_or("").trim();
                    rest.trim_matches(|c| c == '"' || c == '\'').to_string()
                })
                .unwrap_or_default(),
        };
        if body["check"] == json!(true) {
            let read = workflows::parse(&id, text).and_then(|mut p| {
                let (wrong, warn) = workflows::check_in(&root, org, &p.workflow);
                if wrong.is_empty() {
                    p.warnings.extend(warn);
                    Ok(p)
                } else {
                    Err(wrong)
                }
            });
            return Ok(match read {
                Ok(p) => json!({
                    "ok": true, "written": false, "id": id, "sha": ledger::hex::sha256_hex(text),
                    "workflow": p.workflow.json(), "edges": p.workflow.edges_json(), "warnings": said_json(&p.warnings),
                }),
                Err(wrong) => json!({
                    "ok": false, "written": false, "id": id,
                    "problem": workflows::first(&wrong), "problems": said_json(&wrong),
                }),
            });
        }
        if id.is_empty() {
            // The text says what is wrong with it, the missing id included.
            return Err(match workflows::parse("", text) {
                Err(wrong) => refused(&wrong),
                Ok(_) => no(400, "not saved: the text has no id"),
            });
        }
        let _one = lock(&SAVING_ORG_FILES);
        // Looked at again under the lock an organization is removed under.
        usable(org)?;
        if id != BUILTIN && workflows::word_ok(&id) && workflows::file_of(&root, org, &id).exists()
        {
            return Err(no(
                409,
                format!(
                    "there is a workflow {id:?} already: change it, or give this one another id"
                ),
            ));
        }
        let (file, parsed) = workflows::save(&root, org, &id, text).map_err(|w| refused(&w))?;
        let sha = ledger::hex::sha256_hex(text);
        let detail = json!({"org": org, "id": id, "name": parsed.workflow.name, "file": inside(&root, &file), "sha": sha, "text": text});
        self.record_written(
            &file,
            None,
            FileEntry {
                action: "workflow.add",
                subject: &subject_of(org, &id),
                detail,
            },
        )?;
        self.file_kept(org, &id, Some(&sha));
        self.emit(0, 0, "state", json!({"workflow": id, "org": org}));
        Ok(
            json!({"ok": true, "id": id, "sha": sha, "workflow": parsed.workflow.json(), "edges": parsed.workflow.edges_json(),
                "warnings": said_json(&parsed.warnings)}),
        )
    }

    /// A workflow's text replaced. The new text is read first, and written exactly as it was sent. Tasks made
    /// before keep the version they were made with. With `base_sha`, refused when the file is another version
    /// by now: someone changed it meanwhile.
    pub fn change_workflow(&self, org: &str, id: &str, body: &Value) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let id = workflow_id(id)?;
        if id == BUILTIN {
            return Err(no(
                409,
                "simple is the built-in workflow and is not changed: make one of your own (default.yaml is what new tasks get)",
            ));
        }
        let text = body["text"]
            .as_str()
            .ok_or_else(|| no(400, "send the workflow's text as {\"text\": \"...\"}"))?;
        let _one = lock(&SAVING_ORG_FILES);
        // Looked at again under the lock an organization is removed under.
        usable(org)?;
        let file = workflows::file_of(&root, org, id);
        let before = std::fs::read_to_string(&file).map_err(|_| not_found("workflow", id))?;
        let was = ledger::hex::sha256_hex(&before);
        if body["base_sha"].as_str().is_some_and(|base| base != was) {
            return Err(no(
                409,
                "not saved: the file was changed since you read it. Read it again, then change it.",
            ));
        }
        let sha = ledger::hex::sha256_hex(text);
        if before == text {
            return Ok(json!({"ok": true, "id": id, "sha": sha, "same": true}));
        }
        let (_, parsed) = workflows::save(&root, org, id, text).map_err(|w| refused(&w))?;
        let detail = json!({"org": org, "id": id, "name": parsed.workflow.name, "file": inside(&root, &file), "sha": sha, "was": was, "text": text});
        self.record_written(
            &file,
            Some(&before),
            FileEntry {
                action: "workflow.change",
                subject: &subject_of(org, id),
                detail,
            },
        )?;
        self.file_kept(org, id, Some(&sha));
        self.emit(0, 0, "state", json!({"workflow": id, "org": org}));
        Ok(
            json!({"ok": true, "id": id, "sha": sha, "workflow": parsed.workflow.json(), "edges": parsed.workflow.edges_json(),
                "warnings": said_json(&parsed.warnings),
                "said": "New tasks get this version. Tasks made before keep the one they were made with."}),
        )
    }

    /// Where the person put the boxes: written to the side file, whole. It changes nothing but the drawing.
    pub fn set_workflow_layout(&self, org: &str, id: &str, body: &Value) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let id = workflow_id(id)?;
        let l = workflows::load(&root, org, id).ok_or_else(|| not_found("workflow", id))?;
        let w = l.usable().map_err(|why| {
            no(
                409,
                format!("the workflow {id:?} cannot be used, so it has no boxes to place: {why}"),
            )
        })?;
        let positions =
            workflows::positions_of(w, &body["positions"]).map_err(|why| no(400, why))?;
        let _one = lock(&SAVING_ORG_FILES);
        // Looked at again under the lock an organization is removed under.
        usable(org)?;
        let file = workflows::layout_file(&root, org, id);
        let before = std::fs::read_to_string(&file).ok();
        workflows::write_layout(&root, org, id, &positions).map_err(|why| no(500, why))?;
        let detail = json!({"org": org, "id": id, "file": inside(&root, &file), "positions": workflows::positions_json(&positions)});
        self.record_written(
            &file,
            before.as_deref(),
            FileEntry {
                action: "workflow.layout",
                subject: &subject_of(org, id),
                detail,
            },
        )?;
        Ok(
            json!({"ok": true, "layout": {"schema": 1, "positions": workflows::positions_json(&positions), "problem": null}}),
        )
    }

    /// A workflow taken away: its file and its layout are removed, and the record keeps the file's text. Refused
    /// while a project names it. Tasks that are on it keep their version and go on.
    pub fn remove_workflow(&self, org: &str, id: &str) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let id = workflow_id(id)?;
        if id == BUILTIN {
            return Err(no(
                409,
                "simple is the built-in workflow and is not removed",
            ));
        }
        let _one = lock(&SAVING_ORG_FILES);
        // Looked at again under the lock an organization is removed under.
        usable(org)?;
        let file = workflows::file_of(&root, org, id);
        // One whose text is wrong can still be removed: only a file that is not there is not found.
        let text = std::fs::read_to_string(&file).map_err(|_| not_found("workflow", id))?;
        let using = self.projects_naming(org, id)?;
        if !using.is_empty() {
            let names: Vec<&str> = using
                .iter()
                .map(|p| p["name"].as_str().unwrap_or(""))
                .collect();
            return Err(no(
                409,
                format!(
                    "the workflow {id:?} is what new tasks of {} get: {}. Name another for each first (workroom config project DIR set workflow ID, or unset workflow)",
                    if names.len() == 1 { "a project" } else { "projects" },
                    names.join(", ")
                ),
            ));
        }
        let layout = workflows::layout_file(&root, org, id);
        let detail = json!({
            "org": org, "id": id, "file": inside(&root, &file), "sha": ledger::hex::sha256_hex(&text), "text": text,
            "layout": std::fs::read_to_string(&layout).ok(),
        });
        self.remove_recorded(
            &[&file],
            FileEntry {
                action: "workflow.remove",
                subject: &subject_of(org, id),
                detail,
            },
            cannot_remove,
        )?;
        self.file_kept(org, id, None);
        let _ = std::fs::remove_file(&layout);
        let _ = std::fs::remove_dir(layout.parent().unwrap_or(&layout));
        self.emit(0, 0, "state", json!({"workflow": id, "org": org}));
        let on_it = self.db(|c| {
            db::one(
                c,
                "SELECT COUNT(*) AS n FROM tasks WHERE workflow = ?1 AND (org = ?2 OR (?2 = 'default' AND org = '')) \
                 AND state NOT IN ('merged', 'discarded')",
                params![id, org],
            )
        })?;
        let n = on_it.map_or(0, |r| r["n"].as_i64().unwrap_or(0));
        Ok(json!({
            "ok": true,
            "said": if n == 0 { String::new() } else {
                format!("{n} task{} made on it keep{} the version they were made with.", if n == 1 { "" } else { "s" }, if n == 1 { "s" } else { "" })
            },
        }))
    }

    /// Name the workflow a project's new tasks get (`workflow = "ID"` in the project's table of the settings
    /// file), or none, for its organization's default. Tasks made before keep theirs.
    pub fn set_project_workflow(self: &Arc<Self>, project_id: i64, workflow: &str) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if project["kind"] == chats::CHATS {
            return Err(no(400, "quick chats are on the built-in workflow"));
        }
        let dir = project["path"].as_str().unwrap_or("").to_string();
        let org = self.org_of_project(&project);
        let new = Some(workflow.trim()).filter(|w| !w.is_empty());
        if let Some(id) = new {
            usable(&org)?;
            let l = self
                .load_workflow(&org, id)
                .filter(|_| workflows::word_ok(id))
                .ok_or_else(|| {
                    bad_input(format!("the organization {org:?} has no workflow {id:?}"))
                })?;
            l.usable()
                .map_err(|why| no(409, format!("the workflow {id:?} cannot be used: {why}")))?;
        }
        // The organization's files first, then the settings file, as every change that needs both takes them: the
        // workflow is not removed, nor the project moved to another organization, between the look and the save.
        // Looked at again under them.
        let files = lock(&SAVING_ORG_FILES);
        let one = lock(&settings_page::SAVING_SETTINGS);
        let before = crate::settings::Settings::load().map_err(settings_page::unusable)?;
        let org = before.project_org(&dir);
        if let Some(id) = new {
            usable(&org)?;
            workflows::named_usable(&root()?, &org, id).map_err(|why| no(409, why))?;
        }
        let was = before.project_workflow(&dir);
        if was.as_deref() == new {
            drop((one, files));
            return self.project_settings_view(project_id);
        }
        let mut after = before.clone();
        after.put_project_workflow(&dir, new);
        self.save_settings(
            &before,
            &after,
            settings_page::SettingsChange {
                check_key: None,
                action: "project.workflow",
                subject: &format!("project/{project_id}"),
                detail: json!({"project": dir, "org": org, "workflow": new, "was": was}),
            },
        )?;
        drop((one, files));
        self.emit(0, 0, "state", json!({"project": project_id}));
        let mut view = self.project_settings_view(project_id)?;
        view["said"] = json!(format!(
            "New tasks of this project get the workflow {:?}. Tasks made before keep the one they were made with.",
            self.default_workflow(&project, &org)
        ));
        Ok(view)
    }

    /// What a project's settings view says of its workflow: the one it names, and the one its new tasks get.
    pub(super) fn project_workflow_view(&self, project: &Value) -> (Option<String>, String) {
        let org = self.org_of_project(project);
        (
            self.workflow_named_by(project),
            self.default_workflow(project, &org),
        )
    }

    /// A person moves a task to a step of its workflow, as its version of the workflow has it. The step's
    /// `enter` actions then run (`actions.rs`). Refused while the workflow is acting on the task. With
    /// `"again": true` the step is the one the task is in, and it is entered again: how a person runs a step
    /// once more whose agent could not start or whose command failed, with the step's own prompt and actions,
    /// which a message to the item does not set off.
    pub fn move_task(&self, task_id: i64, body: &Value) -> R<Value> {
        let claim = self.flow_claim(task_id)?;
        let moved = self.move_task_claimed(task_id, body);
        match &moved {
            // The task has come into a step: what that step says happens then, happens.
            Ok(v) if v["same"] != json!(true) => {
                self.flow_arrived(claim, actions::Cause::person("move"))
            }
            _ => drop(claim),
        }
        moved
    }

    fn move_task_claimed(&self, task_id: i64, body: &Value) -> R<Value> {
        let to = body["step"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| no(400, "say which step: {\"step\": \"ID\"}"))?
            .to_string();
        self.not_for_a_chat(task_id, "move on a board")?;
        // The same lock a turn starts under: no turn of this task starts while it is being moved.
        let _one_at_a_time = lock(&self.starting);
        let task = self.row("tasks", task_id)?;
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let (workflow, sha, from, state) = (
            text("workflow"),
            text("workflow_sha"),
            text("step"),
            text("state"),
        );
        let parsed = self.version(&sha)?;
        let step = step_of(&parsed, &to).ok_or_else(|| {
            let have: Vec<&str> = parsed["steps"]
                .as_array()
                .map(|s| s.iter().filter_map(|s| s["id"].as_str()).collect())
                .unwrap_or_default();
            no(
                400,
                format!(
                    "the workflow {workflow:?}, as this task follows it, has no step {to:?} (it has {})",
                    have.join(", ")
                ),
            )
        })?;
        let again = match &body["again"] {
            Value::Null | Value::Bool(false) => false,
            Value::Bool(true) => true,
            _ => return Err(no(400, "again is true or false")),
        };
        // A note in the person's words, for the next agent started on the item: optional.
        let message = actions::person_message(
            body,
            "a move",
            "{\"step\": \"ID\", \"message\": \"a note for the agent\"}",
        )?;
        if again && from != to {
            return Err(no(
                400,
                format!("again runs the step the task is in ({from:?}) once more; to go to {to:?}, leave again out"),
            ));
        }
        if from == to && !again {
            return Ok(json!({"ok": true, "same": true, "step": to}));
        }
        // An item that came from outside and was not let in has not run its step: running it "again" would run
        // it for the first time, on a stranger's text, without the person's letting it in.
        if again && actions::Flow::of(&task).waiting_for_person() == "held" {
            return Err(no(
                409,
                "this item came from outside and waits to be let in: Let it in runs its step",
            ));
        }
        if workflow == BUILTIN {
            return Err(no(
                409,
                "this task is on the built-in workflow, whose steps follow the task: start it, merge it, discard it, or \
                 send a follow-up to reopen it. A workflow of your own has steps you move a task between by hand",
            ));
        }
        // A step that takes no task by hand is still run again where the task already is: it got there by itself.
        if step["manual"] == json!(false) && !again {
            return Err(no(
                409,
                format!(
                    "the step {to:?} takes no task moved by hand (manual: false in the workflow)"
                ),
            ));
        }
        let leaves_final = step_of(&parsed, &from).is_some_and(|s| s["final"] == json!(true));
        if leaves_final && TaskState::parse(&state).is_some_and(TaskState::closed) {
            return Err(no(
                409,
                format!(
                    "this task is {state}, and stays in its last step: send it a follow-up, which reopens it, then move it"
                ),
            ));
        }
        if self.running_session(task_id)?.is_some() {
            return Err(no(
                409,
                "a turn is running in this task; wait for it or stop it first",
            ));
        }
        // A step that starts its agent on entering is refused before the task moves while "Before you start" waits
        // to be read, as a start by hand is: the page then shows it, and the task is not left flagged in a step whose
        // agent could not start.
        if actions::starts_on_enter(step) {
            self.require_consent()?;
        }
        let mut visits = visits_of(&task);
        let count = visits[to.as_str()].as_i64().unwrap_or(0) + 1;
        visits[to.as_str()] = json!(count);
        let mut detail = json!({"from": from, "to": to, "again": again, "workflow": workflow, "workflow_sha": sha,
            "visits": count, "category": step["category"], "head": super::actions::head_of_task(&task)});
        if !message.is_empty() {
            detail["message"] = json!(message);
        }
        // The record first: a move that is not in it does not happen.
        self.rec("person", "task.move", &subject(task_id), detail)
        .map_err(|e| {
            no(
                500,
                format!("the move could not be written to the record ({e}), so the task was not moved"),
            )
        })?;
        // A person's move ends a wait: the task is where they put it.
        let flow = actions::Flow::of(&task).rested().text();
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET step = ?1, visits = ?2, flow = ?3 WHERE id = ?4",
                params![to, visits.to_string(), flow, task_id],
            )
        })?;
        let name = |id: &str| {
            step_of(&parsed, id)
                .and_then(|s| s["name"].as_str())
                .unwrap_or(id)
                .to_string()
        };
        // Kept with the item until an agent is started on it, as a chosen outcome's message is: that agent is told
        // where the person put the item and why, whichever step starts it. A move with no note replaces an older
        // one, as a chosen outcome with no message does: it would be about a place the item has left.
        let how = if again {
            format!("ran the step {:?} again", name(&to))
        } else {
            format!("moved the item from {:?} to {:?}", name(&from), name(&to))
        };
        self.flow_keep(
            task_id,
            "choice",
            &if message.is_empty() {
                json!({})
            } else {
                json!({"moved": how, "message": message, "from": from, "to": to, "ts": now()})
            },
        );
        let said = if again {
            format!("{} started again by a person", name(&to))
        } else {
            format!("Moved from {} to {} by a person", name(&from), name(&to))
        };
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": if message.is_empty() { format!("{said}.") } else { format!("{said}: {message}") },
                "moved": {"from": from, "to": to, "again": again, "message": message}}),
        );
        self.emit(
            task_id,
            0,
            "state",
            json!({"state": state, "note": task["note"], "step": to}),
        );
        self.messages_to_ended(task_id);
        Ok(
            json!({"ok": true, "step": to, "from": from, "again": again, "visits": count, "message": message,
                "task": self.row("tasks", task_id)?}),
        )
    }

    /// The moves an item made, oldest first, as its conversation says each: `from`, `to` and `by`.
    fn moves_of(&self, task_id: i64) -> Vec<Value> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' AND data LIKE '%\"moved\"%' ORDER BY id",
                params![task_id],
            )
        })
        .unwrap_or_default()
        .iter()
        .filter_map(|r| serde_json::from_str::<Value>(r["data"].as_str()?).ok())
        .map(|d| d["moved"].clone())
        .filter(Value::is_object)
        .collect()
    }

    /// The steps an item came to, oldest first, as its conversation says each move.
    fn steps_been(&self, task_id: i64) -> Vec<String> {
        self.moves_of(task_id)
            .iter()
            .filter_map(|m| m["to"].as_str().map(str::to_string))
            .collect()
    }

    /// A message reopens an item that stands in a final step of a workflow of the person's own: it goes back to the
    /// step where its work is done (`reopen_step`), by the person's hand, as a move like any other in the record
    /// (`task.move`, `"by": "reopen"`). The step's `enter` list does not run: the message is the work, and goes to
    /// that step as a message does. Gives the step's name when the item moved. The caller holds `starting`.
    pub(super) fn reopen_in_workflow(&self, task_id: i64) -> R<Option<String>> {
        let task = self.row("tasks", task_id)?;
        if !Self::on_own_workflow(&task) {
            return Ok(None);
        }
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let (workflow, sha, from) = (text("workflow"), text("workflow_sha"), text("step"));
        let parsed = self.version(&sha)?;
        let Some(left) = step_of(&parsed, &from).filter(|s| s["final"] == json!(true)) else {
            return Ok(None);
        };
        // A choice kept on the way into the final step ("The person chose approve: ...") was about the round that
        // ended there: the next agent is not told it as if it were about the new work.
        self.flow_keep(task_id, "choice", &json!({}));
        let name = |s: &Value| {
            s["name"]
                .as_str()
                .filter(|n| !n.is_empty())
                .or(s["id"].as_str())
                .unwrap_or("")
                .to_string()
        };
        let Some(to) = reopen_step(&parsed, &from, &self.steps_been(task_id)) else {
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": format!("It stays in {}: its workflow has no step where work is done to go back to.", name(left))}),
            );
            return Ok(None);
        };
        let step = step_of(&parsed, &to).cloned().unwrap_or(Value::Null);
        let mut visits = visits_of(&task);
        let count = visits[to.as_str()].as_i64().unwrap_or(0) + 1;
        visits[to.as_str()] = json!(count);
        // The record first: a move that is not in it does not happen.
        self.rec(
            "person",
            "task.move",
            &subject(task_id),
            json!({"from": from, "to": to, "by": "reopen", "workflow": workflow, "workflow_sha": sha,
                "visits": count, "category": step["category"], "head": actions::head_of_task(&task)}),
        )
        .map_err(|e| {
            no(
                500,
                format!("the move could not be written to the record ({e}), so the item stays in {}", name(left)),
            )
        })?;
        let flow = actions::Flow::of(&task).rested().text();
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET step = ?1, visits = ?2, flow = ?3 WHERE id = ?4",
                params![to, visits.to_string(), flow, task_id],
            )
        })?;
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("Moved from {} back to {}, where its work is done: your message reopened it.", name(left), name(&step)),
                "moved": {"from": from, "to": to, "by": "reopen"}}),
        );
        Ok(Some(name(&step)))
    }

    /// A reopened item whose turn changed nothing is finished still (`nothing_since_merge`): it goes back to the final
    /// step its reopening took it from, as a move in the record (`"by": "unchanged"`), so that its step says what its
    /// state does. Nothing when its last move was not that reopening, or when that step is not a final one.
    pub(super) fn back_to_final(&self, task_id: i64) -> R<()> {
        let task = self.row("tasks", task_id)?;
        if !Self::on_own_workflow(&task) {
            return Ok(());
        }
        let Some(last) = self.moves_of(task_id).pop() else {
            return Ok(());
        };
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let (workflow, sha, now) = (text("workflow"), text("workflow_sha"), text("step"));
        let to = last["from"].as_str().unwrap_or("").to_string();
        if last["by"] != "reopen" || last["to"] != now.as_str() {
            return Ok(());
        }
        let parsed = self.version(&sha)?;
        let Some(step) = step_of(&parsed, &to).filter(|s| s["final"] == json!(true)) else {
            return Ok(());
        };
        let name = |s: Option<&Value>| {
            s.and_then(|s| {
                s["name"]
                    .as_str()
                    .filter(|n| !n.is_empty())
                    .or(s["id"].as_str())
            })
            .unwrap_or("")
            .to_string()
        };
        let mut visits = visits_of(&task);
        let count = visits[to.as_str()].as_i64().unwrap_or(0) + 1;
        visits[to.as_str()] = json!(count);
        self.rec(
            "person",
            "task.move",
            &subject(task_id),
            json!({"from": now, "to": to, "by": "unchanged", "workflow": workflow, "workflow_sha": sha,
                "visits": count, "category": step["category"], "head": actions::head_of_task(&task)}),
        )
        .map_err(|e| no(500, format!("the move could not be written to the record ({e})")))?;
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET step = ?1, visits = ?2 WHERE id = ?3",
                params![to, visits.to_string(), task_id],
            )
        })?;
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("Back in {} from {}: nothing changed since it was finished.", name(Some(step)), name(step_of(&parsed, &now))),
                "moved": {"from": now, "to": to, "by": "unchanged"}}),
        );
        Ok(())
    }

    /// A project's board: the steps of one workflow in the board's order, each with the project's tasks that are
    /// in it. The workflow is the one new tasks of the project get, or the one asked for; it is shown as its file
    /// is now, and when the file cannot be used, as the newest version a task of the project follows.
    pub fn board(&self, project_id: i64, workflow: Option<&str>) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if project["kind"] == chats::CHATS {
            return Err(no(400, "quick chats have no board"));
        }
        let org = self.org_of_project(&project);
        let default = self.default_workflow(&project, &org);
        let id = match workflow.map(str::trim).filter(|w| !w.is_empty()) {
            Some(id) => workflow_id(id)?.to_string(),
            None => default.clone(),
        };
        let tasks = self.db(|c| {
            db::rows(
                c,
                "SELECT id, title, state, note, org, workflow, workflow_sha, step, visits, named_agent, agent_name, created_ts, \
                 flow, parent_id, own_agent FROM tasks WHERE project_id = ?1 ORDER BY id",
                params![project_id],
            )
        })?;
        // A task from before organizations has none written, and is in the built-in one.
        let org_of = |t: &Value| match t["org"].as_str() {
            Some("") | None => crate::orgs::DEFAULT.to_string(),
            Some(o) => o.to_string(),
        };
        let here = |t: &Value| t["workflow"] == id.as_str() && org_of(t) == org;
        let now = self.load_workflow(&org, &id);
        let (sha, parsed, problem) = match now.as_ref().map(|l| (l, l.usable())) {
            Some((l, Ok(w))) => (l.sha.clone(), w.json(), None),
            other => {
                let why = match other {
                    Some((_, Err(ref why))) => format!("the workflow {id:?} cannot be used: {why}"),
                    _ => format!("the organization {org:?} has no workflow {id:?} any more"),
                };
                // The board of the tasks that are still on it, as the newest of them follows it.
                let Some(last) = tasks.iter().rev().find(|t| here(t)) else {
                    return Err(no(if other.is_some() { 409 } else { 404 }, why));
                };
                let sha = last["workflow_sha"].as_str().unwrap_or("").to_string();
                (sha.clone(), self.version(&sha)?, Some(why))
            }
        };
        let mut columns: Vec<Value> = board_steps(&parsed)
            .into_iter()
            .map(|s| {
                json!({"id": s["id"], "name": s["name"], "category": s["category"], "final": s["final"],
                    "manual": s["manual"], "agent": s["agent"], "tasks": []})
            })
            .collect();
        let mut strays = Vec::new();
        let mut elsewhere: BTreeMap<(String, String), i64> = BTreeMap::new();
        for t in &tasks {
            if !here(t) {
                *elsewhere
                    .entry((org_of(t), t["workflow"].as_str().unwrap_or("").to_string()))
                    .or_default() += 1;
                continue;
            }
            let mut card = t.clone();
            card["visits"] = visits_of(t);
            card["current"] = json!(t["workflow_sha"] == sha.as_str());
            // Whether it waits for the person and why, the words offered, and what the workflow does on it now.
            card["status"] = self.flow_status(t);
            // The card names the item's own agent; the one a step put on it is `agent_on`.
            actions::show_own_agent(&mut card);
            if let Some(o) = card.as_object_mut() {
                o.remove("flow");
                o.remove("own_agent");
            }
            match columns.iter_mut().find(|c| c["id"] == t["step"]) {
                Some(column) => {
                    if let Some(list) = column["tasks"].as_array_mut() {
                        list.push(card);
                    }
                }
                None => {
                    // Its step is not in this version: named as its own version has it.
                    let own = self.version(t["workflow_sha"].as_str().unwrap_or(""));
                    card["step_name"] = own
                        .ok()
                        .and_then(|v| {
                            step_of(&v, t["step"].as_str().unwrap_or("")).map(|s| s["name"].clone())
                        })
                        .unwrap_or(Value::Null);
                    strays.push(card);
                }
            }
        }
        Ok(json!({
            "project": project_id,
            "org": org,
            "workflow": {"id": id, "name": parsed["name"], "about": parsed["about"], "sha": sha, "start": parsed["start"],
                "builtin": id == BUILTIN, "default": id == default},
            "default": default,
            "problem": problem,
            "categories": workflows::CATEGORIES,
            "steps": columns,
            "strays": strays,
            "elsewhere": elsewhere.into_iter().map(|((org, workflow), tasks)| json!({"org": org, "workflow": workflow, "tasks": tasks})).collect::<Vec<_>>(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(stem: &str, text: &str) -> Value {
        crate::workflows::parse(stem, text).unwrap().workflow.json()
    }

    #[test]
    fn a_reopened_item_goes_back_to_where_its_work_is_done_as_its_workflow_has_it() {
        let text = include_str!("../../../../docs/examples/workflows/build-and-review.yaml");
        let p = parsed("build-and-review", text);
        let been = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // The step it last worked in before it finished, not the reviewer's, which only reads, nor the person's wait.
        assert_eq!(
            reopen_step(
                &p,
                "finished",
                &been(&["build", "review", "approval", "finished"])
            ),
            Some("build".into())
        );
        // With nothing known of its way, the first step where work is done.
        assert_eq!(reopen_step(&p, "finished", &[]), Some("build".into()));
        // A word of the final step's own says where it goes, as the built-in workflow's `reopen: doing` does.
        let said = text.replace(
            "  - id: finished\n    name: Done\n    category: done\n",
            "  - id: finished\n    name: Done\n    category: done\n    outcomes:\n      reopen: approval\n",
        );
        assert_ne!(said, text);
        assert_eq!(
            reopen_step(
                &parsed("build-and-review", &said),
                "finished",
                &been(&["build"])
            ),
            Some("approval".into())
        );
        let simple = parsed(BUILTIN, crate::workflows::BUILTIN_TEXT);
        assert_eq!(reopen_step(&simple, "done", &[]), Some("doing".into()));
        // A workflow with no step where work is done leaves it where it is.
        let waits = "schema: 1\nid: w\nname: W\nstart: a\nsteps:\n  - id: a\n    name: A\n    category: waiting\n    outcomes:\n      ok: b\n  - id: b\n    name: B\n    category: done\n";
        assert_eq!(
            reopen_step(&parsed("w", waits), "b", &been(&["a", "b"])),
            None
        );
    }
}
