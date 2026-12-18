//! The reply box: what the agent says it offers (models, thinking levels, modes, slash commands), the choices a person
//! makes for the next turn, files of the work copy a message points at, files and images attached to a message, and
//! messages that wait for the running turn.
//!
//! The menus are filled from what the agent program reported, not from a list of Workroom's: Claude Code answers its
//! `initialize` control request with its models and commands, an ACP agent sends its config options, modes and
//! commands. The last report is kept with the task, so the menus are there between turns.

use super::*;

mod attachments;
mod offers;
mod queue;

pub(super) use attachments::attachments_of;
use attachments::doc_size;
pub(crate) use offers::fixed_model;
pub(super) use offers::{
    acp_choices, acp_offer, claude_context, claude_offer, commands_of, context_size, context_used,
    pin_models, server_vision,
};
pub(super) use queue::{queued_back, queued_in, take_queued};

/// At most this many files and images go with one message.
pub(crate) const MAX_ATTACHMENTS: usize = 6;
/// An image as the page sends it, base64: the page scales a picture down before it sends it.
pub(crate) const MAX_IMAGE_B64: usize = 1_400_000;
/// A text file attached to a message.
pub(super) const MAX_TEXT_FILE: usize = 200 * 1024;
/// Any other file attached to a message (a PDF, a spreadsheet, an archive), as its bytes: it is saved in the work copy
/// for the agent to open with its own tools, and the message says where.
pub(super) const MAX_DOC: usize = 1024 * 1024;
/// Where in the work copy such files are saved. The folder holds an ignore file of its own, so nothing in it is in a
/// task's commit.
pub(super) const SAVED_DIR: [&str; 2] = [".workroom", "attachments"];
/// How many files of the work copy one search gives, and how many are looked through.
const FILES_SHOWN: usize = 50;
const FILES_LOOKED: usize = 200_000;

/// The modes a task can be in. Workroom's rules apply in each; plan mode refuses every change to a file.
pub(super) const MODES: [&str; 3] = ["ask", "accept-edits", "plan"];

/// What goes with a message besides its words.
#[derive(Clone, Default, Debug)]
pub(super) struct Extra {
    /// Images: media type, base64 data and the name it had.
    pub images: Vec<(String, String, String)>,
    /// Text files: name and text.
    pub files: Vec<(String, String)>,
    /// Other files: saved in the work copy as the turn begins ([`attachments::save_docs`]), and named in the message.
    pub docs: Vec<Doc>,
    /// Paths in the work copy the message points at with `@`.
    pub mentions: Vec<String>,
    /// What Workroom tells the agent before the person's words, and does not show as theirs: that the task was
    /// reopened, say.
    pub preface: String,
    /// Messages from other agents that are given with this turn (`messages/`), as the agent is told them. They
    /// come first, and are not shown as the person's.
    pub messages: String,
    /// The messages from other agents a wake took for this turn (`messages/`), as their rows. The turn takes their
    /// chain on before it can run, so a message it sends at once is one hop further along it.
    pub woken: Vec<Value>,
    /// The waiting message this turn sends, by its id in `queued`. It leaves the line in the same step that writes
    /// the turn and makes the task working, so that no one reading the task sees the message in neither place, or a
    /// turn running in a task that says it is idle.
    pub queued: Option<i64>,
    /// The turn is the start again of one its account's usage limit cut (`rest.rs`): it is not started again a
    /// second time, and it goes on along the cut turn's chain of messages.
    pub after_limit: Option<super::rest::AfterLimit>,
}

/// A file attached to a message that is neither text nor a picture a model reads: its bytes go into the agent's work
/// copy, not into the prompt.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(super) struct Doc {
    /// The name it had, as shown.
    pub name: String,
    /// Its media type, as the page said it; empty when it said none.
    pub kind: String,
    /// Its bytes, base64, until it is saved.
    pub data: String,
    /// How many bytes it has.
    pub size: usize,
    /// Where it was saved, from the top of the work copy, once it was.
    pub at: String,
    /// Why it could not be saved, when it could not.
    pub why: String,
    /// A picture the person attached that the agent's model cannot be given as a picture ([`Extra::images_as_files`]).
    pub picture: bool,
}

impl Extra {
    /// Whether the message has anything attached.
    pub fn attached(&self) -> bool {
        !self.images.is_empty() || !self.files.is_empty() || !self.docs.is_empty()
    }

