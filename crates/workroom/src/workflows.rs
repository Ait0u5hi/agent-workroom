//! Workflows: the steps a work item goes through, made by the person and kept as one YAML file each, in the
//! `workflows/` folder of an organization (`orgs.rs`). The format is in `docs/workflows.md`, and as a JSON Schema
//! in `docs/workflow.schema.json`.
//!
//! ```text
//! workflows/
//!   default.yaml         the workflow a new task of this organization gets, when there is one
//!   build-and-check.yaml
//!   .layout/
//!     build-and-check.json   where the person put each box on a canvas; never read for anything else
//! ```
//!
//! A workflow is a small status machine: steps, each in one of five categories, and the words that lead from one
//! step to another. Workroom has no steps of its own to add: no review, no check and no approval is in a
//! workflow unless its file says so. With no file at all there is the built-in workflow `simple`, whose steps
//! follow what a person does with a task today.
//!
//! What this file promises:
//!
//! - **A file is used whole or not at all.** A key that is not known, a step that is named and not there, a value
//!   of the wrong kind: each is said with its line, and the workflow is not used. Other workflows of the
//!   organization still load.
//! - **A workflow file holds nothing of the machine and widens nothing.** Its keys are a closed set, none for a
//!   sign-in, a rule, the network or a folder. A step names an agent by the id of a named agent of the same
//!   organization, and a prompt by a path that stays inside the organization's folder.
//! - **A command is a list of words**, never a line for a shell, and nothing is filled into it.
//! - **The layout is not the workflow.** The side file may be deleted, or be wrong, and nothing changes but
//!   where the boxes are drawn.
//!
//! What it does not do: run anything. This file reads, checks and writes workflows, and holds the rules that
//! need no engine: how an outcome word is read (`outcome_of_message`, `follow`), and the limits on what runs by
//! itself. `engine/workflows.rs` puts tasks on them and moves them by a person's hand; `engine/actions.rs`
//! carries out their triggers and actions.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::yaml::{self, Entry, Item, Node};
use crate::{agent_files, orgs};

/// The one version of the file this program reads.
pub const SCHEMA: i64 = 1;
/// The built-in workflow: what a task gets where no file says otherwise. No file may have this name.
pub const BUILTIN: &str = "simple";
/// The file of an organization that its new tasks get, when it is there (`default.yaml`).
pub const ORG_DEFAULT: &str = "default";
/// The five kinds of step, in the order a board shows them (`category_rank`; inside one, the file's order). `done` and `stopped` are final.
pub const CATEGORIES: [&str; 5] = ["backlog", "active", "waiting", "done", "stopped"];
/// The keys a workflow file may have.
pub const KEYS: [&str; 7] = [
    "schema",
    "id",
    "name",
    "about",
    "start",
    "steps",
    "schedules",
];
/// What a schedule may say.
pub const SCHEDULE_KEYS: [&str; 9] = [
    "id", "cron", "tz", "title", "prompt", "project", "agent", "overlap", "step",
];
/// What a schedule does when the item it made last has not ended: `skip` this time, or `allow` a second one.
pub const OVERLAPS: [&str; 2] = ["skip", "allow"];
pub const MAX_SCHEDULES: usize = 20;
/// The keys a step may have.
pub const STEP_KEYS: [&str; 12] = [
    "id",
    "name",
    "category",
    "agent",
    "prompt",
    "access",
    "show",
    "max_visits",
    "on_cap",
    "manual",
    "on",
    "outcomes",
];
/// What an agent that is started while an item is in a step may do with the item's work: change it (`write`),
/// or only read it (`read`).
pub const ACCESS: [&str; 2] = ["write", "read"];
pub const ACCESS_READ: &str = "read";
/// What a step can have added to what its agent is told: the change on the item's branch against its base, the
/// last message of the agent that worked on the item before, and the end of the last command's output.
pub const SHOWS: [&str; 3] = ["diff", "last_message", "command_output"];
/// What a step's actions may hang on.
pub const TRIGGERS: [&str; 4] = ["enter", "turn_end", "comment", "children_done"];
/// The actions that are one word.
pub const PLAIN_ACTIONS: [&str; 3] = ["start_agent", "use_outcome", "wait_for_person"];
/// The actions that take a value.
pub const VALUE_ACTIONS: [&str; 3] = ["move_to", "run_command", "create_items"];
/// How often an item may come into a step, where the step does not say.
pub const DEFAULT_MAX_VISITS: i64 = 3;
pub const MAX_VISITS: i64 = 50;
/// How long a command may run, in seconds, where it does not say; and the longest it may say.
pub const DEFAULT_TIMEOUT: i64 = 600;
pub const MAX_TIMEOUT: i64 = 3600;
/// The longest workflow file.
pub const MAX_TEXT: usize = 64 << 10;
/// How many moves a workflow may make on one item by itself, over the item's whole life. Then it stops and the
/// item waits for the person.
pub const MAX_AUTO_MOVES: i64 = 100;
/// How many moves may follow one another with no turn of an agent between them.
pub const MAX_CHAIN: usize = 20;
/// How many items one `create_items` action may make, and how many one item may have made in all.
pub const MAX_ITEMS_PER_ACTION: usize = 20;
pub const MAX_CHILDREN: i64 = 50;
/// How deep made items go: an item, the items it made, and the items those made. The last make none.
pub const MAX_ITEM_DEPTH: i64 = 2;
/// What a line that reports an outcome starts with.
pub const OUTCOME_LINE: &str = "OUTCOME: ";
/// The words a command's end is reported with.
pub const COMMAND_OK: &str = "ok";
pub const COMMAND_FAILED: &str = "failed";
const MAX_STEPS: usize = 50;
const MAX_NAME: usize = 60;
const MAX_ABOUT: usize = 300;
const MAX_LIST: usize = 20;
const MAX_WORD: usize = 40;
const MAX_ARG: usize = 1000;
/// The most workflow files read from one folder.
const MAX_FILES: usize = 200;

/// The built-in workflow, as a file would say it. Its steps follow the task: a person does not drag an item
/// between them, and the words on its arrows are what a person does with a task today.
pub const BUILTIN_TEXT: &str = "\
schema: 1
id: simple
name: Simple
about: To do, doing, done. Its steps follow what you do with the task.
start: todo

steps:
  - id: todo
    name: To do
    category: backlog
    manual: false
    outcomes:
      start: doing
      discard: stopped

  - id: doing
    name: Doing
    category: active
    manual: false
    outcomes:
      merge: done
      discard: stopped

  - id: done
    name: Done
    category: done
    manual: false
    outcomes:
      reopen: doing

  - id: stopped
    name: Stopped
    category: stopped
    manual: false
    outcomes:
      reopen: doing
";

/// One thing that is wrong with a file, or worth a word: where, and what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    /// The line of the file; 0 where it is about the whole file.
    pub line: usize,
    /// The step it is about, by its id; empty for the file.
    pub step: String,
    pub text: String,
}

impl Said {
    pub fn json(&self) -> Value {
        json!({"line": self.line, "step": self.step, "text": self.text})
    }

    /// One line for a person.
    pub fn line_text(&self) -> String {
        match (self.line, self.step.is_empty()) {
            (0, true) => self.text.clone(),
            (0, false) => format!("step {}: {}", self.step, self.text),
            (line, true) => format!("line {line}: {}", self.text),
            (line, false) => format!("line {line}, step {}: {}", self.step, self.text),
        }
    }
}

