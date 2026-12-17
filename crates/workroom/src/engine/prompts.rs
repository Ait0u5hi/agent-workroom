//! Prompt files, from the page's side: the files a workflow's steps name as what their agent is told, listed,
//! read, written and removed, so a person can write a step's prompt where they build the workflow.
//!
//! The files are the prompts: nothing here keeps a copy. What an agent was told is kept when it is told, under the
//! text's hash (`actions.rs`, `workflow.prompt`), so a change here reaches the next start of a step and no turn
//! that ran before.
//!
//! What may be read is what a step may name (`workflows::prompt_in`): a `.md` or `.txt` file inside the
//! organization's folder. What may be written or removed is narrower: a file under the organization's `prompts/`
//! folder, reached through no link. An organization's other files (its `org.md`, its named agents, the settings
//! file of the built-in one) each have their own way to be changed, with their own checks, and are not written
//! from here.

use std::io::ErrorKind;

use serde_json::{json, Value};

use super::agents_page::SAVING;
use super::orgs::{root, usable};
use super::*;
use crate::agent_files::MAX_INSTRUCTIONS;
use crate::orgs;
use crate::workflows;

/// The folder of an organization that prompts are written in.
pub const FOLDER: &str = "prompts";
/// The most files listed, and how deep under `prompts/` the list looks.
const MAX_LISTED: usize = 500;
const MAX_DEPTH: usize = 4;

fn subject_of(org: &str, path: &str) -> String {
    format!("prompt/{org}/{path}")
}

/// A path that may be written from here: one a step may name, under `prompts/`.
fn writable(path: &str) -> R<()> {
    workflows::prompt_path_ok(path).map_err(|why| no(400, why))?;
    if !path.starts_with(&format!("{FOLDER}/")) {
        return Err(no(
            400,
            format!(
                "prompt {path:?} is not in the organization's {FOLDER}/ folder: only prompts there are written from here (prompts/build.md)"
            ),
        ));
    }
    Ok(())
}

/// No part of the way from the organization's folder to `path` is a link, so a write lands where its words say.
fn no_links(folder: &Path, path: &str) -> R<()> {
    let through = || {
        no(
            409,
            format!("prompt {path:?} goes through a link, and is not written or removed from here"),
        )
    };
    let mut at = folder.to_path_buf();
    for part in path.split('/') {
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() => return Err(through()),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => {
                let why = format!("prompt {path:?} cannot be looked at: {e}");
                return Err(no(500, why));
            }
        }
    }
    Ok(())
}

/// Which steps of the organization's workflows name each prompt, read from their text alone: a workflow that is
/// not used because its prompt is missing still names it.
fn used_by(root: &Path, org: &str) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for l in workflows::list(root, org) {
        if l.builtin() {
            continue;
        }
        let Ok(p) = workflows::parse(&l.id, &l.text) else {
            continue;
        };
        for s in &p.workflow.steps {
            if !s.prompt.is_empty() {
                out.push((
                    s.prompt.clone(),
                    json!({"workflow": l.id, "workflow_name": p.workflow.name, "step": s.id, "step_name": s.name}),
                ));
            }
        }
    }
    out
}

fn uses_of(all: &[(String, Value)], path: &str) -> Vec<Value> {
    all.iter()
        .filter(|(p, _)| p == path)
        .map(|(_, v)| v.clone())
        .collect()
}

