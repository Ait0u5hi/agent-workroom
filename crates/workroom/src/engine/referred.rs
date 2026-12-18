//! @ a past task: what another task found, handed on by the person.
//!
//! In a task's reply box the person can pick any other task, of any project, and its summary goes with the message as
//! a text file, as an attached file goes (`composer.rs`). The summary is built here, from what Workroom keeps of the
//! task: its title, project and state, the person's first prompt, the agent's last reply (and the last of a step that
//! reads the work, where the task's workflow has one), and the files it changed. That is what the task's page shows
//! the person already; nothing else goes in: no sign-in, no environment, no folder of Workroom's, nothing of the record.
//!
//! Agents stay within their project: no agent reads another project's task, and messages between agents never cross
//! projects (docs/messages.md). Crossing happens only by the person's own pick. So the message names the task by its
//! number, and the server builds the summary again as the message is taken, whatever text the page sent with it: the
//! agent is given what Workroom built from the task, and the record says the person referred to it (`task.referred`).

use super::workflows::step_of;
use super::*;
use crate::workflows::{ACCESS_READ, BUILTIN};

/// A summary is never larger than a text file attached to a message may be.
const MAX_SUMMARY: usize = composer::MAX_TEXT_FILE;
/// How many of a task's changed files a summary names.
const MAX_FILES: usize = 200;
const CUT_NOTE: &str = "\n\n[Cut here: the summary was longer than 200 KB.]\n";

/// A task's summary: the name of the file it goes as, its text, and whether it was cut to fit.
pub(super) struct Summary {
    pub name: String,
    pub text: String,
    pub cut: bool,
}

/// One turn of a task, as the summary reads it: the step it ran in (on a workflow of the person's own) and the
/// agent's reply.
#[derive(Default)]
struct Turn {
    step: Option<String>,
    says: Vec<String>,
    result: Option<String>,
}

impl Turn {
    /// The agent's reply in the turn: what it ended with, else what it said along the way.
    fn reply(&self) -> String {
        match &self.result {
            Some(r) if !r.trim().is_empty() => r.trim().to_string(),
            _ => self.says.join("\n\n").trim().to_string(),
        }
    }
}

/// The name of a summary's file: `task-N-` and the title's words, in small letters and dashes.
fn file_name(id: i64, title: &str) -> String {
    let mut slug = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() >= 48 {
            break;
        }
    }
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        format!("task-{id}.md")
    } else {
        format!("task-{id}-{slug}.md")
    }
}

/// Where a task stands, in words.
fn state_words(task: &Value, chat: bool) -> &'static str {
    match TaskState::of(task) {
        Some(TaskState::New) => "not started",
        Some(TaskState::Working) => "an agent is working on it",
        Some(TaskState::Idle) if chat => "answered",
        Some(TaskState::Idle) => "waiting for the person",
        Some(TaskState::Merged) => "finished",
        Some(TaskState::Discarded) => "discarded",
        None => "in an unknown state",
    }
}

/// What happened to a changed file, in words (git's letter).
fn change_words(letter: &str) -> &str {
    match letter.chars().next() {
        Some('A') => "added",
        Some('D') => "removed",
        Some('M') => "changed",
        Some('T') => "changed",
        _ => letter,
    }
}

/// The text cut to at most `MAX_SUMMARY` bytes, on a character's end, with a note that says so.
fn capped(text: String) -> (String, bool) {
    if text.len() <= MAX_SUMMARY {
        return (text, false);
    }
    let mut at = MAX_SUMMARY - CUT_NOTE.len();
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    (format!("{}{CUT_NOTE}", &text[..at]), true)
}

impl Engine {
    /// `GET /api/tasks/N/summary`: the summary of task N, as a message that refers to it carries it.
    pub fn task_summary_view(&self, task_id: i64) -> R<Value> {
        let s = self.task_summary(task_id)?;
        Ok(
            json!({"task": task_id, "name": s.name, "size": s.text.len(), "cut": s.cut, "text": s.text}),
        )
    }