/// The first of several, as one sentence, with how many more there are.
pub fn first(said: &[Said]) -> String {
    match said {
        [] => String::new(),
        [one] => one.line_text(),
        [one, rest @ ..] => format!("{} (and {} more)", one.line_text(), rest.len()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewItem {
    pub title: String,
    pub prompt: String,
    pub workflow: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    StartAgent,
    UseOutcome,
    WaitForPerson,
    MoveTo(String),
    RunCommand { run: Vec<String>, timeout: i64 },
    CreateItems(Vec<NewItem>),
}

impl Action {
    fn json(&self) -> Value {
        match self {
            Action::StartAgent => json!("start_agent"),
            Action::UseOutcome => json!("use_outcome"),
            Action::WaitForPerson => json!("wait_for_person"),
            Action::MoveTo(step) => json!({"move_to": step}),
            Action::RunCommand { run, timeout } => {
                json!({"run_command": {"run": run, "timeout": timeout}})
            }
            Action::CreateItems(items) => json!({"create_items": items.iter().map(|i| {
                let mut v = json!({"title": i.title});
                if !i.prompt.is_empty() {
                    v["prompt"] = json!(i.prompt);
                }
                if !i.workflow.is_empty() {
                    v["workflow"] = json!(i.workflow);
                }
                v
            }).collect::<Vec<_>>()}),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Step {
    pub id: String,
    pub name: String,
    pub category: String,
    /// A named agent of the same organization, by its id. Empty: none.
    pub agent: String,
    /// A file inside the organization's folder. Empty: none.
    pub prompt: String,
    /// One of `ACCESS`: may an agent that is started here change the item's work? `write` when not said.
    pub access: String,
    /// Words of `SHOWS`, in the file's order: what is added to what the step's agent is told.
    pub show: Vec<String>,
    pub max_visits: i64,
    /// Where an item goes when it has been here `max_visits` times. Empty: not said.
    pub on_cap: String,
    /// May a person move an item here by hand?
    pub manual: bool,
    /// The actions of each trigger, in the file's order.
    pub on: Vec<(String, Vec<Action>)>,
    /// The words that lead on from here, each with the step it leads to, in the file's order.
    pub outcomes: Vec<(String, String)>,
    pub line: usize,
}

impl Step {
    pub fn is_final(&self) -> bool {
        is_final(&self.category)
    }
}

/// A step of these categories ends an item's way.
pub fn is_final(category: &str) -> bool {
    category == "done" || category == "stopped"
}

/// A time at which the workflow gets a new item by itself, where the machine's settings let schedules fire.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Schedule {
    pub id: String,
    /// Five fields (`cron.rs`), in `tz`.
    pub cron: String,
    /// A time zone's name; empty is UTC.
    pub tz: String,
    pub title: String,
    /// The item's text; empty: its title.
    pub prompt: String,
    /// The word a project carries in this machine's settings (`intake = "WORD"`), never a folder.
    pub project: String,
    /// A named agent of the organization the item is made to run as; empty: the project's.
    pub agent: String,
    /// `skip` or `allow`.
    pub overlap: String,
    /// The step its items are made in, whose `enter` list then runs; empty: the workflow's `start`.
    pub step: String,
    pub line: usize,
}

impl Schedule {
    pub fn json(&self) -> Value {
        json!({"id": self.id, "cron": self.cron, "tz": if self.tz.is_empty() { "UTC" } else { &self.tz },
            "title": self.title, "prompt": self.prompt, "project": self.project, "agent": self.agent,
            "overlap": self.overlap, "step": if self.step.is_empty() { Value::Null } else { json!(self.step) }, "line": self.line})
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Workflow {
    pub id: String,
    pub name: String,
    pub about: String,
    pub start: String,
    pub steps: Vec<Step>,
    pub schedules: Vec<Schedule>,
}

/// One arrow of the graph: from a step to a step. `kind` says what makes it: `outcome` (with its word),
/// `move_to` (an action that moves on by itself) or `on_cap`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub word: String,
    pub kind: &'static str,
}

impl Workflow {
    pub fn step(&self, id: &str) -> Option<&Step> {
        self.steps.iter().find(|s| s.id == id)
    }

    /// The file as it was read, with what a step leaves out filled in. An action is as the file writes it: a
    /// word, or a map of one key.
    pub fn json(&self) -> Value {
        let steps: Vec<Value> = self
            .steps
            .iter()
            .map(|s| {
                let mut v = json!({
                    "id": s.id, "name": s.name, "category": s.category, "final": s.is_final(),
                    "max_visits": s.max_visits, "manual": s.manual, "line": s.line,
                    "access": s.access, "show": s.show,
                });
                for (key, text) in [
                    ("agent", &s.agent),
                    ("prompt", &s.prompt),
                    ("on_cap", &s.on_cap),
                ] {
                    if !text.is_empty() {
                        v[key] = json!(text);
                    }
                }
                let on: Map<String, Value> =
                    s.on.iter()
                        .map(|(t, acts)| (t.clone(), acts.iter().map(Action::json).collect()))
                        .collect();
                v["on"] = Value::Object(on);
                v["outcomes"] = Value::Object(
                    s.outcomes
                        .iter()
                        .map(|(w, to)| (w.clone(), json!(to)))
                        .collect(),
                );
                v
            })
            .collect();
        let mut v = json!({"schema": SCHEMA, "id": self.id, "name": self.name, "about": self.about, "start": self.start, "steps": steps});
        // A workflow with none reads as it did before there were schedules.
        if !self.schedules.is_empty() {
            v["schedules"] = self.schedules.iter().map(Schedule::json).collect();
        }
        v
    }

    /// Every arrow, in the file's order: each step's outcome words, then its `move_to` actions, then its
    /// `on_cap`.
    pub fn edges(&self) -> Vec<Edge> {
        let mut out = Vec::new();
        for s in &self.steps {
            for (word, to) in &s.outcomes {
                out.push(Edge {
                    from: s.id.clone(),
                    to: to.clone(),
                    word: word.clone(),
                    kind: "outcome",
                });
            }
            for (_, actions) in &s.on {
                for a in actions {
                    if let Action::MoveTo(to) = a {
                        out.push(Edge {
                            from: s.id.clone(),
                            to: to.clone(),
                            word: String::new(),
                            kind: "move_to",
                        });
                    }
                }
            }
            if !s.on_cap.is_empty() {
                out.push(Edge {
                    from: s.id.clone(),
                    to: s.on_cap.clone(),
                    word: String::new(),
                    kind: "on_cap",
                });
            }
        }
        out
    }

    /// The arrows for a page that draws them: `back` is true for one that leads to its own step or to one
    /// written earlier in the file.
    pub fn edges_json(&self) -> Value {
        let at = |id: &str| self.steps.iter().position(|s| s.id == id).unwrap_or(0);
        self.edges()
            .iter()
            .map(|e| {
                json!({"from": e.from, "to": e.to, "word": e.word, "kind": e.kind, "back": at(&e.to) <= at(&e.from)})
            })
            .collect()
    }

    /// What is worth a word and does not refuse the file.
    fn warnings(&self) -> Vec<Said> {
        let mut out = Vec::new();
        // A step is reached along an arrow from a step that is reached, or by a person's hand.
        let mut reached: BTreeSet<&str> = self
            .steps
            .iter()
            .filter(|s| s.manual || s.id == self.start)
            .map(|s| s.id.as_str())
            .collect();
        let edges = self.edges();
        loop {
            let more: Vec<&str> = edges
                .iter()
                .filter(|e| reached.contains(e.from.as_str()) && !reached.contains(e.to.as_str()))
                .map(|e| e.to.as_str())
                .collect();
            if more.is_empty() {
                break;
            }
            reached.extend(more);
        }
        if !self
            .steps
            .iter()
            .any(|s| s.is_final() && reached.contains(s.id.as_str()))
        {
            out.push(Said {
                line: 0,
                step: String::new(),
                text: "no step of the category done or stopped can be reached from the start, so an item here never ends".into(),
            });
        }
        for s in &self.steps {
            if !reached.contains(s.id.as_str()) {
                out.push(Said {
                    line: s.line,
                    step: s.id.clone(),
                    text:
                        "nothing leads here, and manual is false: no item can come into this step"
                            .into(),
                });
            }
            for (trigger, actions) in &s.on {
                let ends = actions.iter().position(|a| {
                    matches!(
                        a,
                        Action::StartAgent | Action::WaitForPerson | Action::MoveTo(_)
                    )
                });
                if ends.is_some_and(|at| at + 1 < actions.len()) {
                    out.push(Said {
                        line: s.line,
                        step: s.id.clone(),
                        text: format!(
                            "on {trigger}: start_agent, wait_for_person and move_to end their list, so what is written after one is never carried out (what follows a turn belongs under turn_end)"
                        ),
                    });
                }
            }
            // An agent or a prompt on a step is started only by a `start_agent` (docs/workflows.md, How a workflow
            // runs): a step that names one and has none does nothing when an item comes in, which a person who gave
            // the step an agent would not expect.
            let starts =
                s.on.iter()
                    .any(|(_, acts)| acts.contains(&Action::StartAgent));
            if !starts && !s.is_final() && (!s.agent.is_empty() || !s.prompt.is_empty()) {
                let what = if s.agent.is_empty() {
                    "names a prompt, which only start_agent tells an agent".to_string()
                } else {
                    format!("names the agent {}", s.agent)
                };
                out.push(Said {
                    line: s.line,
                    step: s.id.clone(),
                    text: format!(
                        "{what}, and nothing here starts it: no list under on has start_agent, so an item that comes in waits until you write to it (on: enter: [start_agent] starts it when an item comes in)"
                    ),
                });
            }
            let uses =
                s.on.iter()
                    .any(|(_, acts)| acts.contains(&Action::UseOutcome));
            if uses && s.outcomes.is_empty() {
                out.push(Said {
                    line: s.line,
                    step: s.id.clone(),
                    text: "use_outcome is asked for and the step has no outcomes".into(),
                });
            }
            for (_, actions) in &s.on {
                for a in actions {
                    if let Action::RunCommand { run, .. } = a {
                        if run.iter().any(|w| w.contains("{{") || w.contains("${{")) {
                            out.push(Said {
                                line: s.line,
                                step: s.id.clone(),
                                text: "a command's words are passed as they are written: nothing is filled into {{...}}".into(),
                            });
                        }
                    }
                }
            }
        }
        out
    }
}

/// An outcome word that was reported for an item, and by what. Whatever reports one (the last line of an
/// agent's message today, a tool call of the agent's later, a command's end, a person's choice) gives this and
/// nothing more: a word. It names no step, no command and no workflow; where it leads is the step's own
/// `outcomes` (`follow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reported {
    pub word: String,
    /// `message` (the agent's last line), `command` or `person`.
    pub from: &'static str,
}

/// The outcome an agent's last message reports: its last line that is not empty, when that line is exactly
/// `OUTCOME: word`. Anything else reports none, and the answer says why. Nothing is guessed: a word in the
/// middle of the text, in other letters, or with something after it is not an outcome.
pub fn outcome_of_message(text: &str) -> Result<Reported, String> {
    let Some(last) = text.lines().map(str::trim).rfind(|l| !l.is_empty()) else {
        return Err("the agent's last message was empty, so it reported no outcome".into());
    };
    match last.strip_prefix(OUTCOME_LINE) {
        Some(word) if word_ok(word) => Ok(Reported {
            word: word.to_string(),
            from: "message",
        }),
        _ => Err(format!(
            "the agent's last message did not end with a line `{OUTCOME_LINE}word`, so it reported no outcome"
        )),
    }
}

/// An agent's last message without the line that reports its outcome: what the agent said, for the item's note
/// and for the agent of the next step. Only a last line that `outcome_of_message` would read is taken off; a
/// message with no such line is given as it is.
pub fn message_without_outcome(text: &str) -> String {
    let text = text.trim_end();
    let (before, last) = match text.rfind('\n') {
        Some(i) => (&text[..i], &text[i + 1..]),
        None => ("", text),
    };
    match last.trim().strip_prefix(OUTCOME_LINE) {
        Some(word) if word_ok(word) => before.trim_end().to_string(),
        _ => text.to_string(),
    }
}

/// The commit an outcome of a turn is about: the one the task's branch was at when the turn had ended. A turn
/// leaves the branch where it found it, or one commit on: its own, made on the commit it started from
/// (`parent_of_end` is that commit's first parent). Anything else means the work was changed under the turn by
/// something that was not the turn, and the turn's word is about work nobody can name: there is no such commit,
/// and the answer says why.
pub fn commit_of_turn(
    start: &str,
    end: &str,
    own_commit: &str,
    parent_of_end: Option<&str>,
) -> Result<String, String> {
    let short = |sha: &str| sha[..sha.len().min(10)].to_string();
    if start.is_empty() || end.is_empty() {
        return Err(
            "the commit the item's branch was at during the agent's turn is not known".into(),
        );
    }
    if end == start || (own_commit == end && parent_of_end == Some(start)) {
        return Ok(end.to_string());
    }
    Err(format!(
        "the item's branch was at {} when the agent's turn started and at {} when it ended, and that is not the turn's own commit on the one it started from",
        short(start),
        short(end)
    ))
}

/// Is the task's branch (`now`) still at the commit a reported outcome is about? When it is not, the outcome
/// is not followed, and the answer says so in the person's words: `looked` is who looked at the work (`the
/// agent`, `the command`).
pub fn still_at(about: &str, now: &str, looked: &str) -> Result<(), String> {
    let short = |sha: &str| sha[..sha.len().min(10)].to_string();
    if !about.is_empty() && about == now {
        return Ok(());
    }
    Err(format!(
        "the work changed after {looked} looked at it: {looked} saw the commit {} and the item's branch is at {} now",
        if about.is_empty() { "(not known)".to_string() } else { short(about) },
        if now.is_empty() { "(not known)".to_string() } else { short(now) },
    ))
}

/// The words a step offers, as its stored form has them (by the alphabet).
pub fn words_of(step: &Value) -> Vec<String> {
    step["outcomes"]
        .as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

/// Where a word leads from a step (in its stored form), or why it leads nowhere. The word must be one of the
/// step's own, letter for letter.
pub fn follow(step: &Value, word: &str) -> Result<String, String> {
    match step["outcomes"][word].as_str() {
        Some(to) => Ok(to.to_string()),
        None => {
            let have = words_of(step);
            Err(format!(
                "the outcome {word:?} is not one of the step {:?} ({})",
                step["id"].as_str().unwrap_or(""),
                if have.is_empty() {
                    "it has none".to_string()
                } else {
                    format!("it has {}", have.join(", "))
                }
            ))
        }
    }
}

/// May an item that has been in a step `visits` times come into it once more by itself?
pub fn within_cap(step: &Value, visits: i64) -> bool {
    visits < step["max_visits"].as_i64().unwrap_or(DEFAULT_MAX_VISITS)
}

pub fn category_rank(category: &str) -> usize {
    CATEGORIES
        .iter()
        .position(|c| *c == category)
        .unwrap_or(CATEGORIES.len())
}

/// A fixed word of a workflow: a step's id, an outcome, a workflow's own id. A lower-case letter, then
/// lower-case letters, digits and dashes.
pub fn word_ok(word: &str) -> bool {
    let rule = agent::slug::SlugRule {
        max: MAX_WORD,
        letter_first: true,
        trailing_dash: true,
        underscore: false,
    };
    agent::slug::slug_ok(word, rule)
}

const WORD_RULE: &str = "a lower-case letter, then lower-case letters, digits and dashes";

/// A prompt's path as it is written: inside the organization's folder by its words alone. Where links lead is
/// looked at when the organization is known (`check_in`).
pub fn prompt_path_ok(path: &str) -> Result<(), String> {
    if path.is_empty() || path.len() > 200 {
        return Err("prompt is a short path to a file in the organization's folder".into());
    }
    if path.starts_with('/') || path.starts_with('~') || path.contains('\\') {
        return Err(format!(
            "prompt {path:?} must be a path inside the organization's folder, written from that folder (prompts/build.md)"
        ));
    }
    if path.chars().any(char::is_control) {
        return Err("prompt is one line of plain text".into());
    }
    for part in Path::new(path).components() {
        match part {
            Component::Normal(name) if !name.to_string_lossy().starts_with('.') => {}
            _ => {
                return Err(format!(
                    "prompt {path:?} must stay inside the organization's folder: no \"..\", no \".\" and no hidden file"
                ))
            }
        }
    }
    if path.split('/').any(str::is_empty) {
        return Err(format!("prompt {path:?} is not a path to a file"));
    }
    if !(path.ends_with(".md") || path.ends_with(".txt")) {
        return Err(format!(
            "prompt {path:?} must be a .md or .txt file: no other file of the folder is given to an agent"
        ));
    }
    Ok(())
}

/// The reading of one file: what is wrong is gathered, not stopped at, so a person sees all of it at once.
struct Reader {
    wrong: Vec<Said>,
    step: String,
}

impl Reader {
    fn no(&mut self, line: usize, text: impl Into<String>) {
        self.wrong.push(Said {
            line,
            step: self.step.clone(),
            text: text.into(),
        });
    }

    fn map<'a>(&mut self, item: &'a Item, what: &str) -> Option<&'a [Entry]> {
        match &item.node {
            Node::Map(entries) => Some(entries),
            other => {
                self.no(
                    item.line,
                    format!("{what} must be a map of keys, not {}", other.kind()),
                );
                None
            }
        }
    }

    fn list<'a>(&mut self, item: &'a Item, what: &str) -> Option<&'a [Item]> {
        match &item.node {
            Node::Seq(items) if items.len() <= MAX_LIST.max(MAX_STEPS) => Some(items),
            Node::Seq(_) => {
                self.no(item.line, format!("{what} is too long a list"));
                None
            }
            other => {
                self.no(
                    item.line,
                    format!("{what} must be a list, not {}", other.kind()),
                );
                None
            }
        }
    }

    fn text(&mut self, item: &Item, what: &str) -> Option<String> {
        match &item.node {
            Node::Str(s) => Some(s.clone()),
            Node::Int(_) | Node::Float(_) | Node::Bool(_) => {
                self.no(
                    item.line,
                    format!(
                        "{what} must be text, not {}: put it in quotes",
                        item.node.kind()
                    ),
                );
                None
            }
            other => {
                self.no(
                    item.line,
                    format!("{what} must be text, not {}", other.kind()),
                );
                None
            }
        }
    }

    /// One line of plain text, no longer than `max`.
    fn line(&mut self, item: &Item, what: &str, max: usize) -> Option<String> {
        let text = self.text(item, what)?;
        match agent_files::plain(what, &text, max) {
            Ok(()) => Some(text),
            Err(why) => {
                self.no(item.line, why);
                None
            }
        }
    }

    /// A fixed word.
    fn word(&mut self, item: &Item, what: &str) -> Option<String> {
        let text = self.text(item, what)?;
        if word_ok(&text) {
            Some(text)
        } else {
            self.no(item.line, format!("{what} {text:?} must be {WORD_RULE}"));
            None
        }
    }

    fn whole(&mut self, item: &Item, what: &str, min: i64, max: i64) -> Option<i64> {
        match item.node {
            Node::Int(n) if (min..=max).contains(&n) => Some(n),
            _ => {
                self.no(
                    item.line,
                    format!("{what} must be a whole number from {min} to {max}"),
                );
                None
            }
        }
    }

    /// Refuse each key that is not one of `known`.
    fn keys(&mut self, entries: &[Entry], known: &[&str], what: &str) {
        for e in entries {
            if !known.contains(&e.key.as_str()) {
                self.no(
                    e.line,
                    format!("{:?} is not a key {what} has ({})", e.key, known.join(", ")),
                );
            }
        }
    }

    fn action(&mut self, item: &Item) -> Option<Action> {
        let entries = match &item.node {
            Node::Str(word) => {
                return match word.as_str() {
                    "start_agent" => Some(Action::StartAgent),
                    "use_outcome" => Some(Action::UseOutcome),
                    "wait_for_person" => Some(Action::WaitForPerson),
                    w if VALUE_ACTIONS.contains(&w) => {
                        self.no(item.line, format!("{w} needs a value ({w}: ...)"));
                        None
                    }
                    other => {
                        self.no(
                            item.line,
                            format!(
                                "{other:?} is not an action ({}, {})",
                                PLAIN_ACTIONS.join(", "),
                                VALUE_ACTIONS.join(", ")
                            ),
                        );
                        None
                    }
                }
            }
            Node::Map(entries) => entries,
            other => {
                self.no(
                    item.line,
                    format!(
                        "an action is a word or a map of one key, not {}",
                        other.kind()
                    ),
                );
                return None;
            }
        };
        let [one] = entries.as_slice() else {
            self.no(
                item.line,
                "an action is one key with its value: write each action as its own item of the list",
            );
            return None;
        };
        match one.key.as_str() {
            "move_to" => self.word(&one.value, "move_to").map(Action::MoveTo),
            "run_command" => self.run_command(&one.value),
            "create_items" => self.create_items(&one.value),
            w if PLAIN_ACTIONS.contains(&w) => {
                self.no(
                    one.line,
                    format!("{w} takes no value: write the word alone"),
                );
                None
            }
            other => {
                self.no(
                    one.line,
                    format!(
                        "{other:?} is not an action ({}, {})",
                        PLAIN_ACTIONS.join(", "),
                        VALUE_ACTIONS.join(", ")
                    ),
                );
                None
            }
        }
    }

    fn run_command(&mut self, item: &Item) -> Option<Action> {
        if matches!(item.node, Node::Str(_) | Node::Seq(_)) {
            self.no(
                item.line,
                "run_command is a map: run_command: {run: [\"make\", \"test\"], timeout: 600}",
            );
            return None;
        }
        let entries = self.map(item, "run_command")?;
        self.keys(entries, &["run", "timeout"], "run_command");
        let mut run = None;
        let mut timeout = Some(DEFAULT_TIMEOUT);
        for e in entries {
            match e.key.as_str() {
                "run" => {
                    run = match &e.value.node {
                        Node::Str(_) => {
                            self.no(
                                e.value.line,
                                "run is a list of words, the program first ([\"make\", \"test\"]), never one line for a shell",
                            );
                            None
                        }
                        _ => self.list(&e.value, "run").and_then(|words| {
                            let read: Vec<Option<String>> = words
                                .iter()
                                .map(|w| {
                                    let text = self.text(w, "a word of run")?;
                                    if text.len() > MAX_ARG || text.contains('\0') {
                                        self.no(
                                            w.line,
                                            "a word of run is too long, or holds a NUL",
                                        );
                                        return None;
                                    }
                                    Some(text)
                                })
                                .collect();
                            let words: Vec<String> = read.into_iter().collect::<Option<_>>()?;
                            if words.first().is_none_or(|p| p.trim().is_empty()) {
                                self.no(e.value.line, "run must name a program as its first word");
                                return None;
                            }
                            Some(words)
                        }),
                    }
                }
                "timeout" => timeout = self.whole(&e.value, "timeout", 1, MAX_TIMEOUT),
                _ => {}
            }
        }
        if !entries.iter().any(|e| e.key == "run") {
            self.no(item.line, "run_command needs run, a list of words");
        }
        Some(Action::RunCommand {
            run: run?,
            timeout: timeout?,
        })
    }

    fn create_items(&mut self, item: &Item) -> Option<Action> {
        let items = self.list(item, "create_items")?;
        if items.is_empty() {
            self.no(item.line, "create_items needs at least one item");
            return None;
        }
        let mut out = Vec::new();
        let mut whole = true;
        for it in items {
            let Some(entries) = self.map(it, "an item of create_items") else {
                whole = false;
                continue;
            };
            self.keys(
                entries,
                &["title", "prompt", "workflow"],
                "an item of create_items",
            );
            let mut new = NewItem {
                title: String::new(),
                prompt: String::new(),
                workflow: String::new(),
            };
            for e in entries {
                let read = match e.key.as_str() {
                    "title" => self.line(&e.value, "title", 200).map(|t| new.title = t),
                    "prompt" => self.text(&e.value, "prompt").map(|t| {
                        if t.len() > agent_files::MAX_INSTRUCTIONS {
                            self.no(e.value.line, "an item's prompt is too long");
                        }
                        new.prompt = t
                    }),
                    "workflow" => self.word(&e.value, "workflow").map(|t| new.workflow = t),
                    _ => Some(()),
                };
                whole &= read.is_some();
            }
            if new.title.trim().is_empty() {
                self.no(it.line, "an item of create_items needs a title");
                whole = false;
            }
            out.push(new);
        }
        whole.then_some(Action::CreateItems(out))
    }

    fn schedule(&mut self, item: &Item) -> Option<Schedule> {
        let entries = self.map(item, "a schedule")?;
        self.keys(entries, &SCHEDULE_KEYS, "a schedule");
        let mut s = Schedule {
            overlap: OVERLAPS[0].into(),
            line: item.line,
            ..Schedule::default()
        };
        let mut whole = true;
        for e in entries {
            let v = &e.value;
            let read = match e.key.as_str() {
                "id" => self.word(v, "a schedule's id").map(|t| s.id = t),
                "cron" => self.text(v, "cron").and_then(|t| {
                    match crate::cron::Cron::parse(&t) {
                        Ok(_) => {
                            s.cron = t;
                            Some(())
                        }
                        Err(why) => {
                            self.no(v.line, format!("cron: {why}"));
                            None
                        }
                    }
                }),
                "tz" => self.text(v, "tz").and_then(|t| {
                    if crate::cron::zone_name_ok(&t) {
                        s.tz = if t == "UTC" { String::new() } else { t };
                        Some(())
                    } else {
                        self.no(v.line, format!("tz {t:?} is not a time zone's name (such as Europe/Berlin, or UTC)"));
                        None
                    }
                }),
                "title" => self.line(v, "title", 200).map(|t| s.title = t),
                "prompt" => self.text(v, "prompt").map(|t| {
                    if t.len() > agent_files::MAX_INSTRUCTIONS {
                        self.no(v.line, "a schedule's prompt is too long");
                    }
                    s.prompt = t
                }),
                "project" => self
                    .text(v, "project")
                    .and_then(|t| {
                        if word_ok(&t) {
                            s.project = t;
                            Some(())
                        } else {
                            self.no(
                                v.line,
                                format!("project {t:?} must be {WORD_RULE}: the word a project carries in the settings of the machine (intake = \"WORD\"), never a folder"),
                            );
                            None
                        }
                    }),
                "agent" => self.word(v, "agent").map(|t| s.agent = t),
                "step" => self.word(v, "a schedule's step").map(|t| s.step = t),
                "overlap" => self.text(v, "overlap").and_then(|t| {
                    if OVERLAPS.contains(&t.as_str()) {
                        s.overlap = t;
                        Some(())
                    } else {
                        self.no(v.line, format!("overlap is {}, not {t:?}", OVERLAPS.join(" or ")));
                        None
                    }
                }),
                _ => Some(()),
            };
            whole &= read.is_some();
        }
        for (what, empty) in [
            ("an id", s.id.is_empty()),
            ("a cron line (cron: \"0 9 * * 1-5\")", s.cron.is_empty()),
            ("a title", s.title.trim().is_empty()),
            (
                "a project (the word a project carries in the settings of the machine)",
                s.project.is_empty(),
            ),
        ] {
            // What could not be read is said already.
            if empty && whole {
                self.no(item.line, format!("a schedule needs {what}"));
                whole = false;
            }
        }
        whole.then_some(s)
    }

    fn step(&mut self, item: &Item) -> Option<Step> {
        let entries = self.map(item, "a step")?;
        let mut step = Step {
            max_visits: DEFAULT_MAX_VISITS,
            manual: true,
            access: ACCESS[0].to_string(),
            line: item.line,
            ..Step::default()
        };
        // The id first, so everything else that is wrong is said with the step it is in.
        if let Some(e) = entries.iter().find(|e| e.key == "id") {
            step.id = self.word(&e.value, "a step's id").unwrap_or_default();
        } else {
            self.no(item.line, "a step needs an id");
        }
        self.step = step.id.clone();
        self.keys(entries, &STEP_KEYS, "a step");
        for e in entries {
            let v = &e.value;
            match e.key.as_str() {
                "name" => step.name = self.line(v, "name", MAX_NAME).unwrap_or_default(),
                "category" => match self.text(v, "category") {
                    Some(c) if CATEGORIES.contains(&c.as_str()) => step.category = c,
                    Some(c) => self.no(
                        v.line,
                        format!("category {c:?} is not one of {}", CATEGORIES.join(", ")),
                    ),
                    None => {}
                },
                "agent" => match self.text(v, "agent") {
                    Some(a) if agent_files::id_ok(&a) => step.agent = a,
                    Some(a) => self.no(
                        v.line,
                        format!("agent {a:?} must be the id of a named agent of this organization: lower-case letters, digits and dashes"),
                    ),
                    None => {}
                },
                "prompt" => {
                    if let Some(p) = self.text(v, "prompt") {
                        match prompt_path_ok(&p) {
                            Ok(()) => step.prompt = p,
                            Err(why) => self.no(v.line, why),
                        }
                    }
                }
                "access" => match self.text(v, "access") {
                    Some(a) if ACCESS.contains(&a.as_str()) => step.access = a,
                    Some(a) => self.no(
                        v.line,
                        format!("access {a:?} is not one of {}", ACCESS.join(", ")),
                    ),
                    None => {}
                },
                "show" => {
                    let Some(words) = self.list(v, "show") else {
                        continue;
                    };
                    for w in words {
                        match self.text(w, "a word of show") {
                            Some(t) if !SHOWS.contains(&t.as_str()) => self.no(
                                w.line,
                                format!("show {t:?} is not one of {}", SHOWS.join(", ")),
                            ),
                            Some(t) if step.show.contains(&t) => {
                                self.no(w.line, format!("show has {t:?} twice"))
                            }
                            Some(t) => step.show.push(t),
                            None => {}
                        }
                    }
                }
                "max_visits" => {
                    step.max_visits = self
                        .whole(v, "max_visits", 1, MAX_VISITS)
                        .unwrap_or(DEFAULT_MAX_VISITS)
                }
                "on_cap" => step.on_cap = self.word(v, "on_cap").unwrap_or_default(),
                "manual" => match v.node {
                    Node::Bool(b) => step.manual = b,
                    _ => self.no(v.line, "manual must be true or false"),
                },
                "on" => {
                    let Some(triggers) = self.map(v, "on") else {
                        continue;
                    };
                    for t in triggers {
                        if !TRIGGERS.contains(&t.key.as_str()) {
                            self.no(
                                t.line,
                                format!("{:?} is not a trigger ({})", t.key, TRIGGERS.join(", ")),
                            );
                            continue;
                        }
                        let Some(actions) = self.list(&t.value, &format!("on.{}", t.key)) else {
                            continue;
                        };
                        if actions.len() > MAX_LIST {
                            self.no(t.line, format!("on.{} has too many actions", t.key));
                            continue;
                        }
                        let read: Vec<Action> =
                            actions.iter().filter_map(|a| self.action(a)).collect();
                        step.on.push((t.key.clone(), read));
                    }
                }
                "outcomes" => {
                    let Some(words) = self.map(v, "outcomes") else {
                        continue;
                    };
                    if words.len() > MAX_LIST {
                        self.no(v.line, "outcomes has too many words");
                        continue;
                    }
                    for w in words {
                        if !word_ok(&w.key) {
                            self.no(
                                w.line,
                                format!("the outcome word {:?} must be {WORD_RULE}", w.key),
                            );
                            continue;
                        }
                        if let Some(to) = self.word(&w.value, "an outcome's step") {
                            step.outcomes.push((w.key.clone(), to));
                        }
                    }
                }
                _ => {}
            }
        }
        if step.name.trim().is_empty() && entries.iter().all(|e| e.key != "name") {
            self.no(item.line, "a step needs a name");
        } else if step.name.trim().is_empty()
            && !self.wrong.iter().any(|w| w.text.starts_with("name"))
        {
            self.no(item.line, "a step's name is empty");
        }
        if entries.iter().all(|e| e.key != "category") {
            self.no(
                item.line,
                format!("a step needs a category ({})", CATEGORIES.join(", ")),
            );
        }
        self.step.clear();
        Some(step)
    }
}

/// A workflow that was read, and what is worth a word about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub workflow: Workflow,
    pub warnings: Vec<Said>,
}

/// The lines of a workflow file's text that hold something that looks like a key, a token or a password. The file
/// is in an organization's folder, which people copy and keep in git, so nothing of the kind stays in it: the
/// value itself is never said back, only the line it is on.
fn secret_lines(text: &str) -> Vec<usize> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| agent::mcp::looks_like_key(line))
        .map(|(n, _)| n + 1)
        .collect()
}

