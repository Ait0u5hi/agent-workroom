//! Quick chats: a conversation with an agent that needs no project of the person's.
//!
//! A quick chat is a task of a project Workroom keeps for itself (`kind` `chats`): a repository in Workroom's own
//! folder (`HOME/chats`), made on the first chat, with one empty commit on `main`. So a chat runs as every task runs,
//! in the same sandbox, behind the same proxy and the same rules, on a scratch folder of its own (the chat's worktree)
//! that starts empty. Its files are committed after each turn as a task's are, so the person can read what it wrote.
//! A chat has no base branch the person cares about: it is never checked, brought up to date or merged.
//! When a chat turns out to be work for a project, the person carries it into a new task there: the task's prompt
//! holds what was said in the chat, and the chat keeps a note of where it went.

use super::*;

/// The `kind` of the project that holds the quick chats.
pub(super) const CHATS: &str = "chats";
/// How much of a chat a task carried from it is given, and how much of each message.
const MAX_CARRY: usize = 16_000;
const MAX_CARRY_MESSAGE: usize = 3_000;

/// What the agent of a chat is told besides the usual note.
pub(super) const CHAT_NOTE: &str = "This is a quick chat, not a task on one of the person's projects. Your working \
folder is a scratch folder of this chat's own, which started empty: there is no project to read. Answer what the person \
asks in your reply. Write files only when they ask for them or when a file is the answer (a script, a draft); they can \
read every file you leave in the folder.";

impl Engine {
    /// The project that holds the quick chats, made the first time: Workroom's own repository in `HOME/chats`.
    pub(super) fn chats_project(&self) -> R<i64> {
        let found = self.db(|c| {
            db::one(
                c,
                "SELECT id FROM projects WHERE kind = ?1 ORDER BY id LIMIT 1",
                params![CHATS],
            )
        })?;
        if let Some(row) = found {
            return Ok(row["id"].as_i64().unwrap_or(0));
        }
        let dir = self.home.join("chats");
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .map_err(|e| no(500, format!("{}: {e}", dir.display())))?;
        let repo = match worktree::inspect(&dir) {
            Ok(r) => r,
            Err(_) => worktree::start_tracking(&dir, "Quick chats start here").map_err(|e| {
                no(
                    500,
                    format!("the folder for quick chats could not be made: {e}"),
                )
            })?,
        };
        let shown = dir.to_string_lossy().into_owned();
        let id = self.db(|c| {
            // A project row for the same folder (an earlier build's, or one the person added by hand) becomes it.
            if let Some(row) = db::one(c, "SELECT id FROM projects WHERE path = ?1", params![shown])? {
                let id = row["id"].as_i64().unwrap_or(0);
                db::exec(
                    c,
                    "UPDATE projects SET kind = ?1 WHERE id = ?2",
                    params![CHATS, id],
                )?;
                return Ok(id);
            }
            db::insert(
                c,
                "INSERT INTO projects (name, path, base_branch, created_ts, kind) VALUES (?1, ?2, ?3, ?4, ?5)",
                params!["Quick chats", shown, repo.branch, now(), CHATS],
            )
        })?;
        self.rec(
            "workroom",
            "chats.make",
            &format!("project/{id}"),
            json!({"path": shown, "base_branch": repo.branch, "head": repo.head}),
        )
        .map_err(|e| no(500, e))?;
        Ok(id)
    }

    /// Is this task a quick chat?
    pub(super) fn is_chat(&self, task_id: i64) -> bool {
        self.db(|c| {
            db::one(
                c,
                "SELECT p.kind FROM tasks t JOIN projects p ON p.id = t.project_id WHERE t.id = ?1",
                params![task_id],
            )
        })
        .ok()
        .flatten()
        .is_some_and(|r| r["kind"] == CHATS)
    }

    /// The chat note, after a blank line, for a chat's agent; nothing for a task's.
    pub(super) fn chat_note(&self, task_id: i64) -> String {
        if self.is_chat(task_id) {
            format!("\n\n{CHAT_NOTE}")
        } else {
            String::new()
        }
    }

    /// Refuse what a quick chat has no use for: a check, an update or a finish.
    pub(super) fn not_for_a_chat(&self, task_id: i64, what: &str) -> R<()> {
        if self.is_chat(task_id) {
            return Err(no(
                409,
                format!(
                    "a quick chat has no project, so it has nothing to {what}: carry it into a task on a project first"
                ),
            ));
        }
        Ok(())
    }