    /// The summary of a task, built from what Workroom keeps of it.
    pub(super) fn task_summary(&self, task_id: i64) -> R<Summary> {
        let task = self.row("tasks", task_id)?;
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let chat = project["kind"] == chats::CHATS;
        let title = task["title"].as_str().unwrap_or("").trim();
        let events = self.db(|c| {
            db::rows(
                c,
                "SELECT kind, data FROM events WHERE task_id = ?1 AND (kind IN ('prompt', 'say', 'result') \
                 OR (kind = 'note' AND data LIKE '%\"moved\"%')) ORDER BY id",
                params![task_id],
            )
        })?;
        // The turns, in order, each with the step it ran in: a move says the step it left and the one it came to.
        let mut turns: Vec<Turn> = Vec::new();
        let mut step: Option<String> = None;
        for e in &events {
            let data: Value = e["data"]
                .as_str()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or(Value::Null);
            let text = data["text"].as_str().unwrap_or("").trim().to_string();
            match e["kind"].as_str().unwrap_or("") {
                // A message taken into a running turn is part of that turn.
                "prompt" if data["steered"] != json!(true) || turns.is_empty() => {
                    turns.push(Turn {
                        step: step.clone(),
                        ..Turn::default()
                    })
                }
                "say" if !text.is_empty() => {
                    if let Some(t) = turns.last_mut() {
                        t.says.push(text);
                    }
                }
                "result" if data["is_error"] != json!(true) => {
                    if let Some(t) = turns.last_mut() {
                        t.result = Some(text);
                    }
                }
                "note" => {
                    let moved = &data["moved"];
                    if step.is_none() {
                        let from = moved["from"].as_str().map(str::to_string);
                        for t in turns.iter_mut() {
                            t.step = from.clone();
                        }
                    }
                    if let Some(to) = moved["to"].as_str() {
                        step = Some(to.to_string());
                    }
                }
                _ => {}
            }
        }
        // The steps of the task's own workflow, by id: their names, and which of them read the work (a review).
        let parsed = match task["workflow"].as_str() {
            None | Some("") | Some(BUILTIN) => None,
            Some(_) => self
                .version(task["workflow_sha"].as_str().unwrap_or(""))
                .ok(),
        };
        let step_name = |id: &str| -> Option<String> {
            let s = step_of(parsed.as_ref()?, id)?;
            Some(s["name"].as_str().unwrap_or(id).to_string())
        };
        let reads = |id: &Option<String>| {
            id.as_deref().is_some_and(|id| {
                parsed
                    .as_ref()
                    .and_then(|p| step_of(p, id))
                    .is_some_and(|s| s["access"] == ACCESS_READ)
            })
        };
        let in_step = |t: &Turn| {
            t.step
                .as_deref()
                .and_then(step_name)
                .map_or(String::new(), |n| format!(" (step “{n}”)"))
        };

        let mut text = format!("# {title}\n\n");
        let place = if chat {
            "a quick chat of the person's".to_string()
        } else {
            format!(
                "a task on the project “{}”",
                project["name"].as_str().unwrap_or("")
            )
        };
        let now_in = task["step"]
            .as_str()
            .filter(|_| parsed.is_some())
            .and_then(step_name)
            .map_or(String::new(), |n| format!(", in the step “{n}”"));
        text.push_str(&format!(
            "A summary of task {task_id}, {place}, made by Workroom from what the task's page shows. The task is {}{now_in}.\n\n",
            state_words(&task, chat)
        ));
        text.push_str(&format!(
            "## What the person asked first\n\n{}\n\n",
            task["prompt"].as_str().unwrap_or("").trim()
        ));
        let replied: Vec<&Turn> = turns.iter().filter(|t| !t.reply().is_empty()).collect();
        match replied.last() {
            Some(last) => {
                text.push_str(&format!(
                    "## The agent's last reply{}\n\n{}\n\n",
                    in_step(last),
                    last.reply()
                ));
                // The last reply in a step that reads the work (a review), where that is not the last reply itself.
                if let Some(review) = replied
                    .iter()
                    .rev()
                    .skip(1)
                    .find(|t| reads(&t.step))
                    .filter(|_| !reads(&last.step))
                {
                    text.push_str(&format!(
                        "## The last reply in a step that reads the work{}\n\n{}\n\n",
                        in_step(review),
                        review.reply()
                    ));
                }
            }
            None => {
                text.push_str("## The agent's last reply\n\nThe agent has not replied yet.\n\n")
            }
        }
        // The files its branch changed (a quick chat: the files it wrote), when Workroom can read them.
        if let Ok(diff) = self.diff_cut(task_id, 0) {
            let files = diff["files"].as_array().cloned().unwrap_or_default();
            if !files.is_empty() {
                text.push_str(&format!("## Files it changed ({})\n\n", files.len()));
                for f in files.iter().take(MAX_FILES) {
                    text.push_str(&format!(
                        "- {} {}\n",
                        change_words(f["status"].as_str().unwrap_or("")),
                        f["path"].as_str().unwrap_or("")
                    ));
                }
                if files.len() > MAX_FILES {
                    text.push_str(&format!("- and {} more\n", files.len() - MAX_FILES));
                }
            }
        }
        // A token the person or an agent wrote goes no further, as nothing the conversation keeps carries one.
        let (text, cut) = capped(redact(text.trim_end()).into_owned() + "\n");
        Ok(Summary {
            name: file_name(task_id, title),
            text,
            cut,
        })
    }