/// Read a workflow file. `stem` is the file's name without `.yaml`, which the file's own `id` must equal. This
/// looks at the text alone: whether its agents and prompts are there is `check_in`.
pub fn parse(stem: &str, text: &str) -> Result<Parsed, Vec<Said>> {
    let whole = |text: String| {
        vec![Said {
            line: 0,
            step: String::new(),
            text,
        }]
    };
    if text.len() > MAX_TEXT {
        return Err(whole(format!(
            "the file is longer than {} KB",
            MAX_TEXT >> 10
        )));
    }
    // Before the file is read at all: a text with a key in it is refused whatever else it says.
    let secrets = secret_lines(text);
    if !secrets.is_empty() {
        return Err(secrets
            .into_iter()
            .map(|line| Said {
                line,
                step: String::new(),
                text: "the text looks like a key, a token or a password; keep it out of the workflow file, which \
                       travels with the organization's folder"
                    .into(),
            })
            .collect());
    }
    let doc = yaml::load(text).map_err(|why| {
        // The reader says "line N: ..." itself.
        let (line, rest) = why
            .strip_prefix("line ")
            .and_then(|r| r.split_once(": "))
            .and_then(|(n, rest)| Some((n.parse().ok()?, rest.to_string())))
            .unwrap_or((0, why.clone()));
        vec![Said {
            line,
            step: String::new(),
            text: rest,
        }]
    })?;
    let mut r = Reader {
        wrong: Vec::new(),
        step: String::new(),
    };
    let Some(entries) = r.map(&doc, "a workflow file") else {
        return Err(r.wrong);
    };
    r.keys(entries, &KEYS, "a workflow");
    let mut w = Workflow::default();
    let get = |key: &str| entries.iter().find(|e| e.key == key);
    match get("schema") {
        Some(e) if e.value.node == Node::Int(SCHEMA) => {}
        Some(e) => r.no(
            e.value.line,
            format!("schema must be {SCHEMA}: this Workroom reads no other"),
        ),
        None => r.no(0, format!("the file has no schema (schema: {SCHEMA})")),
    }
    match get("id") {
        Some(e) => {
            if let Some(id) = r.word(&e.value, "id") {
                if id != stem {
                    r.no(
                        e.value.line,
                        format!("id is {id:?} and the file is {stem}.yaml: they must be the same"),
                    );
                }
                w.id = id;
            }
        }
        None => r.no(0, "the file has no id (the file's name without .yaml)"),
    }
    match get("name") {
        Some(e) => {
            w.name = r.line(&e.value, "name", MAX_NAME).unwrap_or_default();
            if w.name.trim().is_empty() && r.wrong.iter().all(|s| !s.text.starts_with("name")) {
                r.no(e.value.line, "a workflow's name is empty");
            }
        }
        None => r.no(0, "the file has no name"),
    }
    if let Some(e) = get("about") {
        w.about = r.line(&e.value, "about", MAX_ABOUT).unwrap_or_default();
    }
    let start = get("start");
    match start {
        Some(e) => w.start = r.word(&e.value, "start").unwrap_or_default(),
        None => r.no(
            0,
            "the file has no start (the id of the step a new item is in)",
        ),
    }
    match get("steps") {
        Some(e) => {
            if let Some(items) = r.list(&e.value, "steps") {
                if items.is_empty() {
                    r.no(e.value.line, "a workflow needs at least one step");
                }
                if items.len() > MAX_STEPS {
                    r.no(e.value.line, format!("more than {MAX_STEPS} steps"));
                }
                for item in items.iter().take(MAX_STEPS) {
                    if let Some(step) = r.step(item) {
                        w.steps.push(step);
                    }
                }
            }
        }
        None => r.no(0, "the file has no steps"),
    }
    r.step = String::new();
    if let Some(e) = get("schedules") {
        if let Some(items) = r.list(&e.value, "schedules") {
            if items.len() > MAX_SCHEDULES {
                r.no(e.value.line, format!("more than {MAX_SCHEDULES} schedules"));
            }
            for item in items.iter().take(MAX_SCHEDULES) {
                if let Some(s) = r.schedule(item) {
                    if w.schedules.iter().any(|x| x.id == s.id) {
                        r.no(s.line, format!("the schedule id {:?} is there twice", s.id));
                    }
                    w.schedules.push(s);
                }
            }
        }
    }
    // Every step that is named is there, and no id is there twice.
    let mut seen = BTreeSet::new();
    for s in &w.steps {
        if !s.id.is_empty() && !seen.insert(s.id.clone()) {
            r.wrong.push(Said {
                line: s.line,
                step: s.id.clone(),
                text: format!("the step id {:?} is there twice", s.id),
            });
        }
    }
    let known = |id: &str| id.is_empty() || seen.contains(id);
    if !known(&w.start) {
        r.no(
            start.map_or(0, |e| e.value.line),
            format!("start names the step {:?}, which is not there", w.start),
        );
    }
    // A schedule's step is one a person could move an item into: there, not final, and not one only a move of the
    // workflow's own leads to.
    for sc in &w.schedules {
        if sc.step.is_empty() {
            continue;
        }
        match w.steps.iter().find(|s| s.id == sc.step) {
            None => r.no(
                sc.line,
                format!("the schedule {:?} names the step {:?}, which is not there", sc.id, sc.step),
            ),
            Some(s) if !s.manual || s.is_final() => r.no(
                sc.line,
                format!(
                    "the schedule {:?} makes its items in {:?}, a step {}: name a step an item may be moved into",
                    sc.id,
                    sc.step,
                    if s.manual { "that ends the work" } else { "only the workflow's own moves lead to (manual: false)" }
                ),
            ),
            Some(_) => {}
        }
    }
    for s in &w.steps {
        let mut missing = |what: String, to: &str| {
            if !known(to) {
                r.wrong.push(Said {
                    line: s.line,
                    step: s.id.clone(),
                    text: format!("{what} names the step {to:?}, which is not there"),
                });
            }
        };
        missing("on_cap".into(), &s.on_cap);
        for (word, to) in &s.outcomes {
            missing(format!("the outcome {word}"), to);
        }
        for (trigger, actions) in &s.on {
            for a in actions {
                if let Action::MoveTo(to) = a {
                    missing(format!("move_to in on.{trigger}"), to);
                }
            }
        }
    }
    if !r.wrong.is_empty() {
        r.wrong.sort_by_key(|s| s.line);
        return Err(r.wrong);
    }
    let warnings = w.warnings();
    Ok(Parsed {
        workflow: w,
        warnings,
    })
}