    /// The pictures go as files saved in the work copy, for an agent whose model cannot be given a picture: the
    /// message says where each is, so the agent can still open it with its own tools or hand it on. Gives their names.
    pub(super) fn images_as_files(&mut self) -> Vec<String> {
        let names: Vec<String> = self.images.iter().map(|(_, _, n)| n.clone()).collect();
        for (kind, data, name) in std::mem::take(&mut self.images) {
            let size = doc_size(&data).unwrap_or(data.len() / 4 * 3);
            self.docs.push(Doc {
                name,
                kind,
                data,
                size,
                picture: true,
                ..Doc::default()
            });
        }
        names
    }

    /// The attachments as they are kept with a queued message.
    pub(super) fn stored(&self) -> Value {
        json!({
            "images": self.images.iter().map(|(t, d, n)| json!({"type": t, "data": d, "name": n})).collect::<Vec<_>>(),
            "files": self.files.iter().map(|(n, t)| json!({"name": n, "text": t})).collect::<Vec<_>>(),
            "docs": self.docs.iter().map(|d| json!({"name": d.name, "type": d.kind, "data": d.data, "size": d.size})).collect::<Vec<_>>(),
        })
    }

    /// At most `n` files and pictures, the newest (last added) kept.
    pub(super) fn keep_newest(&mut self, n: usize) {
        while self.images.len() + self.files.len() + self.docs.len() > n {
            // The oldest of each kind goes first: pictures, then text files, then other files.
            if !self.images.is_empty() {
                self.images.remove(0);
            } else if !self.files.is_empty() {
                self.files.remove(0);
            } else {
                self.docs.remove(0);
            }
        }
    }

    /// Another message's attachments put after this one's.
    pub(super) fn add(&mut self, other: Extra) {
        self.images.extend(other.images);
        self.files.extend(other.files);
        self.docs.extend(other.docs);
    }

    /// The attachments of a waiting message's row, as its `extra` column keeps them.
    pub(super) fn stored_in(row: &Value) -> Extra {
        row["extra"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .map(|v| Extra::from_stored(&v))
            .unwrap_or_default()
    }

    pub(super) fn from_stored(v: &Value) -> Extra {
        let s = |x: &Value, k: &str| x[k].as_str().unwrap_or("").to_string();
        Extra {
            images: v["images"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| (s(x, "type"), s(x, "data"), s(x, "name")))
                .collect(),
            files: v["files"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| (s(x, "name"), s(x, "text")))
                .collect(),
            docs: v["docs"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| Doc {
                    name: s(x, "name"),
                    kind: s(x, "type"),
                    data: s(x, "data"),
                    size: x["size"].as_u64().unwrap_or(0) as usize,
                    ..Doc::default()
                })
                .collect(),
            mentions: Vec::new(),
            preface: String::new(),
            messages: String::new(),
            woken: Vec::new(),
            queued: None,
            after_limit: None,
        }
    }

    /// What the conversation and the record show of it: names and sizes, never the contents.
    pub fn shown(&self) -> Value {
        let mut list: Vec<Value> = self
            .images
            .iter()
            .map(|(t, d, n)| json!({"name": n, "type": t, "size": d.len() / 4 * 3}))
            .collect();
        list.extend(
            self.files
                .iter()
                .map(|(n, t)| json!({"name": n, "type": "text/plain", "size": t.len()})),
        );
        list.extend(self.docs.iter().map(|d| {
            let mut v = json!({"name": d.name, "type": d.kind, "size": d.size});
            if !d.at.is_empty() {
                v["path"] = json!(d.at);
            }
            if !d.why.is_empty() {
                v["not_saved"] = json!(d.why);
            }
            v
        }));
        Value::Array(list)
    }

    /// The text of the attached files, put after the person's words.
    pub fn text_after(&self, prompt: &str) -> String {
        let mut text = if self.preface.is_empty() {
            prompt.to_string()
        } else {
            format!(
                "[Workroom] {}\n\n[The person's message]\n\n{prompt}",
                self.preface
            )
        };
        for (name, body) in &self.files {
            text.push_str(&format!(
                "\n\n[File attached by the person: {name}]\n{body}\n[End of {name}]"
            ));
        }
        for d in &self.docs {
            if d.at.is_empty() {
                text.push_str(&format!(
                    "\n\n[File attached by the person: {}. It could not be saved in your working folder: {}]",
                    d.name,
                    if d.why.is_empty() { "it was not saved" } else { &d.why }
                ));
            } else if d.picture {
                text.push_str(&format!(
                    "\n\n[Picture attached by the person: {}, saved in your working folder at {} ({} bytes, {}). Your \
                     model cannot be given pictures here, so it was not shown to you; open it with your own tools if \
                     they can read it, and say so if you need it described in words.]",
                    d.name, d.at, d.size, d.kind
                ));
            } else {
                text.push_str(&format!(
                    "\n\n[File attached by the person: {}, saved in your working folder at {} ({} bytes{}). Open it there \
                     with your own tools.]",
                    d.name,
                    d.at,
                    d.size,
                    if d.kind.is_empty() { String::new() } else { format!(", {}", d.kind) }
                ));
            }
        }
        if !self.messages.is_empty() {
            text = format!(
                "[Workroom] {}\n\n[What started this turn]\n\n{text}",
                self.messages
            );
        }
        text
    }
}

/// The files of the work copy a message points at: words that start with `@` and name a file or folder in it. A word
/// that names nothing there is left as it is, as words.
pub(super) fn mentions_in(text: &str, worktree: &Path) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let Some(path) = word.strip_prefix('@') else {
            continue;
        };
        let path = path.trim_end_matches(['.', ',', ';', ':', ')', '!', '?', '"', '\'']);
        if path.is_empty()
            || path.starts_with('/')
            || path.split('/').any(|p| p == ".." || p == ".git")
            || !path
                .chars()
                .all(|c| c.is_alphanumeric() || "._-/+@~".contains(c))
        {
            continue;
        }
        let full = worktree.join(path);
        let inside = std::fs::canonicalize(&full)
            .ok()
            .zip(std::fs::canonicalize(worktree).ok())
            .is_some_and(|(f, w)| f.starts_with(&w));
        if inside && !found.iter().any(|f| f == path) {
            found.push(path.to_string());
        }
        if found.len() >= 20 {
            break;
        }
    }
    found
}

