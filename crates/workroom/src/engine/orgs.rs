//! Organizations, from the page's side: listed from their files, made, changed and removed; which one a project
//! and a task belong to; and the organization each record entry is written with.
//!
//! The files are the organization (`crate::orgs`). The engine keeps nothing of them but what a task was made
//! with: the task's row holds the organization's id, name and standing notes as they were then, so what a task's
//! author is told, and where its record entries are counted, cannot change under it.

use serde_json::{json, Value};

use super::agents_page::SAVING;
use super::*;
use crate::agent_files;
use crate::orgs::{self, Org, DEFAULT};

/// The settings folder, where the organizations are.
pub(super) fn root() -> R<PathBuf> {
    orgs::root().ok_or_else(|| {
        no(
            409,
            "no place for organizations: set HOME or WORKROOM_CONFIG",
        )
    })
}

/// An organization that can be used, as its files say it now. One that is not there is not found; one whose
/// `org.md` is wrong is refused with the reason.
pub(super) fn usable(id: &str) -> R<Org> {
    let root = match orgs::root() {
        Some(root) => root,
        // With no settings folder there is the built-in organization, with nothing written for it.
        None if id == DEFAULT => return Ok(Org::builtin()),
        None => return Err(root().unwrap_err()),
    };
    orgs::load(&root, id).map_err(|why| {
        let status = if why.starts_with("there is no") {
            404
        } else {
            409
        };
        no(status, why)
    })
}

/// The record's `file` for a problem: the file's place inside the settings folder, which names nothing of the
/// machine.
fn inside(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .into_owned()
}

impl Engine {
    /// The organization a project belongs to. The quick chats' own project is in the built-in one.
    pub(super) fn org_of_project(&self, project: &Value) -> String {
        if project["kind"] == chats::CHATS {
            return DEFAULT.into();
        }
        self.agents()
            .org_of(project["path"].as_str().unwrap_or(""))
            .to_string()
    }

    /// The organization a task was made in. A task from before there were organizations was made in the built-in
    /// one.
    pub(super) fn org_of_task(&self, task_id: i64) -> String {
        self.row("tasks", task_id)
            .ok()
            .and_then(|t| t["org"].as_str().map(str::to_string))
            .filter(|org| !org.is_empty())
            .unwrap_or_else(|| DEFAULT.into())
    }

    /// The organization an entry of the record belongs to, by what it is about: a task (its subject, or the task
    /// a decision names) or a project. An entry about the machine (its settings, its accounts, "Before you
    /// start") belongs to none.
    pub(super) fn org_of_subject(&self, subject: &str, detail: &LMap) -> Option<String> {
        let number = |text: &str| text.parse::<i64>().ok();
        if let Some(task) = subject.strip_prefix("task/").and_then(number) {
            return Some(self.org_of_task(task));
        }
        if let Some(project) = subject.strip_prefix("project/").and_then(number) {
            return self
                .row("projects", project)
                .ok()
                .map(|p| self.org_of_project(&p));
        }
        match detail.get("task") {
            Some(LValue::Int(task)) => number(task).map(|t| self.org_of_task(t)),
            _ => None,
        }
    }

    /// The named agents a task on a project can be started as: those of the project's organization.
    pub fn named_agents_of_project(&self, project_id: i64) -> R<Value> {
        let project = self.row("projects", project_id)?;
        self.named_agents(&self.org_of_project(&project))
    }

    /// The person's projects that are in an organization, by their ids.
    fn projects_in(&self, org: &str) -> R<Vec<Value>> {
        let all = self.db(|c| db::rows(c, "SELECT * FROM projects ORDER BY id", []))?;
        Ok(all
            .into_iter()
            .filter(|p| p["kind"] != chats::CHATS && self.org_of_project(p) == org)
            .collect())
    }

    /// Every organization as its files are now: what its `org.md` says, its named agents, the projects in it, and
    /// each file that is not used with what is wrong with it.
    pub fn orgs_view(&self) -> R<Value> {
        let root = root()?;
        let here = self.agents();
        let mut out = Vec::new();
        for l in orgs::list(&root) {
            let mut problems: Vec<Value> = Vec::new();
            let mut v = match &l.org {
                Ok(org) => {
                    let mut v = org.json();
                    v["ok"] = json!(true);
                    v
                }
                Err(why) => {
                    problems.push(
                        json!({"file": inside(&root, &l.folder.join("org.md")), "problem": why}),
                    );
                    json!({"id": l.id, "ok": false, "problem": why})
                }
            };
            let agents: Vec<Value> = l
                .agents
                .into_iter()
                .map(
                    |a| match a.agent.and_then(|x| x.check_here(&here).map(|()| x)) {
                        Ok(x) => {
                            let mut v = x.json();
                            v["ok"] = json!(true);
                            v
                        }
                        Err(why) => {
                            problems.push(json!({"file": inside(&root, &a.file), "problem": why}));
                            json!({"id": a.id, "ok": false, "problem": why})
                        }
                    },
                )
                .collect();
            v["builtin"] = json!(l.id == DEFAULT && l.folder == root);
            v["folder"] = json!(l.folder.display().to_string());
            v["agents"] = json!(agents);
            v["problems"] = json!(problems);
            v["projects"] = json!(self
                .projects_in(&l.id)?
                .iter()
                .map(|p| p["id"].clone())
                .collect::<Vec<_>>());
            out.push(v);
        }
        Ok(json!({"folder": root.join("orgs").display().to_string(), "orgs": out}))
    }