    /// The attachments of a message that name a task (`{"task": N}`), with the summary of each put in as their name
    /// and text, whatever the page sent; gives the body to read the attachments from and the tasks referred to.
    /// A task that is not there, the message's own task or a task by anything but its number is refused (400).
    pub(super) fn with_referred(
        &self,
        task_id: i64,
        body: &Value,
    ) -> R<(Value, Vec<(i64, String)>)> {
        let mut body = body.clone();
        let mut referred = Vec::new();
        let Some(list) = body["attachments"].as_array_mut() else {
            return Ok((body, referred));
        };
        for a in list.iter_mut() {
            if a.get("task").is_none() {
                continue;
            }
            let Some(other) = a["task"].as_i64() else {
                return Err(bad_input("a task in a message is named by its number"));
            };
            if other == task_id {
                return Err(bad_input("a message cannot carry its own task's summary"));
            }
            let s = self.task_summary(other).map_err(named_in_body)?;
            *a = json!({"name": s.name, "text": s.text});
            referred.push((other, s.name));
        }
        Ok((body, referred))
    }

    /// The person sent a message that carries the summary of these tasks: the record says so, in the task it was
    /// sent in.
    pub(super) fn note_referred(&self, task_id: i64, referred: &[(i64, String)]) {
        for (other, name) in referred {
            self.note(
                task_id,
                "person",
                "task.referred",
                json!({"task": task_id, "from_task": other, "name": name}),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summary_is_named_after_its_task() {
        assert_eq!(
            file_name(7, "Find where the answer is kept"),
            "task-7-find-where-the-answer-is-kept.md"
        );
        assert_eq!(file_name(8, "  «Über» -- v2.0!  "), "task-8-ber-v2-0.md");
        assert_eq!(file_name(9, "日本語"), "task-9.md");
        assert!(file_name(10, &"word ".repeat(40)).len() <= "task-10-".len() + 48 + 3);
    }

    #[test]
    fn a_summary_is_never_larger_than_an_attached_file() {
        let (small, cut) = capped("short".to_string());
        assert_eq!((small.as_str(), cut), ("short", false));
        let (big, cut) = capped("é".repeat(MAX_SUMMARY));
        assert!(cut && big.len() <= MAX_SUMMARY && big.ends_with(CUT_NOTE));
    }
}