/// The built-in workflow, read from its own text as a file is.
pub fn builtin() -> Workflow {
    parse(BUILTIN, BUILTIN_TEXT)
        .map(|p| p.workflow)
        .unwrap_or_default()
}

/// The folder of an organization's workflows.
pub fn folder_of(root: &Path, org: &str) -> PathBuf {
    orgs::folder_of(root, org).join("workflows")
}

pub fn file_of(root: &Path, org: &str, id: &str) -> PathBuf {
    folder_of(root, org).join(format!("{id}.yaml"))
}

/// What a workflow needs of its organization: each agent it names is a named agent there that can be read, and
/// each prompt is a file inside the organization's folder, wherever links lead. Gives what refuses the workflow,
/// and what is only worth a word.
pub fn check_in(root: &Path, org: &str, w: &Workflow) -> (Vec<Said>, Vec<Said>) {
    let (mut wrong, mut warn) = (Vec::new(), Vec::new());
    let folder = orgs::folder_of(root, org);
    let said = |s: &Step, text: String| Said {
        line: s.line,
        step: s.id.clone(),
        text,
    };
    for s in &w.schedules {
        if !s.agent.is_empty() {
            if let Err(why) = agent_files::load(&orgs::agents_of(root, org), &s.agent) {
                wrong.push(Said {
                    line: s.line,
                    step: String::new(),
                    text: format!("schedule {}: agent {:?}: {why}", s.id, s.agent),
                });
            }
        }
    }
    for s in &w.steps {
        if !s.agent.is_empty() {
            if let Err(why) = agent_files::load(&orgs::agents_of(root, org), &s.agent) {
                wrong.push(said(s, format!("agent {:?}: {why}", s.agent)));
            }
        }
        if !s.prompt.is_empty() {
            if let Err(why) = prompt_in(&folder, org, &s.prompt) {
                wrong.push(said(s, why));
            }
        }
        for (_, actions) in &s.on {
            for a in actions {
                let Action::CreateItems(items) = a else {
                    continue;
                };
                for i in items {
                    if !i.workflow.is_empty()
                        && i.workflow != BUILTIN
                        && !file_of(root, org, &i.workflow).is_file()
                    {
                        warn.push(said(
                            s,
                            format!(
                                "create_items names the workflow {:?}, which this organization does not have",
                                i.workflow
                            ),
                        ));
                    }
                }
            }
        }
    }
    (wrong, warn)
}

/// A prompt's file, by its real place: inside the organization's folder, a plain file, and not too long.
pub fn prompt_in(folder: &Path, org: &str, path: &str) -> Result<PathBuf, String> {
    prompt_path_ok(path)?;
    // The built-in organization's folder is the settings folder, which holds the others.
    if org == orgs::DEFAULT && path.starts_with("orgs/") {
        return Err(format!(
            "prompt {path:?} is in another organization's folder"
        ));
    }
    let inside = std::fs::canonicalize(folder)
        .map_err(|_| "the organization's folder cannot be read".to_string())?;
    let real = std::fs::canonicalize(folder.join(path)).map_err(|_| {
        format!("prompt {path:?}: there is no such file in the organization's folder")
    })?;
    if !real.starts_with(&inside) {
        return Err(format!(
            "prompt {path:?} leads out of the organization's folder (a link), and is not read"
        ));
    }
    // And not, through a link, into the other organizations that folder holds.
    if org == orgs::DEFAULT {
        if let Ok(others) = std::fs::canonicalize(folder.join("orgs")) {
            if real.starts_with(&others) {
                return Err(format!(
                    "prompt {path:?} leads into another organization's folder (a link), and is not read"
                ));
            }
        }
    }
    match std::fs::metadata(&real) {
        Ok(m) if !m.is_file() => Err(format!("prompt {path:?} is not a file")),
        Ok(m) if m.len() > agent_files::MAX_INSTRUCTIONS as u64 => Err(format!(
            "prompt {path:?} is longer than {} KB",
            agent_files::MAX_INSTRUCTIONS >> 10
        )),
        Ok(_) => Ok(real),
        Err(e) => Err(format!("prompt {path:?} cannot be read: {e}")),
    }
}

/// One workflow of an organization: its text as it is, and what it says or why it is not used.
#[derive(Debug, Clone)]
pub struct Listed {
    pub id: String,
    /// None for the built-in one.
    pub file: Option<PathBuf>,
    pub text: String,
    pub sha: String,
    pub read: Result<Parsed, Vec<Said>>,
}

impl Listed {
    pub fn builtin(&self) -> bool {
        self.file.is_none()
    }

    /// The workflow, or why it is not used, in one sentence.
    pub fn usable(&self) -> Result<&Workflow, String> {
        match &self.read {
            Ok(p) => Ok(&p.workflow),
            Err(wrong) => Err(first(wrong)),
        }
    }
}

fn the_builtin() -> Listed {
    Listed {
        id: BUILTIN.into(),
        file: None,
        text: BUILTIN_TEXT.into(),
        sha: ledger::hex::sha256_hex(BUILTIN_TEXT),
        read: parse(BUILTIN, BUILTIN_TEXT),
    }
}

fn read_file(root: &Path, org: &str, file: PathBuf) -> Listed {
    let id = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let whole = |text: &str| {
        Err(vec![Said {
            line: 0,
            step: String::new(),
            text: text.to_string(),
        }])
    };
    let too_long = std::fs::metadata(&file).is_ok_and(|m| m.len() > MAX_TEXT as u64);
    let (text, read) = if too_long {
        (
            String::new(),
            whole("the file is too long to be a workflow"),
        )
    } else {
        match std::fs::read_to_string(&file) {
            Err(e) => (String::new(), whole(&format!("it cannot be read: {e}"))),
            Ok(text) => {
                let read = if id == BUILTIN {
                    whole("simple is the built-in workflow's name: give the file, and its id, another")
                } else if !word_ok(&id) {
                    whole(&format!("its file name must be {WORD_RULE}, then .yaml"))
                } else {
                    parse(&id, &text).and_then(|mut p| {
                        let (wrong, warn) = check_in(root, org, &p.workflow);
                        if wrong.is_empty() {
                            p.warnings.extend(warn);
                            Ok(p)
                        } else {
                            Err(wrong)
                        }
                    })
                };
                (text, read)
            }
        }
    };
    Listed {
        id,
        sha: ledger::hex::sha256_hex(&text),
        text,
        file: Some(file),
        read,
    }
}

/// Every workflow of an organization: the built-in one first, then each `.yaml` file of its folder by name. A
/// file named `.yml` is listed with that said, since it would otherwise be passed over without a word.
pub fn list(root: &Path, org: &str) -> Vec<Listed> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder_of(root, org))
        .map(|read| {
            read.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() || p.is_symlink())
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| !n.to_string_lossy().starts_with('.'))
                        && p.extension().is_some_and(|x| x == "yaml" || x == "yml")
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files.truncate(MAX_FILES);
    let mut out = vec![the_builtin()];
    for file in files {
        if file.extension().is_some_and(|x| x == "yml") {
            let mut l = read_file(root, org, file);
            l.read = Err(vec![Said {
                line: 0,
                step: String::new(),
                text: "a workflow file is named ID.yaml, not .yml".into(),
            }]);
            out.push(l);
        } else {
            out.push(read_file(root, org, file));
        }
    }
    out
}