    /// Start a quick chat: the prompt, and the same choices a task has (model, thinking level, file edits, and any
    /// other the task's body takes). Its title is the first words of the prompt, unless one is given.
    pub fn create_chat(self: &Arc<Self>, body: &Value) -> R<Value> {
        self.require_consent()?;
        let prompt = body["prompt"].as_str().unwrap_or("").trim().to_string();
        if prompt.is_empty() {
            return Err(no(400, "say what you want to ask the agent"));
        }
        let given = body["title"].as_str().unwrap_or("").trim();
        let title = if given.is_empty() {
            subject_line(&prompt, 60)
        } else {
            given.to_string()
        };
        let mut body = body.clone();
        body["project_id"] = json!(self.chats_project()?);
        body["title"] = json!(title);
        body["prompt"] = json!(prompt);
        body["chat"] = json!(true);
        body["from_chat"] = Value::Null;
        let task = self.create_task(&body)?;
        let id = task["id"].as_i64().unwrap_or(0);
        // A chat that could not start stays, with Start on it and the reason in its note, as a task does.
        let _ = self.start_task(id);
        self.row("tasks", id)
    }

    /// What a new task carried from a chat starts with: the chat's title, and a prompt that holds what was said in it,
    /// the newest kept when it is long. The person reads it and adds to it before the task is made.
    pub fn carry_chat(&self, task_id: i64) -> R<Value> {
        if !self.is_chat(task_id) {
            return Err(no(400, "only a quick chat is carried into a task"));
        }
        let task = self.row("tasks", task_id)?;
        let events = self.db(|c| {
            db::rows(
                c,
                "SELECT e.kind, e.data FROM events e LEFT JOIN sessions s ON s.id = e.session_id \
                 WHERE e.task_id = ?1 AND e.kind IN ('prompt', 'say') AND (s.role IS NULL OR s.role = 'author') ORDER BY e.id",
                params![task_id],
            )
        })?;
        let mut said: Vec<String> = Vec::new();
        for e in &events {
            let data: Value = e["data"]
                .as_str()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or(Value::Null);
            let text = data["text"].as_str().unwrap_or("").trim();
            if text.is_empty() {
                continue;
            }
            let who = if e["kind"] == "prompt" { "Me" } else { "Agent" };
            // An agent's reply comes in parts (text between its tool calls): the parts of one reply are one message.
            match said.last_mut() {
                Some(last) if who == "Agent" && last.starts_with("Agent:") => {
                    last.push_str("\n\n");
                    last.push_str(text);
                }
                _ => said.push(format!("{who}: {text}")),
            }
        }
        let said: Vec<String> = said
            .into_iter()
            .map(|m| clip(&m, MAX_CARRY_MESSAGE))
            .collect();
        let mut kept: Vec<&String> = Vec::new();
        let mut size = 0;
        for m in said.iter().rev() {
            if size + m.len() > MAX_CARRY && !kept.is_empty() {
                break;
            }
            size += m.len();
            kept.push(m);
        }
        kept.reverse();
        let mut prompt = format!(
            "This task carries on from a quick chat, \"{}\". What was said there:\n\n",
            task["title"].as_str().unwrap_or("")
        );
        if kept.len() < said.len() {
            prompt.push_str("(the start of the chat is left out)\n\n");
        }
        for m in kept {
            prompt.push_str(m);
            prompt.push_str("\n\n");
        }
        prompt.push_str("What to do now, in this project:\n");
        // The agent the chat ran as: the task carries on with it where its project offers it.
        Ok(json!({"title": task["title"], "prompt": prompt, "kind": self.agent_id(task_id)}))
    }

    /// A task was made from a chat: the chat says where it went, and so does the record.
    pub(super) fn carried_from_chat(&self, chat_id: i64, task: &Value) {
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .map(|p| p["name"].as_str().unwrap_or("").to_string())
            .unwrap_or_default();
        self.note(
            chat_id,
            "person",
            "chat.carry",
            json!({"task": task["id"], "project": task["project_id"]}),
        );
        self.emit(
            chat_id,
            0,
            "note",
            json!({"text": format!("Carried into the task \"{}\" on {project}.", task["title"].as_str().unwrap_or("")),
                "task": task["id"]}),
        );
    }
}