/// The files under `prompts/` that a step could name, by their paths from the organization's folder.
fn files_under(folder: &Path) -> Vec<String> {
    fn walk(dir: &Path, rel: &str, depth: usize, out: &mut Vec<String>) {
        if depth > MAX_DEPTH || out.len() >= MAX_LISTED {
            return;
        }
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = read.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let path = format!("{rel}/{name}");
            let Ok(kind) = e.file_type() else {
                continue;
            };
            if kind.is_dir() {
                walk(&e.path(), &path, depth + 1, out);
            } else if (kind.is_file() || kind.is_symlink())
                && workflows::prompt_path_ok(&path).is_ok()
                && out.len() < MAX_LISTED
            {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(&folder.join(FOLDER), FOLDER, 1, &mut out);
    out
}

impl Engine {
    /// The organization's prompts: each file under `prompts/`, and each path a step names that is elsewhere or
    /// not there, with the steps that name it and what is wrong with it.
    pub fn prompts_view(&self, org: &str) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let folder = orgs::folder_of(&root, org);
        let uses = used_by(&root, org);
        let mut paths = files_under(&folder);
        for (p, _) in &uses {
            if !paths.contains(p) {
                paths.push(p.clone());
            }
        }
        let listed: Vec<Value> = paths
            .iter()
            .map(|path| {
                let mut v = json!({"path": path, "used_by": uses_of(&uses, path), "writable": writable(path).is_ok()});
                match workflows::prompt_in(&folder, org, path)
                    .and_then(|f| std::fs::read_to_string(f).map_err(|e| format!("prompt {path:?} cannot be read: {e}")))
                {
                    Ok(text) => {
                        v["sha"] = json!(workflows::sha_of(&text));
                        v["chars"] = json!(text.chars().count());
                        v["problem"] = Value::Null;
                    }
                    Err(why) => v["problem"] = json!(why),
                }
                v
            })
            .collect();
        Ok(json!({"org": org, "folder": FOLDER, "max_bytes": MAX_INSTRUCTIONS, "prompts": listed}))
    }

    /// One prompt's text, as a step that names it would read it now.
    pub fn prompt_view(&self, org: &str, path: &str) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let folder = orgs::folder_of(&root, org);
        let file = workflows::prompt_in(&folder, org, path).map_err(|why| {
            let status = if why.contains("there is no such file") {
                404
            } else {
                400
            };
            no(status, why)
        })?;
        let text = std::fs::read_to_string(&file)
            .map_err(|e| no(500, format!("prompt {path:?} cannot be read: {e}")))?;
        Ok(json!({
            "org": org, "path": path, "text": text, "sha": workflows::sha_of(&text), "chars": text.chars().count(),
            "used_by": uses_of(&used_by(&root, org), path), "writable": writable(path).is_ok(), "max_bytes": MAX_INSTRUCTIONS,
        }))
    }

    /// A prompt written whole, made where it was not. A file that is there is changed only with `base_sha`, and
    /// refused when the file is another version by now; with `"new": true`, refused when there is a file there
    /// already. The record has the text, and the text it replaced by its hash.
    pub fn write_prompt(&self, org: &str, body: &Value) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let path = body["path"].as_str().ok_or_else(|| {
            no(
                400,
                "say which prompt: {\"path\": \"prompts/NAME.md\", \"text\": \"...\"}",
            )
        })?;
        writable(path)?;
        let text = body["text"]
            .as_str()
            .ok_or_else(|| no(400, "send the prompt's text as {\"text\": \"...\"}"))?;
        if text.len() > MAX_INSTRUCTIONS {
            return Err(no(
                400,
                format!(
                    "not saved: a prompt is at most {} KB",
                    MAX_INSTRUCTIONS >> 10
                ),
            ));
        }
        if text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
        {
            return Err(no(
                400,
                "not saved: a prompt is plain text, with no control characters",
            ));
        }
        let folder = orgs::folder_of(&root, org);
        let _one = SAVING.lock().unwrap_or_else(|e| e.into_inner());
        // Looked at again under the lock an organization is removed under.
        usable(org)?;
        no_links(&folder, path)?;
        let file = folder.join(path);
        let before = match std::fs::read_to_string(&file) {
            Ok(t) => Some(t),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(no(500, format!("prompt {path:?} cannot be read: {e}"))),
        };
        let was = before.as_deref().map(workflows::sha_of);
        if body["new"] == json!(true) && before.is_some() {
            return Err(no(
                409,
                format!("there is a prompt {path:?} already: open it to change it, or give this one another name"),
            ));
        }
        match body["base_sha"].as_str() {
            Some(base) if was.as_deref() != Some(base) => {
                return Err(no(
                    409,
                    "not saved: the file was changed since you read it. Read it again, then change it.",
                ));
            }
            Some(_) => {}
            // A file that is there is changed only from a reading of it: a write that names no version would put
            // its text over whatever someone else saved meanwhile.
            None if before.is_some() => {
                return Err(no(
                    409,
                    format!("not saved: there is a prompt {path:?} already. Read it, then send its sha as base_sha to change it"),
                ));
            }
            None => {}
        }
        let sha = workflows::sha_of(text);
        if before.as_deref() == Some(text) {
            return Ok(json!({"ok": true, "path": path, "sha": sha, "same": true}));
        }
        workflows::write_whole(&file, text)
            .map_err(|_| no(500, format!("prompt {path:?} could not be written")))?;
        let detail = json!({"org": org, "path": path, "sha": sha, "was": was, "text": text});
        if let Err(e) = self.rec("person", "prompt.write", &subject_of(org, path), detail) {
            let undone = match &before {
                Some(t) => std::fs::write(&file, t).is_ok(),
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
        self.emit(0, 0, "state", json!({"prompt": path, "org": org}));
        Ok(json!({
            "ok": true, "path": path, "sha": sha, "made": before.is_none(),
            "used_by": uses_of(&used_by(&root, org), path),
            "said": "Saved. The next start of a step that names it reads this text; turns that ran before keep what they were told.",
        }))
    }

    /// The open tasks of an organization whose version of their workflow has a step that names `path`, by id and
    /// title, oldest first.
    fn open_tasks_naming(&self, org: &str, path: &str) -> R<Vec<(i64, String)>> {
        let tasks = self.db(|c| {
            db::rows(
                c,
                "SELECT id, title, org, workflow_sha FROM tasks WHERE state NOT IN ('merged', 'discarded') \
                 AND workflow != ?1 ORDER BY id",
                params![workflows::BUILTIN],
            )
        })?;
        let mut versions: HashMap<String, bool> = HashMap::new();
        let mut out = Vec::new();
        for t in tasks {
            let of = t["org"]
                .as_str()
                .filter(|o| !o.is_empty())
                .unwrap_or(orgs::DEFAULT);
            if of != org {
                continue;
            }
            let sha = t["workflow_sha"].as_str().unwrap_or("").to_string();
            let names = match versions.get(&sha) {
                Some(n) => *n,
                None => {
                    // A version that cannot be read names nothing that can be checked: the task is stuck already.
                    let n = self.version(&sha).is_ok_and(|v| {
                        v["steps"].as_array().is_some_and(|steps| {
                            steps.iter().any(|s| s["prompt"].as_str() == Some(path))
                        })
                    });
                    versions.insert(sha, n);
                    n
                }
            };
            if names {
                out.push((
                    t["id"].as_i64().unwrap_or(0),
                    t["title"].as_str().unwrap_or("").to_string(),
                ));
            }
        }
        Ok(out)
    }

    /// A prompt taken away. Refused while a step of the organization's workflows names it, since that workflow
    /// would no longer be used, and while an open task follows a version of a workflow that names it, since its
    /// next step would not start. The record keeps the text.
    pub fn remove_prompt(&self, org: &str, body: &Value) -> R<Value> {
        let root = root()?;
        usable(org)?;
        let path = body["path"]
            .as_str()
            .ok_or_else(|| no(400, "say which prompt: {\"path\": \"prompts/NAME.md\"}"))?;
        writable(path)?;
        let folder = orgs::folder_of(&root, org);
        let _one = SAVING.lock().unwrap_or_else(|e| e.into_inner());
        // Looked at again under the lock an organization is removed under.
        usable(org)?;
        no_links(&folder, path)?;
        let file = folder.join(path);
        let text = std::fs::read_to_string(&file)
            .map_err(|_| no(404, format!("there is no prompt {path:?}")))?;
        let uses = uses_of(&used_by(&root, org), path);
        if !uses.is_empty() {
            let named: Vec<String> = uses
                .iter()
                .map(|u| {
                    format!(
                        "{} ({})",
                        u["step_name"].as_str().unwrap_or(""),
                        u["workflow_name"].as_str().unwrap_or("")
                    )
                })
                .collect();
            return Err(no(
                409,
                format!(
                    "prompt {path:?} is what {} {}: take it out of {} first",
                    if uses.len() == 1 {
                        "this step names:"
                    } else {
                        "these steps name:"
                    },
                    named.join(", "),
                    if uses.len() == 1 { "that step" } else { "each" }
                ),
            ));
        }
        // A task follows the version of its workflow it was made with, and reads the prompt again at each start
        // of a step: a version that names the file is still in use while a task on it is open, whatever the
        // workflow's file says now.
        let open = self.open_tasks_naming(org, path)?;
        if !open.is_empty() {
            let named: Vec<String> = open
                .iter()
                .take(5)
                .map(|(id, title)| format!("{id} ({title})"))
                .collect();
            return Err(no(
                409,
                format!(
                    "prompt {path:?} is named by the version of a workflow that {} still {}: {}{}. Merge or discard {} first",
                    if open.len() == 1 { "this open item" } else { "these open items" },
                    if open.len() == 1 { "follows" } else { "follow" },
                    named.join(", "),
                    if open.len() > 5 { format!(" and {} more", open.len() - 5) } else { String::new() },
                    if open.len() == 1 { "it" } else { "them" },
                ),
            ));
        }
        // The record first: a removal that is not in it does not happen.
        self.rec(
            "person",
            "prompt.remove",
            &subject_of(org, path),
            json!({"org": org, "path": path, "sha": workflows::sha_of(&text), "text": text}),
        )
        .map_err(|e| {
            no(
                500,
                format!(
                    "the change could not be written to the record ({e}), so nothing was removed"
                ),
            )
        })?;
        std::fs::remove_file(&file).map_err(|e| {
            no(
                500,
                format!(
                    "prompt {path:?} is in the record as removed, but could not be removed: {e}"
                ),
            )
        })?;
        self.emit(0, 0, "state", json!({"prompt": path, "org": org}));
        Ok(
            json!({"ok": true, "path": path, "said": format!("Removed {path}. The record keeps its text.")}),
        )
    }
}