/// One workflow by its id: the built-in one, or the organization's file. None: there is no such file.
pub fn load(root: &Path, org: &str, id: &str) -> Option<Listed> {
    if id == BUILTIN {
        return Some(the_builtin());
    }
    if !word_ok(id) {
        return None;
    }
    let file = file_of(root, org, id);
    file.is_file().then(|| read_file(root, org, file))
}

/// Whether a project of the organization `org` can name the workflow `id` for its new tasks: the organization has
/// it, and it can be used. Says why not.
pub fn named_usable(root: &Path, org: &str, id: &str) -> Result<(), String> {
    match load(root, org, id) {
        None => Err(format!("the organization {org:?} has no workflow {id:?}")),
        Some(l) => l
            .usable()
            .map(|_| ())
            .map_err(|why| format!("the workflow {id:?} cannot be used: {why}")),
    }
}

/// The workflow a new task of an organization gets where its project names none: the organization's
/// `default.yaml` when it is there, else the built-in one.
pub fn default_of(root: &Path, org: &str) -> &'static str {
    if file_of(root, org, ORG_DEFAULT).is_file() {
        ORG_DEFAULT
    } else {
        BUILTIN
    }
}

/// Write `text` to `path` whole: to a file beside it, then moved into place.
pub fn write_whole(path: &Path, text: &str) -> Result<(), String> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    crate::fsutil::write_atomic(path, text.as_bytes(), crate::fsutil::WriteOpts::PLAIN)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Write a workflow's file with exactly the text given. The text is read first as it will be read from the
/// file: one that would not be used is not written.
pub fn save(root: &Path, org: &str, id: &str, text: &str) -> Result<(PathBuf, Parsed), Vec<Said>> {
    let whole = |text: String| {
        vec![Said {
            line: 0,
            step: String::new(),
            text,
        }]
    };
    if id == BUILTIN {
        return Err(whole(
            "simple is the built-in workflow's name: give yours another id".into(),
        ));
    }
    if !word_ok(id) {
        return Err(whole(format!("a workflow's id must be {WORD_RULE}")));
    }
    let mut parsed = parse(id, text)?;
    let (wrong, warn) = check_in(root, org, &parsed.workflow);
    if !wrong.is_empty() {
        return Err(wrong);
    }
    parsed.warnings.extend(warn);
    let path = file_of(root, org, id);
    write_whole(&path, text).map_err(whole)?;
    Ok((path, parsed))
}

// ------------------------------------------------------------------ the layout side file

/// Where a person put each step's box, by the step's id.
pub type Positions = BTreeMap<String, (f64, f64)>;

/// The farthest from the middle a box may be put.
const MAX_PLACE: f64 = 1_000_000.0;

pub fn layout_file(root: &Path, org: &str, id: &str) -> PathBuf {
    folder_of(root, org)
        .join(".layout")
        .join(format!("{id}.json"))
}

/// Positions out of a JSON value `{"step": {"x": 1, "y": 2}}`, for the steps of `w` only: a step the workflow
/// does not have is passed over. A place that is not two numbers within reach is refused.
pub fn positions_of(w: &Workflow, v: &Value) -> Result<Positions, String> {
    let map = v
        .as_object()
        .ok_or("positions is a map of step ids, each with x and y")?;
    let mut out = Positions::new();
    for (id, place) in map {
        if w.step(id).is_none() {
            continue;
        }
        let num = |k: &str| {
            place[k]
                .as_f64()
                .filter(|n| n.is_finite() && n.abs() <= MAX_PLACE)
        };
        match (num("x"), num("y")) {
            (Some(x), Some(y)) => {
                out.insert(id.clone(), (x, y));
            }
            _ => return Err(format!("the place of {id:?} needs x and y, two numbers")),
        }
    }
    Ok(out)
}

pub fn positions_json(p: &Positions) -> Value {
    Value::Object(
        p.iter()
            .map(|(id, (x, y))| (id.clone(), json!({"x": x, "y": y})))
            .collect(),
    )
}

/// The layout as its file says it: empty when there is no file. A file that is wrong gives no positions and the
/// reason; nothing else depends on it.
pub fn read_layout(root: &Path, org: &str, w: &Workflow) -> (Positions, Option<String>) {
    let file = layout_file(root, org, &w.id);
    let text = match std::fs::metadata(&file) {
        Err(_) => return (Positions::new(), None),
        Ok(m) if m.len() > MAX_TEXT as u64 => {
            return (Positions::new(), Some("the layout file is too long".into()))
        }
        Ok(_) => match std::fs::read_to_string(&file) {
            Ok(t) => t,
            Err(e) => return (Positions::new(), Some(format!("it cannot be read: {e}"))),
        },
    };
    let read = serde_json::from_str::<Value>(&text)
        .map_err(|e| format!("the layout file is not JSON: {e}"))
        .and_then(|v| {
            if v["schema"] != json!(1) {
                return Err("the layout file's schema is not 1".into());
            }
            positions_of(w, &v["positions"])
        });
    match read {
        Ok(p) => (p, None),
        Err(why) => (Positions::new(), Some(why)),
    }
}