    /// A new organization: a folder with an `org.md`, and the places for its agents and workflows. Its id is
    /// given, or made from its name. A folder of that name with no `org.md` (what a removal leaves when other
    /// files are kept there) becomes the organization, with what it holds.
    pub fn add_org(&self, body: &Value) -> R<Value> {
        let root = root()?;
        let text = |k: &str| body[k].as_str().unwrap_or("").trim().to_string();
        let id = match text("id") {
            id if id.is_empty() => agent_files::id_from(&text("name")),
            id => id,
        };
        let org = Org {
            id: id.clone(),
            name: text("name"),
            about: text("about"),
            notes: text("notes").replace("\r\n", "\n"),
        };
        org.check().map_err(|why| no(400, why))?;
        let _one = SAVING.lock().unwrap_or_else(|e| e.into_inner());
        let dir = orgs::folder_of(&root, &id);
        // A folder with an org.md is an organization. One without is what a removal leaves when the person keeps
        // other files there (or a folder made by hand): the new organization is made in it, with those files.
        if id == DEFAULT || dir.join("org.md").symlink_metadata().is_ok() {
            return Err(no(409, format!("there is an organization {id:?} already")));
        }
        let reused = dir.exists();
        let file = orgs::save(&root, &org).map_err(|why| no(500, why))?;
        let mut detail = org.json();
        detail["org"] = json!(id);
        detail["file"] = json!(inside(&root, &file));
        detail["reused"] = json!(reused);
        if let Err(e) = self.rec("person", "org.add", &format!("org/{id}"), detail) {
            let _ = std::fs::remove_file(&file);
            for d in ["agents", "workflows", ""] {
                let _ = std::fs::remove_dir(dir.join(d));
            }
            return Err(no(
                500,
                format!(
                    "the change could not be written to the record ({e}), so it was taken back"
                ),
            ));
        }
        Ok(json!({
            "ok": true,
            "org": org.json(),
            "reused": reused,
            "said": if reused {
                format!("{} was there already, with files of its own; they are this organization's now.", dir.display())
            } else {
                String::new()
            },
        }))
    }

    /// An organization's name, one line about it, or standing notes changed: its `org.md` is written again. A key
    /// left out stays as it is. The built-in organization gets its `org.md` the first time.
    pub fn change_org(&self, id: &str, body: &Value) -> R<Value> {
        let root = root()?;
        let _one = SAVING.lock().unwrap_or_else(|e| e.into_inner());
        let was = usable(id)?;
        let pick = |k: &str, was: &str| match body.get(k) {
            Some(v) => v.as_str().unwrap_or("").trim().replace("\r\n", "\n"),
            None => was.to_string(),
        };
        let org = Org {
            id: id.to_string(),
            name: pick("name", &was.name),
            about: pick("about", &was.about),
            notes: pick("notes", &was.notes),
        };
        org.check().map_err(|why| no(400, why))?;
        if org == was {
            return Ok(json!({"ok": true, "org": org.json(), "same": true}));
        }
        let file = orgs::folder_of(&root, id).join("org.md");
        let before = std::fs::read_to_string(&file).ok();
        orgs::save(&root, &org).map_err(|why| no(500, why))?;
        let mut detail = org.json();
        detail["org"] = json!(id);
        detail["file"] = json!(inside(&root, &file));
        if let Err(e) = self.rec("person", "org.change", &format!("org/{id}"), detail) {
            let undone = match &before {
                Some(text) => std::fs::write(&file, text).is_ok(),
                None => std::fs::remove_file(&file).is_ok(),
            };
            return Err(no(
                500,
                format!(
                    "the change could not be written to the record ({e}), so it {}",
                    if undone {
                        "was taken back"
                    } else {
                        "is in the file but NOT in the record"
                    }
                ),
            ));
        }
        Ok(json!({"ok": true, "org": org.json()}))
    }