/// A choice of model or thinking level as an agent names it: letters, digits and a few signs.
pub(super) fn valid_choice(text: &str) -> bool {
    text.len() <= 120
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._:/@[]".contains(c))
}

/// How well a path matches what was typed: a lower number is better, None is no match.
fn rank(path: &str, typed: &str) -> Option<usize> {
    if typed.is_empty() {
        return Some(path.matches('/').count() * 1000 + path.len());
    }
    let p = path.to_lowercase();
    let t = typed.to_lowercase();
    let name = p.rsplit('/').next().unwrap_or(&p);
    if name.starts_with(&t) {
        return Some(p.len());
    }
    if let Some(at) = p.find(&t) {
        return Some(10_000 + at * 10 + p.len());
    }
    // The letters in order, with anything between them.
    let mut letters = t.chars().filter(|c| !c.is_whitespace());
    let mut want = letters.next();
    for c in p.chars() {
        if Some(c) == want {
            want = letters.next();
        }
    }
    want.is_none().then(|| 100_000 + p.len())
}

impl Engine {
    /// Files of the task's work copy that match what was typed after `@`.
    pub fn task_files(&self, task_id: i64, typed: &str) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        let wt = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        if !wt.is_dir() {
            return Ok(json!({"files": [], "why": "the task has no work copy yet"}));
        }
        let all = worktree::files(&wt, FILES_LOOKED).map_err(|e| no(500, e))?;
        let typed = clip(typed.trim(), 200);
        let mut ranked: Vec<(usize, &String)> = all
            .iter()
            .filter_map(|p| rank(p, &typed).map(|r| (r, p)))
            .collect();
        ranked.sort();
        let files: Vec<&String> = ranked.iter().take(FILES_SHOWN).map(|(_, p)| *p).collect();
        let changed = worktree::changed(&wt).unwrap_or_default();
        Ok(json!({
            "files": files.iter().map(|p| json!({"path": p, "changed": changed.contains(p)})).collect::<Vec<_>>(),
            "total": ranked.len(),
        }))
    }

    /// A message for the task's author. While a turn runs it waits, and is sent when that turn ends. After a restart of
    /// Workroom this is also how a session is resumed.
    pub fn prompt_or_queue(self: &Arc<Self>, task_id: i64, body: &Value) -> R<Value> {
        let text = body["text"].as_str().unwrap_or("").trim().to_string();
        // A past task the person picked goes as its summary, which the server builds (`referred.rs`).
        let (body, referred) = self.with_referred(task_id, body)?;
        let body = &body;
        let extra = attachments_of(body)?;
        if text.is_empty() && !extra.attached() {
            return Err(no(400, "a follow-up needs text"));
        }
        let text = if text.is_empty() {
            "Look at what I attached.".to_string()
        } else {
            text
        };
        let mut extra = extra;
        // A finished or discarded task takes more work: the message reopens it, and the agent is told how.
        if let Some(preface) = self.reopen(task_id, &text)? {
            extra.preface = preface;
        }
        let task = self.row("tasks", task_id)?;
        // Messages held back after a turn that failed stay held: one written now, with nothing running, goes now.
        let waiting = self.queued(task_id)?;
        // While the item's account rests after its usage limit, and no account of `agent.fallback` can take the
        // item, a message waits for the reset, as it waits for a running turn, and goes by itself then (`rest.rs`).
        let resting = task["state"] != TaskState::New
            && self.resting(&self.agent_id(task_id)).is_some()
            && self.fallback_to(task_id).is_none();
        let running = self.running_session(task_id)?.is_some();
        if resting || running {
            if waiting.len() >= queue::MAX_QUEUED {
                return Err(no(
                    409,
                    format!(
                        "{} messages wait already; send one now or drop some",
                        queue::MAX_QUEUED
                    ),
                ));
            }
            let stored = extra.stored().to_string();
            let id = self.db(|c| {
                db::insert(
                    c,
                    "INSERT INTO queued (task_id, text, extra, created_ts, rest, pos) VALUES (?1, ?2, ?3, ?4, ?5, \
                     (SELECT COALESCE(MAX(pos), 0) + 1 FROM queued WHERE task_id = ?1))",
                    // Waiting for the account's reset, not for a turn: it goes after the reset, whatever the item's
                    // last turn came to, as the person was told.
                    params![task_id, text, stored, now(), resting && !running],
                )
            })?;
            self.rec(
                "person",
                "prompt.queue",
                &subject(task_id),
                json!({"queued": id, "text": clip(&text, 2000), "attachments": extra.shown()}),
            )
            .map_err(|e| no(500, e))?;
            self.emit(
                task_id,
                0,
                "queue",
                json!({"queued": self.queued(task_id)?}),
            );
            self.note_referred(task_id, &referred);
            // The turn may have ended while this was stored.
            self.send_queued(task_id);
            let mut view = self.task_view(task_id)?;
            view["queued_now"] = json!(id);
            return Ok(view);
        }
        // Where the step the task is in says what a person's message sets off (`on: comment`), that is what
        // happens with it, and only that.
        if self.flow_comment(task_id, &text, &extra)? {
            self.note_referred(task_id, &referred);
            return self.task_view(task_id);
        }
        self.not_while_flowing(task_id)?;
        if task["state"] == TaskState::New {
            return Err(no(409, "start the agent first"));
        }
        let s = self.author_session(task_id)?;
        self.begin_turn_with(s["id"].as_i64().unwrap_or(0), &text, "person", extra)?;
        self.note_referred(task_id, &referred);
        self.task_view(task_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_found_by_its_name_first_then_anywhere_then_by_its_letters() {
        assert!(
            rank("src/auth/session.ts", "ses").unwrap()
                < rank("docs/sessions-old.md", "ion").unwrap()
        );
        assert!(rank("src/auth/session.ts", "auth/s").is_some());
        assert!(rank("src/auth/session.ts", "sats").is_some());
        assert!(rank("src/auth/session.ts", "zz").is_none());
        assert!(rank("README.md", "").unwrap() < rank("a/b/c.md", "").unwrap());
    }

    #[test]
    fn only_files_inside_the_work_copy_are_mentions() {
        let dir = std::env::temp_dir().join(format!("wr-mention-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "x").unwrap();
        std::fs::write(dir.join("b.md"), "x").unwrap();
        let found = mentions_in(
            "look at @src/a.rs, @b.md. and @nothing.txt @../etc/passwd @/etc/passwd @.git/config me@example", // leak-gate: allow made-up address
            &dir,
        );
        assert_eq!(found, vec!["src/a.rs".to_string(), "b.md".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