pub fn write_layout(root: &Path, org: &str, id: &str, p: &Positions) -> Result<PathBuf, String> {
    let file = layout_file(root, org, id);
    let text = format!(
        "{:#}\n",
        json!({"schema": 1, "positions": positions_json(p)})
    );
    write_whole(&file, &text)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outcome_is_the_last_line_exactly_and_nothing_is_guessed() {
        let word = |text: &str| outcome_of_message(text).map(|r| r.word);
        assert_eq!(word("OUTCOME: done"), Ok("done".into()));
        assert_eq!(
            word("I built it.\n\nOUTCOME: needs-me\n\n  \n"),
            Ok("needs-me".into())
        );
        assert_eq!(word("all good\r\nOUTCOME: ok\r\n"), Ok("ok".into()));
        assert_eq!(outcome_of_message("OUTCOME: done").unwrap().from, "message");
        // Only the last line that is not empty counts.
        for text in [
            "",
            "  \n\n",
            "done",
            "OUTCOME: done\nand one more thing",
            "outcome: done",
            "Outcome: done",
            "OUTCOME:done",
            "OUTCOME:  done",
            "OUTCOME: Done",
            "OUTCOME: done.",
            "OUTCOME: done blocked",
            "**OUTCOME: done**",
            "> OUTCOME: done",
            "The OUTCOME: done",
            "OUTCOME: ",
            "OUTCOME: ../x",
        ] {
            assert!(word(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn a_message_is_kept_without_its_outcome_line_and_with_everything_else() {
        assert_eq!(
            message_without_outcome("Two findings.\n\n1. a.txt\n\nOUTCOME: changes\n\n"),
            "Two findings.\n\n1. a.txt"
        );
        assert_eq!(message_without_outcome("  OUTCOME: done"), "");
        assert_eq!(message_without_outcome(""), "");
        // What is no outcome line stays: a word in the middle, a line that only looks like one.
        for kept in [
            "OUTCOME: done\nand then more",
            "It works.\nOUTCOME: Done.",
            "It works.\n**OUTCOME: done**",
            "No line at all",
        ] {
            assert_eq!(message_without_outcome(kept), kept);
            assert!(outcome_of_message(kept).is_err());
        }
    }

    #[test]
    fn an_outcome_is_about_one_commit_and_holds_only_while_the_branch_is_there() {
        let (a, b, c) = ("a".repeat(40), "b".repeat(40), "c".repeat(40));
        // A turn that committed nothing is about the commit it started on; one that committed, about its commit.
        assert_eq!(commit_of_turn(&a, &a, "", None), Ok(a.clone()));
        assert_eq!(commit_of_turn(&a, &b, &b, Some(&a)), Ok(b.clone()));
        // The branch moved under the turn: by another's commit and none of the turn's, or the turn's own commit
        // was made on something else than the commit the turn started from.
        for moved in [
            commit_of_turn(&a, &b, "", Some(&a)),
            commit_of_turn(&a, &c, &c, Some(&b)),
            commit_of_turn(&a, &c, &b, Some(&a)),
            commit_of_turn(&a, &b, &b, None),
        ] {
            assert!(moved.unwrap_err().contains("not the turn's own commit"));
        }
        assert!(commit_of_turn("", &a, "", None).is_err());
        assert!(commit_of_turn(&a, "", "", None).is_err());
        assert_eq!(still_at(&a, &a, "the agent"), Ok(()));
        let why = still_at(&a, &b, "the agent").unwrap_err();
        assert!(
            why.starts_with("the work changed after the agent looked at it")
                && why.contains("aaaaaaaaaa")
                && why.contains("bbbbbbbbbb"),
            "{why}"
        );
        assert!(
            still_at("", "", "the command").is_err(),
            "a commit nobody knows is not one to hold to"
        );
    }

    #[test]
    fn a_word_leads_only_where_the_step_says() {
        let step = json!({"id": "build", "max_visits": 2, "outcomes": {"done": "check", "blocked": "needs-me"}});
        assert_eq!(follow(&step, "done"), Ok("check".into()));
        assert_eq!(follow(&step, "blocked"), Ok("needs-me".into()));
        let why = follow(&step, "Done").unwrap_err();
        assert!(
            why.contains("\"Done\"") && why.contains("blocked, done"),
            "{why}"
        );
        // A word never names a step by itself.
        assert!(follow(&step, "check").is_err() && follow(&step, "").is_err());
        let bare = json!({"id": "x", "outcomes": {}});
        assert!(follow(&bare, "ok").unwrap_err().contains("it has none"));
        assert_eq!(words_of(&step), ["blocked", "done"]);
    }

    #[test]
    fn the_cap_counts_visits() {
        let step = json!({"id": "build", "max_visits": 2});
        assert!(within_cap(&step, 0) && within_cap(&step, 1));
        assert!(!within_cap(&step, 2) && !within_cap(&step, 9));
        // A stored step always has its cap; one that does not is held to the default.
        assert!(within_cap(&json!({}), DEFAULT_MAX_VISITS - 1));
        assert!(!within_cap(&json!({}), DEFAULT_MAX_VISITS));
    }

    #[test]
    fn the_document_says_the_limits_the_program_holds() {
        let doc = include_str!("../../../docs/workflows.md");
        for said in [
            format!("at most {MAX_AUTO_MOVES} moves"),
            format!("At most {MAX_CHAIN} moves"),
            format!("at most {MAX_ITEMS_PER_ACTION} items an action and {MAX_CHILDREN} in all"),
            format!("`{OUTCOME_LINE}word`"),
        ] {
            assert!(
                doc.contains(&said),
                "docs/workflows.md does not say {said:?}"
            );
        }
    }

    #[test]
    fn what_is_written_after_an_action_that_ends_its_list_is_said() {
        let text = PLAIN.replace(
            "    category: active\n",
            "    category: active\n    on:\n      enter: [start_agent, wait_for_person]\n      turn_end: [use_outcome]\n    outcomes:\n      ok: done\n",
        );
        let p = parse("plain", &text).unwrap();
        assert!(
            p.warnings
                .iter()
                .any(|w| w.step == "doing" && w.text.contains("end their list")),
            "{:?}",
            p.warnings
        );
        let fine = text.replace("[start_agent, wait_for_person]", "[start_agent]");
        assert!(parse("plain", &fine).unwrap().warnings.is_empty());
    }

    const PLAIN: &str = "\
schema: 1
id: plain
name: Plain
start: todo
steps:
  - id: todo
    name: To do
    category: backlog
  - id: doing
    name: Doing
    category: active
  - id: done
    name: Done
    category: done
";

    /// A person's own workflow with a build, a check and an approval: every trigger and action of the format.
    const FULL: &str = "\
schema: 1
id: build-and-check
name: Build and check
about: Builds, runs the tests, then asks me
start: todo

steps:
  - id: todo
    name: To do
    category: backlog

  - id: build
    name: Building
    category: active
    agent: builder
    prompt: prompts/build.md
    max_visits: 4
    on_cap: needs-me
    on:
      enter: [start_agent]
      turn_end: [use_outcome]
      comment: [start_agent]
    outcomes:
      done: check
      blocked: needs-me

  - id: check
    name: Checking
    category: active
    manual: false
    on:
      enter:
        - run_command: { run: [\"make\", \"test\"], timeout: 600 }
        - use_outcome
    outcomes:
      ok: approve
      failed: build

  - id: split
    name: Split up
    category: waiting
    on:
      enter:
        - create_items:
            - title: Write the notes
              prompt: |
                Write the release notes.
                Keep them short.
              workflow: simple
            - title: Tell the others
      children_done:
        - move_to: approve

  - id: approve
    name: Waiting for me
    category: waiting
    on:
      enter: [wait_for_person]
    outcomes:
      approve: finished
      reject: build

  - id: needs-me
    name: Needs me
    category: waiting
    outcomes:
      retry: build
      stop: dropped

  - id: finished
    name: Done
    category: done

  - id: dropped
    name: Stopped
    category: stopped
";

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("workroom-wf-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn refusal(stem: &str, text: &str) -> String {
        match parse(stem, text) {
            Ok(_) => "(it was read)".into(),
            Err(wrong) => wrong
                .iter()
                .map(Said::line_text)
                .collect::<Vec<_>>()
                .join(" | "),
        }
    }

    #[test]
    fn a_schedule_may_name_the_step_its_items_are_made_in() {
        let head = "schema: 1\nid: daily\nname: Daily\nstart: todo\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n  \
                    - id: work\n    name: Working\n    category: active\n  - id: check\n    name: Checking\n    category: active\n    \
                    manual: false\n  - id: done\n    name: Done\n    category: done\n";
        let with = |step: &str| {
            format!("{head}schedules:\n  - id: s\n    cron: \"0 9 * * *\"\n    title: T\n    project: p\n    step: {step}\n")
        };
        let w = parse("daily", &with("work")).unwrap().workflow;
        assert_eq!(w.schedules[0].step, "work");
        assert_eq!(w.json()["schedules"][0]["step"], "work");
        let plain = parse("daily", &with("todo").replace("    step: todo\n", ""))
            .unwrap()
            .workflow;
        assert!(
            plain.schedules[0].step.is_empty() && plain.json()["schedules"][0]["step"].is_null()
        );
        for (step, said) in [
            ("nowhere", "names the step \"nowhere\", which is not there"),
            (
                "check",
                "only the workflow's own moves lead to (manual: false)",
            ),
            ("done", "a step that ends the work"),
            ("Not A Word", "must be"),
        ] {
            let got = refusal("daily", &with(step));
            assert!(got.contains(said), "{step}: {got}");
        }
    }

    #[test]
    fn schedules_read_with_nothing_of_the_machine_in_them() {
        let head = "schema: 1\nid: daily\nname: Daily\nstart: todo\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n";
        let text = format!(
            "{head}schedules:\n  - id: morning\n    cron: \"0 9 * * 1-5\"\n    tz: Europe/Berlin\n    title: Morning look\n    \
             prompt: Read the inbox.\n    project: letters\n    agent: builder\n    overlap: allow\n  - id: hourly\n    \
             cron: \"0 * * * *\"\n    title: Hourly\n    project: letters\n"
        );
        let w = parse("daily", &text).unwrap().workflow;
        assert_eq!(w.schedules.len(), 2);
        let (a, b) = (&w.schedules[0], &w.schedules[1]);
        assert_eq!(
            (
                a.id.as_str(),
                a.cron.as_str(),
                a.tz.as_str(),
                a.title.as_str(),
                a.prompt.as_str(),
                a.project.as_str(),
                a.agent.as_str(),
                a.overlap.as_str()
            ),
            (
                "morning",
                "0 9 * * 1-5",
                "Europe/Berlin",
                "Morning look",
                "Read the inbox.",
                "letters",
                "builder",
                "allow"
            )
        );
        assert_eq!(
            (
                b.tz.as_str(),
                b.prompt.as_str(),
                b.agent.as_str(),
                b.overlap.as_str()
            ),
            ("", "", "", "skip")
        );
        assert_eq!(w.json()["schedules"][1]["tz"], "UTC");
        // A workflow with none reads as it did before there were schedules: the same parsed form.
        let plain = parse("daily", head).unwrap().workflow;
        assert!(plain.schedules.is_empty() && plain.json().get("schedules").is_none());
        // One schedule with a key set to something else, or taken out (`-`), and whatever follows it.
        let one = |key: &str, value: &str, after: &str| {
            let lines: String = [
                ("id", "s"),
                ("cron", "\"0 9 * * *\""),
                ("title", "T"),
                ("project", "p"),
                (key, value),
            ]
            .iter()
            .enumerate()
            .filter(|(i, (k, v))| (*i == 4 || *k != key) && !k.is_empty() && *v != "-")
            .map(|(_, (k, v))| format!("    {k}: {v}\n"))
            .collect();
            refusal("daily", &format!("{head}schedules:\n  -\n{lines}{after}"))
        };
        assert_eq!(one("", "", ""), "(it was read)");
        for (key, value, after, said) in [
            ("project", "/srv/work/letter", "", "never a folder"),
            ("project", "../letter", "", "never a folder"),
            ("cron", "\"61 * * * *\"", "", "cron: minute"),
            ("cron", "\"@daily\"", "", "five fields"),
            ("tz", "/etc/passwd", "", "is not a time zone's name"),
            ("overlap", "queue", "", "overlap is skip or allow"),
            ("agent", "Not A Word", "", "agent \"Not A Word\" must be"),
            ("home", "/srv", "", "\"home\" is not a key a schedule has"),
            ("command", "[\"rm\"]", "", "is not a key a schedule has"),
            (
                "",
                "",
                "  - id: s\n    cron: \"0 9 * * *\"\n    title: T\n    project: p\n",
                "the schedule id \"s\" is there twice",
            ),
            ("cron", "-", "", "a schedule needs a cron line"),
            ("title", "-", "", "a schedule needs a title"),
            ("project", "-", "", "a schedule needs a project"),
            ("id", "-", "", "a schedule needs an id"),
        ] {
            let got = one(key, value, after);
            assert!(got.contains(said), "{key}: {value}: {got}");
        }
        let many: String = (0..=MAX_SCHEDULES)
            .map(|i| {
                format!("  - id: s{i}\n    cron: \"0 9 * * *\"\n    title: T\n    project: p\n")
            })
            .collect();
        let got = refusal("daily", &format!("{head}schedules:\n{many}"));
        assert!(
            got.contains("more than 20 schedules") || got.contains("too long a list"),
            "{got}"
        );
        assert!(refusal("daily", &format!("{head}schedules: daily\n"))
            .contains("schedules must be a list"));
    }

    #[test]
    fn a_plain_board_reads_with_what_it_leaves_out_filled_in() {
        let p = parse("plain", PLAIN).unwrap();
        assert_eq!(p.warnings, []);
        let w = p.workflow;
        assert_eq!((w.id.as_str(), w.start.as_str()), ("plain", "todo"));
        assert_eq!(w.steps.len(), 3);
        assert!(w
            .steps
            .iter()
            .all(|s| s.manual && s.max_visits == DEFAULT_MAX_VISITS));
        assert_eq!(w.edges(), []);
        assert!(w.step("done").unwrap().is_final() && !w.step("doing").unwrap().is_final());
        assert_eq!(w.steps[1].line, 9);
    }

    #[test]
    fn a_step_says_what_its_agent_may_do_with_the_work() {
        let p = parse("plain", PLAIN).unwrap();
        assert!(
            p.workflow.steps.iter().all(|s| s.access == "write"),
            "a step that does not say changes the work, as before"
        );
        let text = PLAIN.replacen(
            "    category: active\n",
            "    category: active\n    access: read\n",
            1,
        );
        assert_ne!(text, PLAIN);
        let p = parse("plain", &text).unwrap();
        assert_eq!(p.warnings, []);
        assert_eq!(p.workflow.step("doing").unwrap().access, ACCESS_READ);
        let json = p.workflow.json();
        assert_eq!(json["steps"][1]["access"], "read");
        assert_eq!(json["steps"][0]["access"], "write");
    }

    #[test]
    fn a_step_says_what_its_agent_is_shown() {
        let p = parse("plain", PLAIN).unwrap();
        assert!(
            p.workflow.steps.iter().all(|s| s.show.is_empty()),
            "a step that does not say is shown nothing more, as before"
        );
        let text = PLAIN.replacen(
            "    category: active\n",
            "    category: active\n    show: [last_message, diff, command_output]\n",
            1,
        );
        assert_ne!(text, PLAIN);
        let p = parse("plain", &text).unwrap();
        assert_eq!(p.warnings, []);
        let step = p.workflow.step("doing").unwrap();
        assert_eq!(step.show, ["last_message", "diff", "command_output"]);
        let json = p.workflow.json();
        assert_eq!(
            json["steps"][1]["show"],
            json!(["last_message", "diff", "command_output"])
        );
        assert_eq!(json["steps"][0]["show"], json!([]));
    }

    #[test]
    fn every_trigger_and_action_reads_and_the_arrows_come_from_the_steps() {
        let p = parse("build-and-check", FULL).unwrap();
        assert_eq!(p.warnings, [], "{:?}", p.warnings);
        let w = p.workflow;
        let build = w.step("build").unwrap();
        assert_eq!(
            (
                build.agent.as_str(),
                build.prompt.as_str(),
                build.max_visits
            ),
            ("builder", "prompts/build.md", 4)
        );
        assert_eq!(build.on[0], ("enter".to_string(), vec![Action::StartAgent]));
        assert_eq!(
            w.step("check").unwrap().on[0].1,
            [
                Action::RunCommand {
                    run: vec!["make".into(), "test".into()],
                    timeout: 600
                },
                Action::UseOutcome
            ]
        );
        assert!(!w.step("check").unwrap().manual);
        match &w.step("split").unwrap().on[0].1[0] {
            Action::CreateItems(items) => {
                assert_eq!(items.len(), 2);
                assert_eq!(
                    items[0].prompt,
                    "Write the release notes.\nKeep them short.\n"
                );
                assert_eq!(items[0].workflow, "simple");
            }
            other => panic!("{other:?}"),
        }
        let edges: Vec<String> = w
            .edges()
            .iter()
            .map(|e| format!("{}-{}->{}:{}", e.from, e.word, e.to, e.kind))
            .collect();
        assert_eq!(
            edges,
            [
                "build-done->check:outcome",
                "build-blocked->needs-me:outcome",
                "build-->needs-me:on_cap",
                "check-ok->approve:outcome",
                "check-failed->build:outcome",
                "split-->approve:move_to",
                "approve-approve->finished:outcome",
                "approve-reject->build:outcome",
                "needs-me-retry->build:outcome",
                "needs-me-stop->dropped:outcome",
            ]
        );
        let drawn = w.edges_json();
        assert_eq!(drawn[4]["back"], true, "check -> build leads back");
        assert_eq!(drawn[0]["back"], false);
        // The board: by category in the fixed order, then as the file has them.
        let mut board: Vec<&Step> = w.steps.iter().collect();
        board.sort_by_key(|s| category_rank(&s.category));
        let board: Vec<&str> = board.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            board,
            ["todo", "build", "check", "split", "approve", "needs-me", "finished", "dropped"]
        );
        // As JSON an action is what the file writes.
        let v = w.json();
        assert_eq!(v["steps"][1]["on"]["enter"], json!(["start_agent"]));
        assert_eq!(
            v["steps"][2]["on"]["enter"][0],
            json!({"run_command": {"run": ["make", "test"], "timeout": 600}})
        );
        assert_eq!(v["steps"][4]["outcomes"]["reject"], "build");
    }

    #[test]
    fn the_built_in_workflow_reads_as_a_file_and_follows_the_task() {
        let p = parse(BUILTIN, BUILTIN_TEXT).unwrap();
        assert_eq!(p.warnings, [], "{:?}", p.warnings);
        let w = builtin();
        let steps: Vec<(&str, &str)> = w
            .steps
            .iter()
            .map(|s| (s.id.as_str(), s.category.as_str()))
            .collect();
        assert_eq!(
            steps,
            [
                ("todo", "backlog"),
                ("doing", "active"),
                ("done", "done"),
                ("stopped", "stopped")
            ]
        );
        assert!(
            w.steps.iter().all(|s| !s.manual),
            "its steps follow the task"
        );
        // Every state a task has is a step of it: one never started is to do, a merged one done, a discarded one
        // stopped, and everything between doing.
        use crate::task_state::TaskState;
        for (state, step) in [
            (TaskState::New, "todo"),
            (TaskState::Working, "doing"),
            (TaskState::Idle, "doing"),
            (TaskState::Merged, "done"),
            (TaskState::Discarded, "stopped"),
        ] {
            assert_eq!(state.step(), step);
            assert!(w.step(state.step()).is_some());
        }
        assert_eq!(w.start, TaskState::New.step());
        assert_eq!(ledger::hex::sha256_hex(BUILTIN_TEXT).len(), 64);
    }

    #[test]
    fn each_thing_that_is_wrong_refuses_the_file_and_says_where() {
        let with = |old: &str, new: &str| {
            assert!(FULL.contains(old), "{old}");
            FULL.replacen(old, new, 1)
        };
        let cases: Vec<(String, &str)> = vec![
            // A key that is not known, at each level.
            (
                with("start: todo", "start: todo\nsecrets: [KEY]"),
                "line 6: \"secrets\" is not a key a workflow has",
            ),
            (
                with("    agent: builder", "    agent: builder\n    model: big"),
                "step build: \"model\" is not a key a step has",
            ),
            (
                with(
                    "    agent: builder",
                    "    agent: builder\n    egress: example.com:443",
                ),
                "\"egress\" is not a key a step has",
            ),
            // What an agent may do with the work: the words Workroom has, and no other.
            (
                with(
                    "    agent: builder",
                    "    agent: builder\n    access: admin",
                ),
                "step build: access \"admin\" is not one of write, read",
            ),
            (
                with(
                    "    agent: builder",
                    "    agent: builder\n    access: [read]",
                ),
                "step build: access must be text",
            ),
            // What its agent is shown: the words Workroom has, each once.
            (
                with(
                    "    agent: builder",
                    "    agent: builder\n    show: [diff, secrets]",
                ),
                "step build: show \"secrets\" is not one of diff, last_message, command_output",
            ),
            (
                with(
                    "    agent: builder",
                    "    agent: builder\n    show: [diff, diff]",
                ),
                "step build: show has \"diff\" twice",
            ),
            (
                with("    agent: builder", "    agent: builder\n    show: diff"),
                "step build: show must be a list",
            ),
            (
                with("timeout: 600 }", "timeout: 600, shell: true }"),
                "\"shell\" is not a key run_command has",
            ),
            (
                with(
                    "- title: Tell the others",
                    "- title: Tell the others\n              agent: x",
                ),
                "\"agent\" is not a key an item of create_items has",
            ),
            (
                with("comment: [start_agent]", "push: [start_agent]"),
                "\"push\" is not a trigger",
            ),
            (
                with("comment: [start_agent]", "comment: [merge]"),
                "\"merge\" is not an action",
            ),
            (
                with("- move_to: approve", "- merge: now"),
                "\"merge\" is not an action",
            ),
            // A step that is named and not there.
            (
                with("start: todo", "start: nowhere"),
                "start names the step \"nowhere\", which is not there",
            ),
            (
                with("on_cap: needs-me", "on_cap: nowhere"),
                "step build: on_cap names the step \"nowhere\"",
            ),
            (
                with("done: check", "done: nowhere"),
                "the outcome done names the step \"nowhere\"",
            ),
            (
                with("- move_to: approve", "- move_to: nowhere"),
                "move_to in on.children_done names the step \"nowhere\"",
            ),
            // Ids and words.
            (
                with("  - id: check", "  - id: build"),
                "the step id \"build\" is there twice",
            ),
            (
                with("  - id: check", "  - id: Check"),
                "a step's id \"Check\" must be a lower-case letter",
            ),
            (
                with("  - id: check", "  - id: 2check"),
                "must be a lower-case letter",
            ),
            (
                with("      ok: approve", "      OK: approve"),
                "the outcome word \"OK\" must be",
            ),
            (
                with("      ok: approve", "      all_good: approve"),
                "the outcome word \"all_good\"",
            ),
            (
                with("category: waiting", "category: review"),
                "category \"review\" is not one of backlog, active, waiting, done, stopped",
            ),
            (
                with("category: waiting", "category: in_progress"),
                "is not one of",
            ),
            // Values of the wrong kind.
            (with("schema: 1", "schema: 2"), "schema must be 1"),
            (with("schema: 1", "schema: \"1\""), "schema must be 1"),
            (with("schema: 1\n", ""), "the file has no schema"),
            (
                with("name: Build and check", "name: 7"),
                "name must be text, not a number: put it in quotes",
            ),
            (with("name: Build and check\n", ""), "the file has no name"),
            (
                with("name: Build and check", "name: \"\""),
                "a workflow's name is empty",
            ),
            (
                with("    name: Building\n", ""),
                "step build: a step needs a name",
            ),
            (
                with("    name: Building", "    name: \"a\\nb\""),
                "name is one line of plain text",
            ),
            (
                with("    category: active\n    agent", "    agent"),
                "step build: a step needs a category",
            ),
            (
                with("max_visits: 4", "max_visits: 0"),
                "max_visits must be a whole number from 1 to 50",
            ),
            (with("max_visits: 4", "max_visits: 51"), "from 1 to 50"),
            (
                with("max_visits: 4", "max_visits: 2.5"),
                "max_visits must be a whole number",
            ),
            (
                with("max_visits: 4", "max_visits: many"),
                "max_visits must be a whole number",
            ),
            (
                with("manual: false", "manual: no"),
                "manual must be true or false",
            ),
            (
                with("agent: builder", "agent: The Builder"),
                "agent \"The Builder\" must be the id of a named agent",
            ),
            (
                with("agent: builder", "agent: ../other/agents/x"),
                "must be the id of a named agent",
            ),
            // A command is a list of words.
            (
                with("run: [\"make\", \"test\"]", "run: make test"),
                "run is a list of words, the program first",
            ),
            (
                with(
                    "run_command: { run: [\"make\", \"test\"], timeout: 600 }",
                    "run_command: make test",
                ),
                "run_command is a map",
            ),
            (
                with(
                    "run_command: { run: [\"make\", \"test\"], timeout: 600 }",
                    "run_command: [make, test]",
                ),
                "run_command is a map",
            ),
            (
                with("run: [\"make\", \"test\"]", "run: []"),
                "run must name a program",
            ),
            (
                with("run: [\"make\", \"test\"]", "run: [make, 3]"),
                "a word of run must be text, not a number",
            ),
            (
                with("run: [\"make\", \"test\"]", "run: [make, [a]]"),
                "a word of run must be text, not a list",
            ),
            (
                with("run: [\"make\", \"test\"], ", ""),
                "run_command needs run",
            ),
            (
                with("timeout: 600", "timeout: 0"),
                "timeout must be a whole number from 1 to 3600",
            ),
            (
                with("timeout: 600", "timeout: 99999"),
                "timeout must be a whole number",
            ),
            (
                with("enter: [start_agent]", "enter: start_agent"),
                "on.enter must be a list",
            ),
            (
                with("enter: [start_agent]", "enter: [{start_agent: true}]"),
                "start_agent takes no value",
            ),
            (
                with("enter: [start_agent]", "enter: [move_to]"),
                "move_to needs a value",
            ),
            (
                with(
                    "enter: [start_agent]",
                    "enter: [{move_to: check, use_outcome: x}]",
                ),
                "an action is one key",
            ),
            (
                with("- title: Tell the others", "- prompt: Tell the others"),
                "an item of create_items needs a title",
            ),
            (
                with("workflow: simple", "workflow: ../x"),
                "workflow \"../x\" must be",
            ),
            // A prompt stays inside the organization's folder.
            (
                with("prompts/build.md", "/etc/passwd"),
                "must be a path inside the organization's folder",
            ),
            (
                with("prompts/build.md", "../other/build.md"),
                "must stay inside the organization's folder",
            ),
            (
                with("prompts/build.md", "prompts/../../build.md"),
                "must stay inside",
            ),
            (
                with("prompts/build.md", "~/build.md"),
                "must be a path inside",
            ),
            (
                with("prompts/build.md", "prompts/.hidden.md"),
                "no hidden file",
            ),
            (
                with("prompts/build.md", "config.toml"),
                "must be a .md or .txt file",
            ),
            (
                with("prompts/build.md", "prompts\\\\build.md"),
                "must be a path inside",
            ),
            // The strict part of YAML.
            (
                with("category: backlog", "category: &c backlog"),
                "an anchor",
            ),
            (with("category: waiting", "category: *c"), "not YAML"),
            (with("name: Build and check", "name: !!str Build"), "a tag"),
            (format!("{FULL}---\nschema: 1\n"), "a second document"),
            (
                with("start: todo", "start: todo\nstart: build"),
                "the key \"start\" is there twice",
            ),
            (with("steps:", "steps: {}\nwas:"), "steps must be a list"),
            ("- a\n- b\n".to_string(), "a workflow file must be a map"),
            (String::new(), "a workflow file must be a map"),
            (
                format!("{FULL}#{}\n", "x".repeat(MAX_TEXT)),
                "longer than 64 KB",
            ),
        ];
        for (text, why) in &cases {
            let said = refusal("build-and-check", text);
            assert!(said.contains(why), "wanted {why:?}, got: {said}");
        }
        // The file's name is the id.
        assert!(
            refusal("other", FULL).contains("id is \"build-and-check\" and the file is other.yaml")
        );
        // Everything that is wrong is said at once, each with its line.
        let two = with("start: todo", "start: nowhere").replace("max_visits: 4", "max_visits: 0");
        let wrong = parse("build-and-check", &two).unwrap_err();
        assert_eq!(wrong.len(), 2, "{wrong:?}");
        assert_eq!((wrong[0].line, wrong[1].line), (5, 17));
        assert_eq!(wrong[1].step, "build");
        assert!(first(&wrong).ends_with("(and 1 more)"));
    }

    /// A made-up value that has the shape of a key (a long run of letters and digits) and of no real vendor's, so
    /// that no scanner reads this file as holding one.
    fn made_up_key() -> String {
        "k3".repeat(21)
    }

    #[test]
    fn a_text_that_looks_like_a_key_refuses_the_file_and_names_the_line() {
        let key = made_up_key();
        assert!(agent::mcp::looks_like_key(&key));
        let with = |old: &str, new: String| {
            assert!(FULL.contains(old), "{old}");
            FULL.replacen(old, &new, 1)
        };
        for text in [
            // A word of a command.
            with(
                "run: [\"make\", \"test\"]",
                format!("run: [\"make\", \"test\", \"{key}\"]"),
            ),
            // A step's name.
            with("    name: Checking", format!("    name: Check {key}")),
            // A comment, which the reader never sees at all.
            with("steps:\n", format!("steps:\n  # {key}\n")),
        ] {
            let line = text.lines().position(|l| l.contains(key.as_str())).unwrap() + 1;
            let said = refusal("build-and-check", &text);
            assert!(said.contains(&format!("line {line}:")), "{said}");
            assert!(said.contains("looks like a key"), "{said}");
            assert!(
                !said.contains(key.as_str()),
                "the value is said back: {said}"
            );
        }
    }

    #[test]
    fn a_workflow_that_says_the_word_basic_is_read_and_a_key_in_it_is_not() {
        // A `Basic` or `Bearer` word is a secret in a tool's environment, but a workflow file holds prose of its
        // own: "about: A basic board" and a comment saying so are not a key.
        for text in [
            FULL.replace(
                "about: Builds, runs the tests, then asks me",
                "about: A basic board, with a bearer of news",
            ),
            FULL.replace("steps:\n", "steps:\n  # basic checks\n"),
        ] {
            let read = parse("build-and-check", &text);
            assert!(read.is_ok(), "{:?}", read.unwrap_err());
        }
        // A key is still refused, whatever the word beside it.
        let text = FULL.replace(
            "about: Builds, runs the tests, then asks me",
            &format!("about: a basic board, {}", made_up_key()),
        );
        assert!(refusal("build-and-check", &text).contains("looks like a key"));
    }

    #[test]
    fn the_examples_of_the_documents_hold_nothing_that_looks_like_a_key() {
        let example = include_str!("../../../docs/examples/workflows/build-and-review.yaml");
        assert!(
            secret_lines(example).is_empty(),
            "{:?}",
            secret_lines(example)
        );
        let read = parse("build-and-review", example);
        assert!(read.is_ok(), "{:?}", read.unwrap_err());

        let doc = include_str!("../../../docs/workflows.md");
        let mut found = 0;
        for block in doc.split("```yaml\n").skip(1) {
            let text = block.split("```").next().unwrap();
            if !text.starts_with("schema: 1") {
                continue;
            }
            assert!(
                secret_lines(text).is_empty(),
                "a key looks like it is in a printed example"
            );
            found += 1;
        }
        assert!(found >= 2, "the examples of docs/workflows.md");
        assert!(secret_lines(BUILTIN_TEXT).is_empty());
    }

    #[test]
    fn a_workflow_no_item_can_end_in_is_read_with_a_warning() {
        let open = PLAIN.replace("category: done", "category: waiting");
        let p = parse("plain", &open).unwrap();
        assert!(
            p.warnings[0].text.contains("never ends"),
            "{:?}",
            p.warnings
        );
        // A final step no arrow leads to, where a person may not put an item either.
        let shut = PLAIN.replace("category: done", "category: done\n    manual: false");
        let p = parse("plain", &shut).unwrap();
        assert_eq!(p.warnings.len(), 2, "{:?}", p.warnings);
        assert!(p.warnings[1].text.contains("nothing leads here") && p.warnings[1].step == "done");
        // An arrow reaches it.
        let led = shut.replace(
            "category: active",
            "category: active\n    outcomes: {ok: done}",
        );
        assert_eq!(parse("plain", &led).unwrap().warnings, []);
        let asked = PLAIN.replace(
            "category: active",
            "category: active\n    on: {turn_end: [use_outcome, {run_command: {run: [echo, \"{{item.title}}\"]}}]}",
        );
        let p = parse("plain", &asked).unwrap();
        let texts: Vec<&str> = p.warnings.iter().map(|w| w.text.as_str()).collect();
        assert!(
            texts[0].contains("no outcomes") && texts[1].contains("nothing is filled into"),
            "{texts:?}"
        );
        // A command that does not say how long it may run gets the default.
        assert_eq!(
            p.workflow.steps[1].on[0].1[1],
            Action::RunCommand {
                run: vec!["echo".into(), "{{item.title}}".into()],
                timeout: DEFAULT_TIMEOUT
            }
        );
    }

    #[test]
    fn a_step_with_an_agent_that_nothing_starts_is_read_with_a_warning() {
        // What the graph editor wrote before: an agent on a step, arrows out of it, and no `on`.
        let idle = PLAIN.replace(
            "category: active",
            "category: active\n    agent: planner\n    outcomes:\n      next: done",
        );
        let p = parse("plain", &idle).unwrap();
        assert_eq!(p.warnings.len(), 1, "{:?}", p.warnings);
        assert_eq!(p.warnings[0].step, "doing");
        assert!(
            p.warnings[0].text.contains("names the agent planner")
                && p.warnings[0].text.contains("nothing here starts it"),
            "{:?}",
            p.warnings
        );
        // A prompt with no agent is told by start_agent alone, too.
        let told = PLAIN.replace(
            "category: active",
            "category: active\n    prompt: prompts/doing.md",
        );
        let p = parse("plain", &told).unwrap();
        assert!(
            p.warnings.len() == 1 && p.warnings[0].text.contains("names a prompt"),
            "{:?}",
            p.warnings
        );
        // A start under any trigger is a start: on entering, or when the person writes.
        for on in ["enter: [start_agent]", "comment: [start_agent]"] {
            let started = idle.replace(
                "    outcomes:",
                &format!("    on:\n      {on}\n      turn_end: [use_outcome]\n    outcomes:"),
            );
            assert_eq!(parse("plain", &started).unwrap().warnings, [], "{on}");
        }
        // A final step's agent starts nothing anyway: no word about it.
        let last = PLAIN.replace("category: done", "category: done\n    agent: planner");
        assert_eq!(parse("plain", &last).unwrap().warnings, []);
    }

    #[test]
    fn a_workflow_is_checked_against_its_organization_and_a_wrong_one_is_left_out_alone() {
        let root = scratch("org");
        let folder = folder_of(&root, orgs::DEFAULT);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(root.join("agents")).unwrap();
        std::fs::create_dir_all(root.join("prompts")).unwrap();
        // With no file there is the built-in one, and it is the default.
        let all = list(&root, orgs::DEFAULT);
        assert_eq!(all.len(), 1);
        assert!(all[0].builtin() && all[0].id == BUILTIN && all[0].read.is_ok());
        assert_eq!(default_of(&root, orgs::DEFAULT), BUILTIN);

        // The agent and the prompt it names are not there yet.
        let wrong = save(&root, orgs::DEFAULT, "build-and-check", FULL).unwrap_err();
        assert!(first(&wrong).contains("agent \"builder\""), "{wrong:?}");
        assert!(
            !file_of(&root, orgs::DEFAULT, "build-and-check").exists(),
            "a refused text is not written"
        );
        std::fs::write(
            root.join("agents/builder.md"),
            "---\nname: Builder\nkind: claude\n---\nBuild.\n",
        )
        .unwrap();
        let wrong = save(&root, orgs::DEFAULT, "build-and-check", FULL).unwrap_err();
        assert!(first(&wrong).contains("there is no such file"), "{wrong:?}");
        std::fs::write(root.join("prompts/build.md"), "Build it.\n").unwrap();
        let (file, parsed) = save(&root, orgs::DEFAULT, "build-and-check", FULL).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            FULL,
            "the text is written as it was given"
        );
        assert_eq!(parsed.warnings, []);

        // A prompt that is a link out of the folder is not read, whatever its name says.
        let outside = scratch("outside");
        std::fs::write(outside.join("secret.md"), "x").unwrap();
        std::os::unix::fs::symlink(outside.join("secret.md"), root.join("prompts/link.md"))
            .unwrap();
        std::os::unix::fs::symlink(&outside, root.join("prompts/far")).unwrap();
        for path in ["prompts/link.md", "prompts/far/secret.md"] {
            let text = FULL.replace("prompts/build.md", path);
            let wrong = save(&root, orgs::DEFAULT, "build-and-check", &text).unwrap_err();
            assert!(
                first(&wrong).contains("leads out of the organization's folder"),
                "{path}: {wrong:?}"
            );
        }
        // A link that stays inside is a file of the folder.
        std::os::unix::fs::symlink(root.join("prompts/build.md"), root.join("prompts/same.md"))
            .unwrap();
        assert!(prompt_in(&root, orgs::DEFAULT, "prompts/same.md").is_ok());
        assert!(prompt_in(&root, orgs::DEFAULT, "orgs/other/prompts/x.md")
            .unwrap_err()
            .contains("another organization"));
        // Nor through a link whose own name does not say so.
        std::fs::create_dir_all(root.join("orgs/other/prompts")).unwrap();
        std::fs::write(root.join("orgs/other/prompts/x.md"), "theirs").unwrap();
        std::os::unix::fs::symlink(root.join("orgs/other/prompts"), root.join("prompts/theirs"))
            .unwrap();
        std::os::unix::fs::symlink("../orgs/other/prompts/x.md", root.join("prompts/one.md"))
            .unwrap();
        for path in ["prompts/theirs/x.md", "prompts/one.md"] {
            assert!(
                prompt_in(&root, orgs::DEFAULT, path)
                    .unwrap_err()
                    .contains("into another organization's folder"),
                "{path}"
            );
        }
        // Their own folder is theirs to name.
        assert!(prompt_in(&root.join("orgs/other"), "other", "prompts/x.md").is_ok());
        assert!(prompt_in(&root, orgs::DEFAULT, "prompts").is_err());
        std::fs::write(
            root.join("prompts/long.md"),
            "x".repeat(agent_files::MAX_INSTRUCTIONS + 1),
        )
        .unwrap();
        assert!(prompt_in(&root, orgs::DEFAULT, "prompts/long.md")
            .unwrap_err()
            .contains("longer"));

        // Files by hand: one wrong, one with the built-in one's name, one .yml, and things that are no workflow.
        std::fs::write(folder.join("plain.yaml"), PLAIN).unwrap();
        std::fs::write(
            folder.join("broken.yaml"),
            PLAIN.replace("id: plain", "id: broken\nrules: allow"),
        )
        .unwrap();
        std::fs::write(
            folder.join("simple.yaml"),
            PLAIN.replace("id: plain", "id: simple"),
        )
        .unwrap();
        std::fs::write(
            folder.join("old.yml"),
            PLAIN.replace("id: plain", "id: old"),
        )
        .unwrap();
        std::fs::write(folder.join("Not Ok.yaml"), PLAIN).unwrap();
        std::fs::write(folder.join("README.md"), "notes").unwrap();
        std::fs::write(folder.join(".hidden.yaml"), "x").unwrap();
        let all = list(&root, orgs::DEFAULT);
        let seen: Vec<(&str, bool)> = all
            .iter()
            .map(|l| (l.id.as_str(), l.read.is_ok()))
            .collect();
        assert_eq!(
            seen,
            [
                ("simple", true),
                ("Not Ok", false),
                ("broken", false),
                ("build-and-check", true),
                ("old", false),
                ("plain", true),
                ("simple", false)
            ]
        );
        let why = |i: usize| all[i].usable().unwrap_err();
        assert!(why(1).contains("file name"), "{}", why(1));
        assert!(why(2).contains("\"rules\" is not a key"), "{}", why(2));
        assert!(why(4).contains("not .yml"), "{}", why(4));
        assert!(why(6).contains("built-in"), "{}", why(6));
        assert_eq!(all[5].sha, ledger::hex::sha256_hex(PLAIN));
        // By id: the built-in one is never the file of its name; a name that is no id finds nothing.
        assert!(load(&root, orgs::DEFAULT, BUILTIN).unwrap().builtin());
        assert!(load(&root, orgs::DEFAULT, "plain").unwrap().read.is_ok());
        assert!(load(&root, orgs::DEFAULT, "broken").unwrap().read.is_err());
        for none in ["nobody", "../plain", "Not Ok", "", ".hidden"] {
            assert!(load(&root, orgs::DEFAULT, none).is_none(), "{none}");
        }
        assert!(
            first(&save(&root, orgs::DEFAULT, "simple", PLAIN).unwrap_err()).contains("built-in")
        );
        assert!(save(&root, orgs::DEFAULT, "../x", PLAIN).is_err());
        // The agent's file taken away: the workflow that names it says so and is not used; the others still load.
        std::fs::remove_file(root.join("agents/builder.md")).unwrap();
        assert!(load(&root, orgs::DEFAULT, "build-and-check")
            .unwrap()
            .read
            .is_err());
        assert!(load(&root, orgs::DEFAULT, "plain").unwrap().read.is_ok());
        // An organization's default.yaml is what its new tasks get.
        std::fs::write(
            folder.join("default.yaml"),
            PLAIN.replace("id: plain", "id: default"),
        )
        .unwrap();
        assert_eq!(default_of(&root, orgs::DEFAULT), ORG_DEFAULT);
        // Another organization has its own folder, agents and prompts.
        assert_eq!(
            folder_of(&root, "newsroom"),
            root.join("orgs/newsroom/workflows")
        );
        assert_eq!(list(&root, "newsroom").len(), 1);
        assert_eq!(default_of(&root, "newsroom"), BUILTIN);
        assert!(std::fs::read_dir(&folder)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().ends_with(".new")));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn the_layout_is_a_side_file_that_changes_nothing_else() {
        let root = scratch("layout");
        let w = parse("plain", PLAIN).unwrap().workflow;
        assert_eq!(
            read_layout(&root, orgs::DEFAULT, &w),
            (Positions::new(), None)
        );
        // A step the workflow does not have is passed over.
        let asked = json!({"todo": {"x": 10, "y": -20.5}, "done": {"x": 300, "y": 0}, "gone": {"x": 1, "y": 1}});
        let p = positions_of(&w, &asked).unwrap();
        assert_eq!(p.len(), 2);
        let file = write_layout(&root, orgs::DEFAULT, "plain", &p).unwrap();
        assert_eq!(file, root.join("workflows/.layout/plain.json"));
        let stored: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(
            stored,
            json!({"schema": 1, "positions": {"todo": {"x": 10.0, "y": -20.5}, "done": {"x": 300.0, "y": 0.0}}})
        );
        assert_eq!(read_layout(&root, orgs::DEFAULT, &w), (p.clone(), None));
        // The side file is not a workflow of the folder.
        assert_eq!(list(&root, orgs::DEFAULT).len(), 1);
        for bad in [
            json!({"todo": {"x": "left", "y": 0}}),
            json!({"todo": {"x": 1}}),
            json!({"todo": {"x": 1e9, "y": 0}}),
            json!([1, 2]),
        ] {
            assert!(positions_of(&w, &bad).is_err(), "{bad}");
        }
        // A wrong file gives no positions and says why; a file with a step from before keeps the rest.
        std::fs::write(&file, "{not json").unwrap();
        let (none, why) = read_layout(&root, orgs::DEFAULT, &w);
        assert!(none.is_empty() && why.unwrap().contains("not JSON"));
        std::fs::write(&file, "{\"schema\": 2, \"positions\": {}}").unwrap();
        assert!(read_layout(&root, orgs::DEFAULT, &w)
            .1
            .unwrap()
            .contains("schema"));
        std::fs::write(&file, "{\"schema\": 1, \"positions\": {\"was\": {\"x\": 1, \"y\": 1}, \"doing\": {\"x\": 5, \"y\": 6}}}").unwrap();
        let (kept, why) = read_layout(&root, orgs::DEFAULT, &w);
        assert_eq!((kept.len(), kept["doing"], why), (1, (5.0, 6.0), None));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(read_layout(&root, orgs::DEFAULT, &w).0.len(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_published_schema_names_the_same_words_as_the_reader() {
        let schema: Value =
            serde_json::from_str(include_str!("../../../docs/workflow.schema.json")).unwrap();
        let words = |v: &Value| -> Vec<String> {
            v.as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        let keys = |v: &Value| -> Vec<String> {
            v.as_object()
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default()
        };
        let sorted = |list: &[&str]| {
            let mut v: Vec<String> = list.iter().map(|s| s.to_string()).collect();
            v.sort();
            v
        };
        assert_eq!(schema["properties"]["schema"]["const"], SCHEMA);
        assert_eq!(keys(&schema["properties"]), sorted(&KEYS));
        assert_eq!(schema["additionalProperties"], false);
        let step = &schema["$defs"]["step"];
        assert_eq!(keys(&step["properties"]), sorted(&STEP_KEYS));
        assert_eq!(step["additionalProperties"], false);
        assert_eq!(words(&step["properties"]["category"]["enum"]), CATEGORIES);
        assert_eq!(words(&step["properties"]["access"]["enum"]), ACCESS);
        assert_eq!(step["properties"]["access"]["default"], ACCESS[0]);
        assert_eq!(words(&step["properties"]["show"]["items"]["enum"]), SHOWS);
        assert_eq!(step["properties"]["show"]["uniqueItems"], true);
        assert_eq!(
            keys(&step["properties"]["on"]["properties"]),
            sorted(&TRIGGERS)
        );
        assert_eq!(step["properties"]["max_visits"]["maximum"], MAX_VISITS);
        assert_eq!(
            step["properties"]["max_visits"]["default"],
            DEFAULT_MAX_VISITS
        );
        let schedule = &schema["$defs"]["schedule"];
        assert_eq!(keys(&schedule["properties"]), sorted(&SCHEDULE_KEYS));
        assert_eq!(schedule["additionalProperties"], false);
        assert_eq!(words(&schedule["properties"]["overlap"]["enum"]), OVERLAPS);
        assert_eq!(schema["properties"]["schedules"]["maxItems"], MAX_SCHEDULES);
        let action = &schema["$defs"]["action"]["oneOf"];
        assert_eq!(words(&action[0]["enum"]), PLAIN_ACTIONS);
        let valued: Vec<String> = (1..=3)
            .flat_map(|i| keys(&action[i]["properties"]))
            .collect();
        assert_eq!(valued, VALUE_ACTIONS);
        let run = &action[2]["properties"]["run_command"];
        assert_eq!(run["properties"]["timeout"]["maximum"], MAX_TIMEOUT);
        assert_eq!(run["properties"]["run"]["type"], "array");
        // The two examples of docs/workflows.md are read by this reader as they are printed there.
        let doc = include_str!("../../../docs/workflows.md");
        let mut found = 0;
        for block in doc.split("```yaml\n").skip(1) {
            let text = block.split("```").next().unwrap();
            if !text.starts_with("schema: 1") {
                continue;
            }
            let id = text.lines().find_map(|l| l.strip_prefix("id: ")).unwrap();
            let p = parse(id, text).unwrap_or_else(|w| panic!("{id}: {w:?}"));
            assert_eq!(p.warnings, [], "{id}");
            found += 1;
        }
        assert!(found >= 2, "the examples of docs/workflows.md");
        assert!(
            doc.contains(BUILTIN_TEXT.trim_end()),
            "docs/workflows.md prints the built-in workflow as it is"
        );
    }
}