    /// An organization taken away: its `org.md` and its named agents' files are removed, and the record keeps
    /// what each said. Refused while a project is in it. Anything else a person keeps in the folder (workflows,
    /// notes of their own, a `.git`) is left, and the answer says so; the folder goes only when it is empty.
    pub fn remove_org(&self, id: &str) -> R<Value> {
        let root = root()?;
        if id == DEFAULT {
            return Err(no(
                409,
                "the built-in organization is the settings folder itself, and is not removed",
            ));
        }
        if !orgs::id_ok(id) {
            return Err(no(404, format!("there is no organization {id:?}")));
        }
        let _one = SAVING.lock().unwrap_or_else(|e| e.into_inner());
        let dir = orgs::folder_of(&root, id);
        // One whose org.md is wrong can still be removed: only a folder that is not there is not found.
        if !dir.is_dir() {
            return Err(no(404, format!("there is no organization {id:?}")));
        }
        let using = self.projects_in(id)?;
        if !using.is_empty() {
            let names: Vec<&str> = using
                .iter()
                .map(|p| p["name"].as_str().unwrap_or(""))
                .collect();
            return Err(no(
                409,
                format!(
                    "the organization {id:?} still has {}: {}. Put each in another organization first",
                    if names.len() == 1 { "a project" } else { "projects" },
                    names.join(", ")
                ),
            ));
        }
        let mut files = vec![dir.join("org.md")];
        files.extend(
            agent_files::list(&orgs::agents_of(&root, id))
                .into_iter()
                .map(|a| a.file),
        );
        let kept: Vec<(PathBuf, String)> = files
            .into_iter()
            .filter_map(|f| std::fs::read_to_string(&f).ok().map(|text| (f, text)))
            .collect();
        let detail = json!({
            "org": id,
            "files": kept.iter().map(|(f, text)| json!({"file": inside(&root, f), "text": text})).collect::<Vec<_>>(),
        });
        // The record first: a removal that is not in it does not happen.
        self.rec("person", "org.remove", &format!("org/{id}"), detail)
            .map_err(|e| {
                no(
                    500,
                    format!("the change could not be written to the record ({e}), so nothing was removed"),
                )
            })?;
        for (file, _) in &kept {
            std::fs::remove_file(file)
                .map_err(|e| no(500, format!("cannot remove {}: {e}", file.display())))?;
        }
        for d in ["agents", "workflows", ""] {
            let _ = std::fs::remove_dir(dir.join(d));
        }
        let left = dir.exists();
        Ok(json!({
            "ok": true,
            "left": left,
            "said": if left {
                format!("Its org.md and its named agents are removed. {} holds other files, which are left as they are; an organization added again with the id {id:?} has them.", dir.display())
            } else {
                String::new()
            },
        }))
    }

    /// Put a project in an organization (`org = "ID"` in the project's table of the settings file), or back in
    /// the built-in one. Tasks made before keep the organization they were made in.
    pub fn set_project_org(self: &Arc<Self>, project_id: i64, org: &str) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if project["kind"] == chats::CHATS {
            return Err(no(400, "quick chats are not a project of an organization"));
        }
        let dir = project["path"].as_str().unwrap_or("").to_string();
        let org = if org.trim().is_empty() {
            DEFAULT
        } else {
            org.trim()
        };
        // The organization's files first, then the settings file, as every change that needs both takes them: the
        // organization is not removed between the look below and the save.
        let files = SAVING.lock().unwrap_or_else(|e| e.into_inner());
        usable(org)?;
        let one = settings_page::SAVING
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let before = crate::settings::Settings::load().map_err(settings_page::unusable)?;
        if before.project_org(&dir) == org {
            drop((one, files));
            return self.project_settings_view(project_id);
        }
        // The workflow it names for its new tasks goes with it, or no task of it could be made there.
        crate::settings::workflow_goes_with(&before, &dir, org).map_err(|why| no(409, why))?;
        let mut after = before.clone();
        after.put_project_org(&dir, Some(org).filter(|o| *o != DEFAULT));
        crate::settings::check_all(&after, None)
            .map_err(|why| no(400, format!("not saved: {why}")))?;
        let file = after
            .save()
            .map_err(|why| no(500, format!("not saved: {why}")))?;
        // Written as the organization the project is in from now on, and with the one it left.
        if let Err(e) = self.rec(
            "person",
            "project.org",
            &format!("project/{project_id}"),
            json!({"project": dir, "org": org, "was": before.project_org(&dir), "file": file.display().to_string(), "via": "page"}),
        ) {
            let undone = before.save().is_ok();
            return Err(no(
                500,
                format!(
                    "the change could not be written to the record ({e}), so it {}",
                    if undone { "was taken back" } else { "is in the file but NOT in the record" }
                ),
            ));
        }
        drop((one, files));
        self.emit(0, 0, "state", json!({"project": project_id}));
        let mut view = self.project_settings_view(project_id)?;
        view["said"] = json!(format!(
            "This project is in the organization {org:?} from its next task. Tasks made before keep the one they were made in."
        ));
        Ok(view)
    }
}
