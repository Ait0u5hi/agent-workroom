//! Tasks, sessions, workspaces, merges.
//!
//! A task belongs to a project (a git repository on this machine). Starting it makes a git worktree on a branch of
//! its own and an author session. A session is one conversation of the agent program; each prompt is a turn, and
//! each turn is one run of the program behind the session's fence (`workroom-fence`), resumed by the program's own
//! conversation id. The agent works on a copy of the worktree that has no git metadata in it; when a turn ends
//! the files come back through the fence's one way out and Workroom commits them on the task's branch. Every step is
//! appended to the record. Nothing here reviews a change: a second agent that reads one is a step of a workflow the
//! person wrote (`actions/`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use fence::bwrap::Scope;
use fence::session::{Outcome, Session, Start};
use fence::Backend;
use ledger::json::{Map as LMap, Value as LValue};
use ledger::{NewEntry, Record};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use store::Store;

use crate::db;
use crate::task_state::TaskState;
use agent::entry::{self, AgentEntry};
use agent::guards::{has_token, names_sign_in, redact};
use agent::kinds::{AgentKind, Protocol};
use agent::rules::{self, Decision};
use agent::wall;

mod accounts;
mod acp;
mod actions;
mod adding;
mod agents_page;
mod asking;
mod backups;
mod base_remote;
mod budgets;
mod chats;
mod check;
mod composer;
mod examples;
mod gate;
mod health;
mod intake;
mod mcp;
mod messages;
mod news;
mod notices;
mod org_files;
mod orgs;
mod probe;
mod prompts;
mod proposals;
mod publish;
mod recover;
mod referred;
mod rest;
mod restart;
mod rooms;
mod session;
mod settings_page;
mod tasks;
mod tidy;
mod turn;
mod usage;
mod workflows;
use proxy::Proxy;

/// The longest line taken from the agent. A longer one ends the turn.
const MAX_LINE: usize = 16 << 20;
/// How much patch text the page is given.
const MAX_PATCH: usize = 400_000;
/// Words by which the agent program says its sign-in did not work. A fenced agent cannot renew its sign-in
/// (its network list does not hold the place for that), so when another Claude session of the person renews it while a turn runs, that turn loses its
/// sign-in. The next start of the program reads the renewed one.
const SIGN_IN_LOST: [&str; 3] = [
    "OAuth token",
    "Failed to authenticate",
    "authentication_error",
];
/// The files of a project's own instructions that are passed on to its agent, in this order: Claude Code's, and the
/// one many other agents read.
pub(crate) const PROJECT_NOTE_FILES: [&str; 2] = ["CLAUDE.md", "AGENTS.md"];
/// How much of a project's instruction files, together, is passed on to the agent.
const MAX_PROJECT_NOTES: usize = 64 * 1024;
/// How long the agent program may keep running after it sent its result, before Workroom ends it.
const RESULT_GRACE_MS: u64 = 8_000;
/// How many stored events are read at a time for a page that connects.
pub const EVENT_BATCH: usize = 5000;
/// How many events of a task the page is given when it opens the task.
const MAX_VIEW_EVENTS: usize = 3000;

/// What the agent is told about where it runs, added to its own system prompt.
const AUTHOR_NOTE: &str = "You are running inside Workroom, in a sandbox. Your working folder is a copy of the task's git \
worktree with no git metadata in it: do not run git. When your turn ends Workroom brings your files back, commits them on \
the task's branch and shows the person the diff. The network is closed except for your own model. Work only inside \
the working folder. A person answers your permission requests and questions in Workroom's page; when you need a decision \
from them, ask with the AskUserQuestion tool. Create and change files with your file tools (Edit, Write), not with a \
shell command that writes them (a heredoc script, sed -i, a redirect): the person sees a file edit as a diff and their \
rule for edits applies to it, while every shell command waits for their answer.";
/// Added to either note in a turn that may only read the work (a step with `access: read`).
const READER_NOTE: &str = "\n\nThis turn only reads. Your working folder is read-only in it: you cannot change, add or \
remove a file there, nothing you write anywhere is brought back, and nothing is committed. Requests to change files are \
refused, and so is every command that does more than read. Read what you need, and say what you found in your reply.";
/// The same for an agent spoken to over the Agent Client Protocol, which asks the person through its permission
/// requests and has no question tool of Workroom's.
const AUTHOR_NOTE_ACP: &str = "You are running inside Workroom, in a sandbox. Your working folder is a copy of the \
task's git worktree with no git metadata in it: do not run git. When your turn ends Workroom brings your files back, \
commits them on the task's branch and shows the person the diff. The network is closed except for your own model. Work \
only inside the working folder. A person answers your permission requests in Workroom's page; when you need a decision \
from them, say so in your reply and end your turn. Create and change files with your file editing tool, not with a \
shell command that writes them (a heredoc script, sed -i, a redirect): the person sees a file edit as a diff and their \
rule for edits applies to it, while every shell command waits for their answer.";

/// Why a request was not carried out, with the HTTP status that fits.
#[derive(Debug)]
pub struct Refusal {
    pub status: u16,
    /// Words for a person: what was not done, why, and what they can do.
    pub text: String,
    /// What a program that calls the API can do about it, apart from the words: requests by what they are for.
    /// The answer has it as `api` beside `error`; none for most refusals.
    pub api: Option<Value>,
}

pub type R<T> = Result<T, Refusal>;

pub fn no(status: u16, text: impl Into<String>) -> Refusal {
    Refusal {
        status,
        text: text.into(),
        api: None,
    }
}

// The statuses of a refusal, by what is wrong (docs/architecture.md, "The HTTP API's answers"):
// - 400 (`bad_input`): the request itself is wrong: its body, its query, an id in its path that is not a number, or
//   a thing its body or query names that is not there.
// - 404 (`not_found`): the thing its path names is not there, or the path is no request of the API.
// - 409 (`conflict`): the request is right, but cannot be done as things are now: a name taken, a thing in use, a
//   file that cannot be used.

/// The thing a request's path names is not there: "there is no KIND ID", with a text id in quotes.
pub fn not_found(kind: &str, id: impl std::fmt::Debug) -> Refusal {
    no(404, format!("there is no {kind} {id:?}"))
}

/// The request is wrong as it was sent: its body, its query, or a thing either names that is not there.
pub fn bad_input(text: impl Into<String>) -> Refusal {
    no(400, text)
}

/// The request cannot be done as things are now.
pub fn conflict(text: impl Into<String>) -> Refusal {
    no(409, text)
}

/// A refusal of a thing that the request's body or query named, not its path: not there is a wrong request (400),
/// not a missing address (404). Every other refusal is as it was.
pub fn named_in_body(r: Refusal) -> Refusal {
    match r.status {
        404 => Refusal { status: 400, ..r },
        _ => r,
    }
}

/// A task's state and note, written: the step a task on the built-in workflow is in follows its state.
fn task_state(c: &Connection, task_id: i64, state: TaskState, note: &str) -> Result<(), String> {
    db::exec(
        c,
        "UPDATE tasks SET state = ?1, note = ?2 WHERE id = ?3",
        params![state.as_str(), note, task_id],
    )?;
    workflows::follow_builtin(c, task_id, state)
}

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn now() -> i64 {
    ledger::record::now_ts() as i64
}

/// Cut a text for showing, on a character boundary, and say how much was cut.
pub fn clip(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut at = max;
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    format!(
        "{}… ({} more bytes not shown)",
        &text[..at],
        text.len() - at
    )
}

/// Cut a text for showing by its middle, keeping its start and its end, on character boundaries. For what a
/// program said when it failed: the start says what failed, and the end often says why (a model server's error
/// comes last, after the words the program puts before it).
pub fn clip_ends(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut head = max / 2;
    while head > 0 && !text.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = text.len() - (max - max / 2);
    while tail < text.len() && !text.is_char_boundary(tail) {
        tail += 1;
    }
    format!(
        "{} … ({} bytes not shown) … {}",
        text[..head].trim_end(),
        tail - head,
        text[tail..].trim_start()
    )
}

/// The same value with every long string cut, for an event that is shown.
fn clip_value(v: &Value, max: usize) -> Value {
    match v {
        Value::String(s) => Value::String(clip(s, max)),
        Value::Array(a) => Value::Array(a.iter().map(|x| clip_value(x, max)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| (k.clone(), clip_value(x, max)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// One line that says what a tool call is about, for the record.
/// A project's "always allow" rows, as the page shows them: what each covers, in words.
fn allowed_rows(rows: Vec<Value>) -> Value {
    rows.iter()
        .map(|r| {
            let g = rules::Grant {
                tool: r["tool"].as_str().unwrap_or("").into(),
                prefix: r["prefix"].as_str().unwrap_or("").into(),
                project: true,
            };
            json!({"id": r["id"], "tool": g.tool, "prefix": g.prefix, "words": g.words(), "created_ts": r["created_ts"]})
        })
        .collect()
}

/// The words offered for "always allow" on a request to run a command, when there are any to offer: words a grant of
/// which, with the task's grants, would let this command through under its agent's rules (`rules::suggest_prefix`).
fn offered_prefix(
    tool: &str,
    input: &Value,
    (grants, rules): &(Vec<rules::Grant>, rules::Rules),
) -> Option<String> {
    rules::command_of(tool, input).and_then(|c| rules::suggest_prefix(tool, &c, grants, rules))
}

fn summarize(tool: &str, input: &Value) -> String {
    let pick = |key: &str| input[key].as_str().map(str::to_string);
    let text = match tool {
        "Bash" => pick("command"),
        "Write" | "Edit" | "Read" | "NotebookEdit" | "MultiEdit" => pick("file_path"),
        "WebFetch" => pick("url"),
        "AskUserQuestion" => input["questions"][0]["question"]
            .as_str()
            .map(str::to_string),
        // The plan's first line that says something, usually its title.
        rules::PLAN_TOOL => Some(
            input["plan"]
                .as_str()
                .and_then(|p| p.lines().map(str::trim).find(|l| !l.is_empty()))
                .map_or("plan (no plan text was sent)".to_string(), |l| {
                    format!("plan: {}", l.trim_start_matches('#').trim())
                }),
        ),
        _ => None,
    };
    clip(&text.unwrap_or_else(|| input.to_string()), 300)
}

pub(crate) fn to_ledger(v: &Value) -> LValue {
    match v {
        Value::Null => LValue::Null,
        Value::Bool(b) => LValue::Bool(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                LValue::Int(i.to_string())
            } else if let Some(u) = n.as_u64() {
                LValue::Int(u.to_string())
            } else {
                match n.as_f64() {
                    Some(f) if f.is_finite() => LValue::Float(f),
                    _ => LValue::Null,
                }
            }
        }
        // The record is kept for good, in every backup, and cannot have a line taken out without the chain showing
        // it: no text goes into it with a sign-in token or key in it, whoever wrote the text (an agent's message, the
        // person's own words).
        Value::String(s) => LValue::Str(agent::guards::redact(s).into_owned()),
        Value::Array(a) => LValue::Array(a.iter().map(to_ledger).collect()),
        Value::Object(o) => {
            LValue::Object(o.iter().map(|(k, x)| (k.clone(), to_ledger(x))).collect())
        }
    }
}

/// End every process of a systemd scope at once. `systemctl stop` alone asks them to end with a signal that the
/// first process of a sandbox does not act on, and then waits a minute and a half before it ends them; a stop that
/// meets a sandbox while it is still being set up would hang that long. This is always called first.
fn kill_unit(unit: &str) {
    let _ = Command::new(fence::session::SYSTEMCTL)
        .args(["--user", "kill", "--signal=SIGKILL", unit])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// End the agent's program and everything started under it. The program leads a process group of its own (see
/// `drive`), so a sandbox that bubblewrap was still setting up when the stop came, and that its "die with the
/// parent" does not cover yet, ends too: where there is no systemd scope, nothing else would end it. The group is
/// ended only while the program has not been waited for, since until then its number cannot be given to another
/// process.
pub(super) fn end_program(child: &Mutex<Child>) {
    let mut child = lock(child);
    if let Ok(None) = child.try_wait() {
        kill_group(&child);
    }
    let _ = child.kill();
}

/// End the process group that `child` leads (it was started with `process_group(0)`), so that what it started ends
/// with it. Only for a program that has not been waited for yet: until then its number, and so its group's, cannot
/// be given to another process.
fn kill_group(child: &Child) {
    if let Some(pid) = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
}

/// One line read from an agent program's output, at most `max` bytes, into `buf` (emptied first).
enum Line {
    Read,
    /// The output ended, or could not be read.
    End,
    /// Longer than `max`: the rest of it is not read.
    TooLong,
}

fn read_line(reader: &mut impl BufRead, buf: &mut Vec<u8>, max: usize) -> Line {
    buf.clear();
    match reader.take(max as u64 + 1).read_until(b'\n', buf) {
        Ok(0) | Err(_) => Line::End,
        Ok(_) if buf.len() > max => Line::TooLong,
        Ok(_) => Line::Read,
    }
}

/// Take a scope that has ended out of systemd's list. A scope whose program was ended while the scope was still
/// being made is kept there as "failed" until someone clears it; Workroom clears its own.
fn forget_unit(unit: &str) {
    let _ = Command::new(fence::session::SYSTEMCTL)
        .args(["--user", "reset-failed", unit])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Write one line to the program's input. Only the input's own lock is held while the write may block.
fn write_line(stdin: &Mutex<Option<ChildStdin>>, line: &str) -> Result<(), String> {
    let mut guard = lock(stdin);
    let pipe = guard.as_mut().ok_or("the agent's input is closed")?;
    pipe.write_all(format!("{line}\n").as_bytes())
        .and_then(|_| pipe.flush())
        .map_err(|e| format!("could not write to the agent: {e}"))
}

/// The first line of a text as a short subject (a commit's, a chat's name), with nothing added but the cut mark.
///
/// A line that is too long is cut between words, at the last space that keeps at least half of it, so no word is
/// cut in two; a line with no such space (one long word, a URL) is cut where it must be.
fn subject_line(text: &str, max: usize) -> String {
    let first = text.lines().next().unwrap_or("").trim();
    if first.len() <= max {
        return first.to_string();
    }
    let mut at = max;
    while at > 0 && !first.is_char_boundary(at) {
        at -= 1;
    }
    let cut = &first[..at];
    // Cut just before a space, it ends on a whole word already.
    let cut = match cut.rfind(char::is_whitespace) {
        _ if first[at..].starts_with(char::is_whitespace) => cut,
        Some(space) if space >= max / 2 => &cut[..space],
        _ => cut,
    };
    let cut = cut.trim_end_matches(|c: char| c.is_whitespace() || ",;:-–—(".contains(c));
    format!("{cut}…")
}

/// Does a file still have both sides of a merge marked in it?
fn has_conflict_markers(path: &Path) -> bool {
    let Ok(text) = std::fs::read(path) else {
        return false;
    };
    let text = String::from_utf8_lossy(&text[..text.len().min(8 << 20)]).into_owned();
    text.lines().any(|l| l.starts_with("<<<<<<< "))
        && text.lines().any(|l| l.starts_with(">>>>>>> "))
}

fn subject(task_id: i64) -> String {
    format!("task/{task_id}")
}

fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 32 {
            break;
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Write the settings that keep the sign-in from the agent's tools. The folder holds this one file and nothing else:
/// the agent program merges whatever other settings it finds beside it.
fn write_wall(home: &Path) -> Result<(), String> {
    let dir = home.join("wall");
    let fail = |e: std::io::Error| format!("cannot write the wall's settings: {e}");
    for entry in std::fs::read_dir(&dir).map_err(fail)? {
        let path = entry.map_err(fail)?.path();
        if path.file_name() != Some(std::ffi::OsStr::new("managed-settings.json")) {
            return Err(format!(
                "{} does not belong in the wall's settings folder; move it away and start Workroom again",
                path.display()
            ));
        }
    }
    let file = dir.join("managed-settings.json");
    let text = format!("{:#}\n", wall::settings(home)?);
    // Left alone when it is right: the agent program reloads its settings when the file changes.
    if std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file())
        && std::fs::read_to_string(&file).is_ok_and(|now| now == text)
    {
        return Ok(());
    }
    // Written beside the folder, not in it: the agent program reads every file it finds there.
    let opts = crate::fsutil::WriteOpts {
        private: true,
        fsync: false,
        temp_in: Some(home),
    };
    crate::fsutil::write_atomic(&file, text.as_bytes(), opts).map_err(fail)
}

/// What Workroom was started with.
pub struct Config {
    pub fence_bin: PathBuf,
    /// This program, shown inside the sandbox for the check before every tool call (`wall.rs`).
    pub program_bin: PathBuf,
    /// The agents as the settings said when this program started. The engine reads them again when the settings file
    /// changes (`Engine::agents`).
    pub agents: crate::settings::Agents,
    /// The settings given on the command line (`--home`, `--port`), and every setting as this program started with
    /// it. The Settings panel compares the file with them to say what a restart would change: only where the page is
    /// served from (`settings::Setting::at_start`).
    pub flags: Vec<(&'static str, String)>,
    pub settings_at_start: Vec<crate::settings::Resolved>,
}

struct TurnHandle {
    /// The program's input, with a lock of its own: a write that blocks (a program that does not read) must not
    /// hold up a stop, or an answer to another request.
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    child: Arc<Mutex<Child>>,
    /// The systemd scope the program runs in, when there is one.
    unit: Option<String>,
    /// Permission requests a person has not answered yet, by our id.
    pending: HashMap<i64, Pending>,
}

/// A request of the agent's that waits for a person, with what is needed to answer it.
#[derive(Clone)]
enum Pending {
    /// Claude Code's: its request id and the full input.
    Claude { request_id: String, input: Value },
    /// An ACP agent's: the JSON-RPC id of its request and the options it offered.
    Acp { id: Value, options: Vec<Value> },
    /// A question asked with Workroom's own tool `ask_user` (`messages.rs`): the call that waits for the answer, which
    /// is handed `{"answers": ...}` or `{"declined": TEXT}`.
    Workroom {
        to: std::sync::mpsc::SyncSender<Value>,
    },
}

/// A session's fence and what runs in it now. It lives as long as this Workroom process: after a restart the next
/// turn makes a new fence over the same folders.
pub struct Live {
    fence: Mutex<Session>,
    egress: Option<Proxy>,
    turn: Mutex<Option<TurnHandle>>,
    /// A person asked to stop the turn that is running or starting. The turn's thread reads it around the start
    /// of the program, so a stop that comes before the program exists still ends it.
    stop_asked: AtomicBool,
    /// The program kept running after its result and Workroom ended it.
    lingered: AtomicBool,
    /// The person approved the agent's plan in the turn that runs (they allowed `rules::PLAN_TOOL`): the task left
    /// plan mode, and the turn's requests to change files are no longer refused for it.
    plan_approved: AtomicBool,
    /// A Claude Code turn that takes a person's message while it runs (it reads it in as soon as its tool calls
    /// end, as Claude Code does in a terminal): the turn's own context, until its last answer.
    steerable: Mutex<Option<TurnCtx>>,
    /// The sign-in of an agent other than Claude Code, shown only until its conversation is open. None: Claude Code,
    /// no sign-in, or one that is shown for the whole turn.
    sign_in: Option<entry::SignInShown>,
    /// What the sandbox was made of (`session::fence_of`). A session whose agent's settings changed since gets a new
    /// sandbox before its next turn.
    built_for: String,
    /// The places of the task's remote tools that the sandbox was made to hold back (`AgentEntry::held_places`),
    /// as they were when it was made: the only places an ACP agent's `initialize` may open on its proxy. The
    /// settings may name others by then; those are never opened in this sandbox.
    held: Vec<(String, u16)>,
    /// The commit the work copy holds: the one the task's worktree was at when it was handed in, then the one each
    /// turn that brought its work back left the branch at, when that is the turn's own commit on it. A turn starts
    /// on this commit (`turns.head_start`): what its agent sees. A sandbox whose worktree has moved to another one
    /// since is made anew before the next turn.
    handed_from: Mutex<String>,
}

#[derive(Clone)]
struct TurnCtx {
    /// The rules the turn started with. A request is decided by the stricter of these and the rules as they are now.
    rules: agent::rules::Rules,
    sid: i64,
    task_id: i64,
    turn_id: i64,
    turn_no: i64,
    role: String,
    prompt: String,
    resume: String,
    /// What the resumed conversation had cost before this turn, by its own count (0 for a new one).
    cost_before: f64,
    /// The agent program the turn runs, and whether it runs on a model server of the person's own: what the
    /// meter needs to say why a turn reported no cost.
    kind: AgentKind,
    own_server: bool,
    /// That server's address as the account gives it, empty for none: what a failed turn's words name in place of
    /// the sandbox's bridge to it.
    server_url: String,
    model: String,
    /// The thinking level chosen for the task; empty leaves it to the agent.
    effort: String,
    mode: String,
    /// The step the task was in when the turn started lets an agent only read the work (`access: read`): the
    /// sandbox shows the work copy read-only, nothing is brought back or committed, and tools that change files
    /// are refused.
    read_only: bool,
    /// The commit the turn started on: the one its work copy holds (`Live::handed_from`); empty when it could not
    /// be read.
    head: String,
    worktree: PathBuf,
    /// Files and images that go with the prompt, and files of the work copy it points at.
    extra: composer::Extra,
    /// The rows of `budget_allowed` whose turns a person allowed past a stop this turn used: given back when its
    /// program never starts.
    allowed: Vec<i64>,
    /// What the turn's agent was told for taking the item over from another agent (`agent_for_turn`), empty when
    /// it took nothing over: told again by a retry that starts a new conversation.
    switch_told: String,
    /// Who started the turn (the record's actor of its prompt), and what set that off (the record's principal),
    /// for a start again of it by Workroom after its account's usage limit cut it.
    by: String,
    principal: Option<String>,
}

#[derive(Default)]
struct TurnEnd {
    outcome: Option<Outcome>,
    result: Option<Value>,
    stderr: String,
    error: Option<String>,
    said: String,
    init_seen: bool,
    /// Claude Code: the tokens of its conversation after its last answer, and the model that gave it.
    context: Option<(i64, String)>,
    /// What the program reported the turn used, for the meter (`budgets.rs`): the tokens of its answers added
    /// up, the model that answered last, and an ACP agent's last word on what its conversation has cost so far
    /// (an amount and its unit). Each is none or empty when the program did not say.
    tokens: Option<crate::budgets::Tokens>,
    model: String,
    acp_cost: Option<(f64, String)>,
    /// Where an ACP agent's turn stands.
    acp: acp::AcpTurn,
    /// The program said its account's usage limit refused it (`rest.rs`).
    limit: Option<rest::Limit>,
}

pub struct Engine {
    pub home: PathBuf,
    pub cfg: Config,
    db: Mutex<Connection>,
    record: Mutex<(Record, Store)>,
    hub: Mutex<Vec<SyncSender<String>>>,
    live: Mutex<HashMap<i64, Arc<Live>>>,
    starting: Mutex<()>,
    /// Sessions whose turn Workroom has started again once by itself, after the sign-in was lost in it.
    retried: Mutex<HashSet<i64>>,
    /// The last check of the whole record, and the record and its anchor copy's database as they were when it ran.
    verified: Mutex<Option<((Seen, Seen), Value)>>,
    /// Where the last check that found the record intact stood, for the next to go on from (`report::verify_since`).
    record_checked: Mutex<Option<ledger::report::Checked>>,
    /// The record's last word about consent, and the record file as it was when it was read.
    consent_word: Mutex<Option<(Seen, Option<crate::consent::Last>)>>,
    /// Tasks whose check runs now, each with who asked for another meanwhile (the person, or Workroom), if anyone.
    checking: Mutex<HashMap<i64, Option<String>>>,
    /// Held while a new check copy is seeded from its project's seed, and while a merge puts a new seed in its place
    /// (`check.rs`): a copy is never seeded from two seeds at once.
    seeding: Mutex<()>,
    /// What each agent said it offers, at Workroom's start or in a turn, by the agent's name, program and words, as
    /// the `agent_offers` table keeps it (see `probe`).
    offers: Mutex<probe::Offers>,
    /// The agents as the settings file says now, the file as it was when they were read, and why the file as it is
    /// now could not be used, when it could not (the agents before it stay).
    agents: Mutex<(Seen, Arc<crate::settings::Agents>, Option<String>)>,
    /// Tasks whose workflow is acting now (`actions/`): one chain of actions at a time for each.
    flowing: Mutex<HashSet<i64>>,
    /// Tasks whose workflow runs a command now, each with the flag that stops it.
    commands: Mutex<HashMap<i64, Arc<AtomicBool>>>,
    /// Schedules' next times and hooks' counts, in memory (`intake.rs`).
    intake: Mutex<intake::Intake>,
    /// Held while a schedule or a hook makes an item: one at a time.
    firing: Mutex<()>,
    /// This engine, for what starts a thread from a place that has only `&self`.
    me: std::sync::OnceLock<std::sync::Weak<Engine>>,
    /// The calls of `send_message` that wait for the answer to their message (`messages.rs`): the answer goes to the
    /// waiting call, not into the turn.
    awaiting: Mutex<messages::Awaiting>,
    /// When the next daily backup is due (`backups.rs`); 0 before the first look.
    backup_next: Mutex<i64>,
    /// A backup is being made now.
    backing_up: AtomicBool,
    /// What the clock thread has done lately (`intake.rs`): when it last got on, whether a look is under way, and
    /// how many looks in a row failed. `health` reads it.
    clock_seen: health::ClockSeen,
    /// When this engine started.
    started_ts: i64,
    /// When merged tasks' worktrees and branches were last looked at (`tidy.rs`); 0 before the first look.
    tidied: Mutex<i64>,
}

/// What a set of files looked like: which file each is, its size and its modification and status-change times.
/// Any write to a file changes its status-change time, and its owner cannot set that time back, so an answer worked
/// out from these files still holds while `Seen` is the same. A file that is not there is `None`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Seen(Vec<Option<[i64; 7]>>);

impl Seen {
    /// The same without the status-change time, for SQLite's files: a reader that opens the database changes that
    /// time on its write-ahead log without writing to it. A write still moves the modification time.
    pub(crate) fn written(paths: &[PathBuf]) -> Seen {
        let mut s = Seen::of(paths);
        for m in s.0.iter_mut().flatten() {
            m[5] = 0;
            m[6] = 0;
        }
        s
    }

    pub(crate) fn of(paths: &[PathBuf]) -> Seen {
        use std::os::unix::fs::MetadataExt;
        Seen(
            paths
                .iter()
                .map(|p| {
                    std::fs::symlink_metadata(p).ok().map(|m| {
                        [
                            m.dev() as i64,
                            m.ino() as i64,
                            m.size() as i64,
                            m.mtime(),
                            m.mtime_nsec(),
                            m.ctime(),
                            m.ctime_nsec(),
                        ]
                    })
                })
                .collect(),
        )
    }
}

impl Engine {
    pub fn open(home: PathBuf, cfg: Config) -> Result<Arc<Engine>, String> {
        for sub in [
            "",
            "sessions",
            "login",
            "worktrees",
            "record",
            "wall",
            "checks",
            "commands",
            "sign-in",
        ] {
            crate::fsutil::private_dir(&home.join(sub))?;
        }
        // A second name of an agent's sign-in that the last run left behind (it ended mid-turn) goes first.
        if let Ok(folders) = std::fs::read_dir(home.join("sign-in")) {
            for folder in folders.flatten() {
                let _ = std::fs::remove_file(folder.path().join(entry::SHOWN_LOGIN_NAME));
            }
        }
        write_wall(&home)?;
        let conn = db::open(&crate::paths::db_file(&home))?;
        // The projects of the database, besides the file's own: an account whose login folder is in one is not used,
        // and the settings say why. The start is not refused for it: no project is taken out of the database, so
        // a Workroom that knew such a project before the rule would not start again, and the account could not be
        // changed from the page.
        let projects: Vec<PathBuf> = db::rows(&conn, "SELECT path FROM projects", [])?
            .iter()
            .filter_map(|r| r["path"].as_str().map(PathBuf::from))
            .collect();
        let mut agents_now = cfg.agents.clone();
        let login_problem = crate::settings::without_logins_in(&mut agents_now, &projects);
        // A sign-in file in a project is still refused: git would take it into a commit.
        crate::settings::logins_outside(&agents_now, &projects)?;
        let words = crate::settings::Settings::load()
            .ok()
            .and_then(|s| crate::settings::word_warnings(&s));
        let login_problem = match (login_problem, words) {
            (Some(a), Some(b)) => Some(format!("{a} {b}")),
            (a, b) => a.or(b),
        };
        let store = Store::open(&crate::paths::db_file(&home))?;
        let record = Record::new(crate::paths::record_file(&home));
        let agents = (
            Seen::of(&crate::settings::file_path().into_iter().collect::<Vec<_>>()),
            Arc::new(agents_now),
            login_problem,
        );
        let engine = Arc::new(Engine {
            home,
            cfg,
            db: Mutex::new(conn),
            record: Mutex::new((record, store)),
            hub: Mutex::new(Vec::new()),
            live: Mutex::new(HashMap::new()),
            starting: Mutex::new(()),
            retried: Mutex::new(HashSet::new()),
            verified: Mutex::new(None),
            record_checked: Mutex::new(None),
            consent_word: Mutex::new(None),
            checking: Mutex::new(HashMap::new()),
            seeding: Mutex::new(()),
            offers: Mutex::new(probe::Offers::default()),
            agents: Mutex::new(agents),
            flowing: Mutex::new(HashSet::new()),
            commands: Mutex::new(HashMap::new()),
            intake: Mutex::new(intake::Intake::default()),
            firing: Mutex::new(()),
            me: std::sync::OnceLock::new(),
            awaiting: Mutex::new(messages::Awaiting::default()),
            backup_next: Mutex::new(0),
            backing_up: AtomicBool::new(false),
            clock_seen: health::ClockSeen::default(),
            started_ts: now(),
            tidied: Mutex::new(0),
        });
        let _ = engine.me.set(Arc::downgrade(&engine));
        engine.rec(
            "workroom",
            "workroom.start",
            "workroom",
            json!({
                "version": env!("CARGO_PKG_VERSION"),
                "agent": engine.cfg.agents.every.id,
                "program": engine.cfg.agents.every.program.to_string_lossy(),
                "pid": std::process::id(),
            }),
        )?;
        engine.forget_running_checks();
        engine.drop_base_check_leftovers();
        engine.recover();
        engine.flow_recover();
        engine.flow_recover_waiting();
        engine.rooms_after_restart();
        engine.drop_open_grants();
        engine.news_sync();
        engine.load_offers();
        engine.probe_agents();
        engine.start_schedules();
        Ok(engine)
    }

    // ------------------------------------------------------------------ small helpers

    fn db<T>(&self, f: impl FnOnce(&Connection) -> Result<T, String>) -> R<T> {
        f(&lock(&self.db)).map_err(|e| no(500, e))
    }

    fn row(&self, table: &str, id: i64) -> R<Value> {
        self.db(|c| {
            db::one(
                c,
                &format!("SELECT * FROM {table} WHERE id = ?1"),
                params![id],
            )
        })?
        .ok_or_else(|| not_found(table.strip_suffix('s').unwrap_or(table), id))
    }

    fn set_task(&self, task_id: i64, state: TaskState, note: &str) {
        let _ = self.db(|c| task_state(c, task_id, state, note));
        self.emit(
            task_id,
            0,
            "state",
            json!({"state": state.as_str(), "note": note}),
        );
        // An item that another made has ended: the one that made it may be waiting for that.
        if state.closed() {
            self.child_ended(task_id);
            self.messages_to_ended(task_id);
        }
    }

    /// Store an event and send it to every open page.
    pub fn emit(&self, task_id: i64, session_id: i64, kind: &str, data: Value) -> i64 {
        let ts = now();
        let text = data.to_string();
        // The event is numbered and sent to the pages under one lock, so they get events in the order of their
        // numbers. A page's stream drops an event numbered at or below the last it sent (it was sent from the store
        // already), so an event that one thread numbered first and another overtook on the way would be lost to every
        // page that is open, until it reads the task again.
        let mut hub = lock(&self.hub);
        let id = self
            .db(|c| {
                db::insert(
                    c,
                    "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![ts, task_id, session_id, kind, text],
                )
            })
            .unwrap_or(0);
        let line = json!({"id": id, "ts": ts, "task_id": task_id, "session_id": session_id, "kind": kind, "data": data})
            .to_string();
        // A page that has fallen this far behind is let go: it connects again and is sent what it missed.
        hub.retain(|tx| tx.try_send(line.clone()).is_ok());
        drop(hub);
        // An ask answered or cancelled, an item that moved on: what the bell told of it is settled, and read.
        if task_id != 0 && matches!(kind, "state" | "answer") {
            self.read_settled_notices(task_id);
        }
        id
    }

    pub fn subscribe(&self) -> Receiver<String> {
        let (tx, rx) = sync_channel(20_000);
        lock(&self.hub).push(tx);
        rx
    }

    /// Append one entry to the record. A failure is the caller's to show: nothing counts as recorded then.
    pub fn rec(
        &self,
        actor: &str,
        action: &str,
        subject: &str,
        detail: Value,
    ) -> Result<(), String> {
        let detail: LMap = match to_ledger(&detail) {
            LValue::Object(m) => m,
            _ => LMap::new(),
        };
        self.rec_map(actor, action, subject, detail).map(|_| ())
    }

    /// The same, with a detail already in the record's own form; gives the new entry's number.
    pub fn rec_map(
        &self,
        actor: &str,
        action: &str,
        subject: &str,
        detail: LMap,
    ) -> Result<u64, String> {
        debug_assert!(
            crate::record_actions::find(action).is_some(),
            "{action} is not in the list of the record's actions (record_actions.rs)"
        );
        // An entry about a task or a project says which organization it happened in, unless its writer said so.
        let mut detail = detail;
        // An entry written while a workflow's list of actions runs says who or what set that run off.
        if !detail.contains_key("principal") {
            if let Some(principal) = actions::acting_for() {
                detail.insert("principal".into(), LValue::Str(principal));
            }
        }
        if !detail.contains_key("org") {
            if let Some(org) = self.org_of_subject(subject, &detail) {
                detail.insert("org".into(), LValue::Str(org));
            }
        }
        let mut guard = lock(&self.record);
        let (record, store) = &mut *guard;
        record
            .append(
                NewEntry {
                    org: "local",
                    actor,
                    action,
                    subject,
                    detail,
                },
                store,
            )
            .and_then(|m| match m.get("seq") {
                Some(LValue::Int(n)) => n
                    .parse()
                    .map_err(|_| "the new entry's number is not a number".into()),
                _ => Err("the new entry has no number".into()),
            })
    }

    /// Record a step of a running session. Where the record cannot be written the page is told, loudly.
    fn note(&self, task_id: i64, actor: &str, action: &str, detail: Value) {
        if let Err(e) = self.rec(actor, action, &subject(task_id), detail) {
            eprintln!("workroom: NOT RECORDED ({action}): {e}");
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": format!("This step could not be written to the record ({action}): {e}"), "error": true}),
            );
        }
    }

    fn frame(&self, ctx: &TurnCtx, dir: &str, body: &str) {
        let body = clip(&redact(body), 1 << 20);
        let _ = self.db(|c| {
            db::exec(
                c,
                "INSERT INTO frames (ts, session_id, turn_id, dir, body) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![now(), ctx.sid, ctx.turn_id, dir, body],
            )
        });
    }

    /// Every agent as the settings file says now. The file is read again when it has changed since the last read,
    /// whoever changed it (this page, `workroom config`, a text editor), so a change needs no restart: a turn that
    /// starts after it runs with it. A file that cannot be used leaves the agents as they were, and says why
    /// (`agents_problem`).
    pub(crate) fn agents(&self) -> Arc<crate::settings::Agents> {
        let file: Vec<PathBuf> = crate::settings::file_path().into_iter().collect();
        let seen = Seen::of(&file);
        {
            let now = lock(&self.agents);
            if now.0 == seen {
                return now.1.clone();
            }
        }
        // Read before the agents are locked: the database has a lock of its own. When it cannot be read, the file is
        // not taken yet (the projects' rule could not be asked): the agents stay as they were, and it is read again
        // on the next call.
        let projects = match self.project_folders() {
            Ok(projects) => projects,
            Err(e) => {
                eprintln!(
                    "workroom: the settings file changed, but the projects could not be read to check it, so agents \
                     keep the settings from before for now: {}",
                    e.text
                );
                return lock(&self.agents).1.clone();
            }
        };
        let mut now = lock(&self.agents);
        if now.0 == seen {
            return now.1.clone();
        }
        let user_home = crate::paths::user_home();
        let read = crate::settings::Settings::load().and_then(|s| {
            crate::settings::check_all(&s, None)?;
            let agents = crate::settings::Agents::of(&s, user_home.as_deref(), &self.home)?;
            // The projects this Workroom knows, besides the file's own: no login folder is in one.
            crate::settings::logins_outside(&agents, &projects)?;
            Ok((agents, crate::settings::word_warnings(&s)))
        });
        now.0 = seen;
        let mut changed_tools = Vec::new();
        match read {
            Ok((agents, words)) => {
                // A tool changed or gone: what was answered "always allow" for it goes (`tools_changed_by_hand`).
                changed_tools = now
                    .1
                    .mcp
                    .iter()
                    .filter(|was| !agents.mcp.contains(was))
                    .map(|was| was.id.clone())
                    .collect();
                now.1 = Arc::new(agents);
                // A word that is none of its setting's is used as its narrowest, and said.
                now.2 = words;
            }
            Err(why) => {
                let said = format!("The settings file changed but cannot be used, so agents keep the settings from before: {why}");
                eprintln!("workroom: {said}");
                now.2 = Some(said);
            }
        }
        let agents = now.1.clone();
        // After the agents' lock: the database has a lock of its own.
        drop(now);
        self.tools_changed_by_hand(&changed_tools);
        agents
    }

    /// Whether `host:port` is this program's own page: its port, on a name or address of this machine that the page
    /// may listen on (loopback, `localhost`, every address, the host it was started with, any address of this
    /// machine when that is every address, or a name whose addresses are among these). A model server's address must never be this page, which answers an agent's requests and
    /// takes no password from this machine.
    pub(crate) fn is_this_page(&self, host: &str, port: u16) -> bool {
        let started = |key: &str| {
            self.cfg
                .settings_at_start
                .iter()
                .find(|r| r.key == key)
                .and_then(|r| r.value.clone())
                .filter(|v| !v.is_empty())
        };
        let page_port = crate::api::listening_port()
            .or_else(|| started("port").and_then(|p| p.parse::<u16>().ok()))
            .unwrap_or(crate::api::DEFAULT_PORT);
        port == page_port && names_the_page(host, port, started("host").as_deref())
    }

    /// Why the settings file as it is now is not what agents run with, when it is not: a whole sentence, which the
    /// page shows as it is.
    pub(crate) fn agents_problem(&self) -> Option<String> {
        self.agents();
        lock(&self.agents).2.clone()
    }

    /// The agent for work on the project in `dir`: with the project's own settings, when it has some, else with the
    /// settings of every project.
    pub(crate) fn agent_for(&self, dir: &str) -> AgentEntry {
        self.agents().for_dir(dir).clone()
    }

    /// The agents a person may choose for a task on the project in `dir`: the one the project runs first, then the
    /// others `agent.kinds` names, each built with the project's settings.
    pub(crate) fn agents_offered(&self, dir: &str) -> Vec<AgentEntry> {
        self.agents().offered(dir).into_iter().cloned().collect()
    }

    /// The agent of the kind named by its word, as offered for a task on the project in `dir`. The empty word is the
    /// project's own.
    pub(crate) fn agent_of_kind(&self, dir: &str, kind: &str) -> Option<AgentEntry> {
        self.agents().of_kind(dir, kind).cloned()
    }

    /// The agent of a task, as who it is and what its settings say: the kind chosen for the task, with its
    /// project's settings, without its tools. A task whose project cannot be read gets no agent: a project's rules
    /// may be narrower than the others', so none are guessed. Nor does a task whose kind is no longer offered: it
    /// does not run with another's sign-in and network list instead. Whatever builds a sandbox or a turn takes
    /// [`Engine::task_agent`], which adds the tools; a tool that is gone does not change who the agent is, the
    /// record's actor, or its rules.
    pub(crate) fn agent_of_task(&self, task_id: i64) -> R<AgentEntry> {
        let task = self.row("tasks", task_id)?;
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let kind = task["kind"].as_str().unwrap_or("");
        let agent = self
            .agent_of_kind(project["path"].as_str().unwrap_or(""), kind)
            .ok_or_else(|| {
                no(
                    409,
                    format!(
                        "this task was made to run {kind}, which the settings no longer offer, and it is not run \
                         with another agent or login instead: add it to agent.kinds in Settings (an account must \
                         also be in the settings file, as [accounts.{kind}])"
                    ),
                )
            })?;
        Ok(agent)
    }

    /// The agent a task's sandbox and turns run: [`Engine::agent_of_task`] with the task's tools (MCP servers), as
    /// [`Engine::with_tools`] gives them. A tool that is gone, or a program that is not there, refuses it.
    pub(crate) fn task_agent(&self, task_id: i64) -> R<AgentEntry> {
        let agent = self.agent_of_task(task_id)?;
        let task = self.row("tasks", task_id)?;
        let tools: Vec<String> = task["agent_tools"]
            .as_str()
            .unwrap_or("")
            .split(',')
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .collect();
        self.with_tools(agent, &tools)
    }

    /// An agent as a task with these tools (MCP servers, by their ids) runs it: each tool as the settings file
    /// has it now, its program where the sandbox shows it, a remote one's place added to the network list of
    /// this agent alone (`AgentEntry::with_mcp`). A tool that is gone from the settings, or whose program is not
    /// there, refuses the agent: a task is not run with fewer tools than its agent names, as it is not run with
    /// another login. With no tools the agent is as the settings give it, with no MCP server at all.
    pub(crate) fn with_tools(&self, agent: AgentEntry, tools: &[String]) -> R<AgentEntry> {
        if tools.is_empty() {
            return Ok(agent);
        }
        let here = self.agents();
        let mut servers = Vec::new();
        for id in tools {
            let server = here.mcp.iter().find(|m| m.id == *id).ok_or_else(|| {
                no(
                    409,
                    format!(
                        "this task's agent uses the tool {id}, which the settings file no longer has ([mcp.{id}]), \
                         and it is not run with fewer tools instead: put the tool back, or start a new task as an \
                         agent that does not name it"
                    ),
                )
            })?;
            servers.push(server.clone());
        }
        // A remote tool's address that is this page: the page answers the agent's own requests, so it is never one.
        if let Some((host, port)) = servers
            .iter()
            .filter_map(|s| s.place())
            .find(|(host, port)| self.is_this_page(host, *port))
        {
            return Err(no(
                409,
                format!(
                    "a tool's url names Workroom's own page ({host}:{port}): an agent must not reach the page that \
                     answers its requests"
                ),
            ));
        }
        agent.with_mcp(&servers, &self.home).map_err(|why| {
            no(
                409,
                format!("{why}. The task is not run with fewer tools than its agent names"),
            )
        })
    }

    /// The record's actor for the agent that works on a task: `agent:ID`, and `agent:ORG/ID` for a task of an
    /// organization other than the built-in one.
    pub(crate) fn agent_actor(&self, task_id: i64) -> String {
        crate::orgs::agent_actor(&self.org_of_task(task_id), &self.agent_id(task_id))
    }

    /// The name of the agent that works on a task, as sessions, the record and commits name it.
    pub(crate) fn agent_id(&self, task_id: i64) -> String {
        self.agent_of_task(task_id)
            .map(|a| a.id.clone())
            .unwrap_or_else(|_| self.agents().every.id.clone())
    }

    /// An account or an agent program by the word a task or the record names it with, as a person reads it: the
    /// account's label, else the program's name. The word itself only when it is neither.
    pub(crate) fn account_name(&self, id: &str) -> String {
        let agents = self.agents();
        if let Some(a) = agents.account(id) {
            return a.name();
        }
        if agents.every.id == id {
            return agents.name_of(&agents.every);
        }
        match AgentKind::ALL.iter().find(|k| k.word() == id) {
            Some(k) => k.name().to_string(),
            None => id.to_string(),
        }
    }

    /// Who speaks in a task, as a person reads it: the named agent on it now, else what it runs as (its account's
    /// label or its program's name). Never a name of Workroom's choosing: a turn on a local model is not "Claude".
    pub(crate) fn speaker(&self, task_id: i64) -> String {
        let named = self
            .row("tasks", task_id)
            .ok()
            .and_then(|t| t["agent_name"].as_str().map(|n| n.trim().to_string()))
            .unwrap_or_default();
        if named.is_empty() {
            self.account_name(&self.agent_id(task_id))
        } else {
            named
        }
    }

    /// What a person allowed for every task of a project, in answer to a request.
    pub(super) fn project_allowed(&self, project_id: i64) -> R<Value> {
        Ok(allowed_rows(self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM project_rules WHERE project_id = ?1 ORDER BY id",
                params![project_id],
            )
        })?))
    }

    /// The "always allow" answers that hold in a task: those given in it, and those given for its project.
    pub(super) fn grants(&self, task_id: i64) -> Vec<rules::Grant> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT tool, prefix, 0 AS project FROM rules WHERE task_id = ?1 \
                 UNION ALL SELECT tool, prefix, 1 AS project FROM project_rules \
                 WHERE project_id = (SELECT project_id FROM tasks WHERE id = ?1)",
                params![task_id],
            )
        })
        .unwrap_or_default()
        .iter()
        .filter_map(|r| {
            Some(rules::Grant {
                tool: r["tool"].as_str()?.to_string(),
                prefix: r["prefix"].as_str().unwrap_or("").to_string(),
                project: r["project"] == 1,
            })
        })
        // Words that let any code through are no grant (`drop_open_grants`); they would cover nothing anyway.
        .filter(|g| g.prefix.is_empty() || !rules::runs_whatever(&g.prefix))
        .collect()
    }

    /// Take out the "always allow" answers an earlier version took whose words let any code through
    /// (`rules::runs_whatever`): `python3`, `bash -lc`, `sudo bash` and the like. They cover nothing now; at the start
    /// each is taken out, with an entry in the record (`permission.rule_dropped`), and one given in a task says so in
    /// it, so the person knows to allow the script or module the agent runs instead.
    fn drop_open_grants(&self) {
        for (table, scope) in [("rules", "task"), ("project_rules", "project")] {
            let rows = self
                .db(|c| {
                    db::rows(
                        c,
                        &format!("SELECT * FROM {table} WHERE prefix != '' ORDER BY id"),
                        [],
                    )
                })
                .unwrap_or_default();
            for r in rows {
                let prefix = r["prefix"].as_str().unwrap_or("");
                if !rules::runs_whatever(prefix) {
                    continue;
                }
                let id = r["id"].as_i64().unwrap_or(0);
                if self
                    .db(|c| {
                        db::exec(
                            c,
                            &format!("DELETE FROM {table} WHERE id = ?1"),
                            params![id],
                        )
                    })
                    .is_err()
                {
                    continue;
                }
                let why = "its words let any code through: a program that runs the code it is handed, without the \
                           script or module it runs";
                let tool = r["tool"].as_str().unwrap_or("");
                let (owner, subject_of) = if scope == "task" {
                    let task = r["task_id"].as_i64().unwrap_or(0);
                    self.emit(
                        task,
                        0,
                        "note",
                        json!({"text": format!(
                            "The \"always allow\" for commands that start with \"{prefix}\" was taken out: those words let \
                             any code through. Allow the script or module the agent runs instead (\"python3 -m unittest\", \
                             \"bash scripts/check.sh\"), or answer each request."), "error": true}),
                    );
                    (json!({"task": task}), subject(task))
                } else {
                    let project = r["project_id"].as_i64().unwrap_or(0);
                    self.emit(0, 0, "state", json!({"project": project}));
                    (json!({"project": project}), format!("project/{project}"))
                };
                let mut detail =
                    json!({"tool": tool, "prefix": prefix, "scope": scope, "why": why});
                if let (Some(d), Some(o)) = (detail.as_object_mut(), owner.as_object()) {
                    d.extend(o.clone());
                }
                if let Err(e) = self.rec("workroom", "permission.rule_dropped", &subject_of, detail)
                {
                    eprintln!("workroom: NOT RECORDED (permission.rule_dropped): {e}");
                }
            }
        }
    }

    /// What a task allows now: its grants and those of its project, and its agent's rules (the defaults when the
    /// settings cannot be read, as then the task's requests are refused anyway).
    fn allowed_now(&self, task_id: i64) -> (Vec<rules::Grant>, rules::Rules) {
        let rules = self
            .agent_of_task(task_id)
            .map(|a| a.rules)
            .unwrap_or_default();
        (self.grants(task_id), rules)
    }

    // ------------------------------------------------------------------ reading

    pub fn state(&self) -> R<Value> {
        let agents = self.agents();
        let agent = &agents.every;
        let (mut projects, mut tasks, pending, sessions, last, waiting, checks, granted) = self.db(|c| {
            Ok((
                db::rows(c, "SELECT * FROM projects ORDER BY id", [])?,
                db::rows(c, "SELECT * FROM tasks WHERE state != 'discarded' ORDER BY id DESC", [])?,
                db::rows(
                    c,
                    "SELECT task_id, COUNT(*) AS n FROM permissions WHERE state = 'pending' GROUP BY task_id",
                    [],
                )?,
                db::rows(c, "SELECT task_id, cost_usd, no_cost FROM sessions ORDER BY id", [])?,
                db::one(c, "SELECT COALESCE(MAX(id), 0) AS id FROM events", [])?,
                db::rows(
                    c,
                    "SELECT p.id AS permission_id, p.task_id, p.tool, p.input, p.asked_ts, t.title FROM permissions p \
                     JOIN tasks t ON t.id = p.task_id WHERE p.state = 'pending' AND t.state != 'discarded' ORDER BY p.id",
                    [],
                )?,
                db::rows(
                    c,
                    "SELECT task_id, state, head FROM checks WHERE id IN (SELECT MAX(id) FROM checks GROUP BY task_id)",
                    [],
                )?,
                db::rows(c, "SELECT * FROM project_rules ORDER BY id", [])?,
            ))
        })?;
        // For the Overview: when each task came to its state, and the last thing its agent did, cut short. One look back
        // along each task's events, newest first, so a long task costs no more than a short one.
        let ids: Vec<i64> = tasks
            .iter()
            .map(|t| t["id"].as_i64().unwrap_or(0))
            .collect();
        let lately = self.db(|c| {
            ids.iter()
                .map(|id| {
                    let since = db::one(
                        c,
                        "SELECT ts FROM events WHERE task_id = ?1 AND kind = 'state' ORDER BY id DESC LIMIT 1",
                        params![id],
                    )?;
                    let act = db::one(
                        c,
                        "SELECT ts, kind, data FROM events WHERE task_id = ?1 AND kind IN ('tool', 'say', 'ask') \
                         ORDER BY id DESC LIMIT 1",
                        params![id],
                    )?;
                    Ok((since, act))
                })
                .collect::<Result<Vec<_>, String>>()
        })?;
        let ended = self.last_author_turns()?;
        for (task, (since, act)) in tasks.iter_mut().zip(lately) {
            task["last_turn"] = ended
                .get(&task["id"].as_i64().unwrap_or(0))
                .cloned()
                .unwrap_or(Value::Null);
            task["state_ts"] = since.map_or(task["created_ts"].clone(), |s| s["ts"].clone());
            task["activity"] = act.map_or(Value::Null, |a| {
                let data = a["data"].as_str().and_then(|s| serde_json::from_str::<Value>(s).ok());
                json!({"ts": a["ts"], "kind": a["kind"], "data": clip_value(&data.unwrap_or(Value::Null), 200)})
            });
        }
        // Every request and question that waits on the person, oldest first, with one line on what it is about, and
        // the words offered for "always allow" under its task's rules.
        let mut allowed_of: HashMap<i64, (Vec<rules::Grant>, rules::Rules)> = HashMap::new();
        let waiting: Vec<Value> = waiting
            .into_iter()
            .map(|mut w| {
                let input = w["input"]
                    .as_str()
                    .and_then(|s| serde_json::from_str::<Value>(s).ok())
                    .unwrap_or(Value::Null);
                w["what"] = json!(summarize(w["tool"].as_str().unwrap_or(""), &input));
                let task_id = w["task_id"].as_i64().unwrap_or(0);
                let allowed = allowed_of
                    .entry(task_id)
                    .or_insert_with(|| self.allowed_now(task_id));
                w["prefix"] = json!(offered_prefix(
                    w["tool"].as_str().unwrap_or(""),
                    &input,
                    allowed
                ));
                if let Some(o) = w.as_object_mut() {
                    o.remove("input");
                }
                w
            })
            .collect();
        // Messages between agents that are held for the person (`messages.rs`), oldest first: Needs you lists them, and
        // each task counts its own.
        let held: Vec<Value> = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT m.id, m.from_task, m.from_name, m.to_task, m.text, m.needs_reply, m.why, m.created_ts, \
                     t.title AS to_title, f.title AS from_title FROM messages m JOIN tasks t ON t.id = m.to_task \
                     LEFT JOIN tasks f ON f.id = m.from_task WHERE m.state = 'held' AND t.state != 'discarded' ORDER BY m.id",
                    [],
                )
            })?
            .into_iter()
            .map(|mut m| {
                m["text"] = json!(clip(m["text"].as_str().unwrap_or(""), 600));
                m["needs_reply"] = json!(m["needs_reply"] == json!(1));
                m
            })
            .collect();
        // The quick chats' project is Workroom's own, not one of the person's: its tasks say they are chats.
        let chats_id = projects
            .iter()
            .find(|p| p["kind"] == chats::CHATS)
            .map(|p| p["id"].clone());
        projects.retain(|p| p["kind"] != chats::CHATS);
        // What each project's agents run with, where the project has settings of its own.
        for project in projects.iter_mut() {
            let dir = project["path"].as_str().unwrap_or("").to_string();
            let own: Vec<&str> = agents
                .own
                .get(&dir)
                .map(|v| v.iter().map(|(k, _)| *k).collect())
                .unwrap_or_default();
            let a = agents.for_dir(&dir);
            project["own_settings"] = json!(own);
            project["org"] = json!(agents.org_of(&dir));
            // What a person allowed for every task of this project, in answer to a request.
            project["allowed"] = allowed_rows(
                granted
                    .iter()
                    .filter(|r| r["project_id"] == project["id"])
                    .cloned()
                    .collect(),
            );
            // `word` is what a task names: a kind's word, or an account's id.
            project["kinds"] = json!(kinds_offered(&agents, &dir));
            project["agent"] = json!({
                "id": a.id,
                "kind": a.kind.name(),
                "network": a.reaches(),
                "rules": {
                    "edits": a.rules.edits.word(),
                    "commands": a.rules.commands.word(),
                    "other_tools": a.rules.other_tools.word(),
                    "read_commands": if a.rules.read_commands { "allow" } else { "ask" },
                },
            });
        }
        // Items whose last turn its account's usage limit cut: Workroom starts it again by itself at this time.
        let resumes = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT task_id, MAX(at) AS at FROM resume_after_limit GROUP BY task_id",
                    [],
                )
            })
            .unwrap_or_default();
        let mut versions = HashMap::new();
        for task in tasks.iter_mut() {
            let id = task["id"].clone();
            // The final step of its own workflow it has come to, its work not merged yet: Finish is left to do.
            task["ended_in"] = self.ended_in_flow(task, &mut versions);
            task["resumes_at"] = resumes
                .iter()
                .find(|r| r["task_id"] == id)
                .map_or(Value::Null, |r| r["at"].clone());
            let n = pending
                .iter()
                .find(|p| p["task_id"] == id)
                .map_or(0, |p| p["n"].as_i64().unwrap_or(0));
            let mine: Vec<&Value> = sessions.iter().filter(|s| s["task_id"] == id).collect();
            let cost: f64 = mine
                .iter()
                .map(|s| s["cost_usd"].as_f64().unwrap_or(0.0))
                .sum();
            actions::show_own_agent(task);
            task["pending"] = json!(n);
            task["messages_held"] = json!(held.iter().filter(|m| m["to_task"] == id).count());
            task["chat"] = json!(chats_id.as_ref() == Some(&task["project_id"]));
            // What its turns reported, added up. Where none reported a cost and one said why not, the total is
            // unknown (null) with that reason: a turn on a model server of the person's own has no cost to show.
            let no_cost = mine
                .iter()
                .rev()
                .find_map(|s| s["no_cost"].as_str().filter(|w| !w.is_empty()));
            task["cost_usd"] = match no_cost {
                Some(_) if cost == 0.0 => Value::Null,
                _ => json!(cost),
            };
            task["no_cost"] = json!(no_cost.unwrap_or(""));
            // The task's latest check, and whether it ran on the commit the task is at.
            task["check"] = checks
                .iter()
                .find(|c| c["task_id"] == id)
                .map_or(Value::Null, |c| {
                    json!({"state": c["state"], "current": c["head"] != "" && c["head"] == task["head_sha"]})
                });
        }
        Ok(json!({
            "product": "Workroom",
            "version": env!("CARGO_PKG_VERSION"),
            "home": self.home.to_string_lossy(),
            "agent": {
                "id": agent.id,
                "kind": agent.kind.name(),
                "program": agent.program.to_string_lossy(),
                "sign_in": if agent.login_file.is_some() { "the program's own sign-in, shown to it read-only" } else { "none" },
                "network": agent.reaches(),
                "sandbox": Backend::Bwrap.label(),
                "rules": {
                    "edits": agent.rules.edits.word(),
                    "commands": agent.rules.commands.word(),
                    "other_tools": agent.rules.other_tools.word(),
                    "read_commands": if agent.rules.read_commands { "allow" } else { "ask" },
                },
            },
            "projects": projects,
            // The project that holds the quick chats, once there is one; its tasks are marked `chat`.
            "chats_project": chats_id,
            // The agents a quick chat can run: those every project without settings of its own can.
            "chat_kinds": kinds_offered(&agents, &self.home.join("chats").to_string_lossy()),
            // The agents a task on a project with no settings of its own can run, what new work runs as first, each
            // with the places it reaches: setup and Settings say them.
            "kinds": kinds_offered(&agents, ""),
            "tasks": tasks,
            // What each agent last said it offers: the reply box's menus, for a task whose agent has not reported yet.
            "agent_reports": self.reports_by_agent(),
            "last_event": last.map_or(json!(0), |l| l["id"].clone()),
            "waiting": waiting,
            "held_messages": held,
            // Follow-up tasks agents proposed, waiting for the person to start or dismiss (`proposals.rs`).
            "proposals": self.open_proposals(),
            // "Before you start" waits to be read: a change made anywhere (an account added, a setting, the terminal)
            // shows the page's banner at its next reading of the state.
            "consent_needed": self.require_consent().is_err(),
        }))
    }

    fn parse_events(rows: Vec<Value>) -> Vec<Value> {
        rows.into_iter()
            .map(|mut e| {
                let data = e["data"]
                    .as_str()
                    .and_then(|s| serde_json::from_str(s).ok());
                e["data"] = data.unwrap_or(Value::Null);
                e
            })
            .collect()
    }

    /// How the last turn of each task's author ended: `state` (`done`, `failed`, `stopped`) and `outcome`, the words
    /// that say why. A failed turn leaves the task waiting on the person, as a finished one does, but with nothing new to
    /// finish: the page tells the two apart by this. A turn still running is left out.
    fn last_author_turns(&self) -> R<HashMap<i64, Value>> {
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT s.task_id, t.state, t.outcome, t.ended_ts FROM turns t JOIN sessions s ON s.id = t.session_id \
                 WHERE t.id IN (SELECT MAX(t2.id) FROM turns t2 JOIN sessions s2 ON s2.id = t2.session_id \
                 WHERE s2.role = 'author' GROUP BY s2.task_id) AND t.state != 'running'",
                [],
            )
        })?;
        Ok(rows
            .into_iter()
            .map(|r| {
                let id = r["task_id"].as_i64().unwrap_or(0);
                let outcome = clip_ends(r["outcome"].as_str().unwrap_or(""), 600);
                (
                    id,
                    json!({"state": r["state"], "outcome": outcome, "ended_ts": r["ended_ts"]}),
                )
            })
            .collect())
    }

    pub fn task_view(&self, task_id: i64) -> R<Value> {
        // The task, its turns and the messages that wait in it are read in one go, as they are written (a waiting
        // message leaves the line as its turn begins and the task works): a view never shows a turn running in a task
        // read a moment before as idle, with the message it sends gone from the line.
        let (task, sessions, turns, mut perms, events, queued) = self.db(|c| {
            Ok((
                db::one(c, "SELECT * FROM tasks WHERE id = ?1", params![task_id])?,
                db::rows(c, "SELECT * FROM sessions WHERE task_id = ?1 ORDER BY id", params![task_id])?,
                db::rows(
                    c,
                    "SELECT t.* FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?1 ORDER BY t.id",
                    params![task_id],
                )?,
                db::rows(
                    c,
                    // How many requests the same turn made before each one, so the page can show a new request as new and
                    // not as the last one coming back.
                    "SELECT p.*, (SELECT COUNT(*) FROM permissions q WHERE q.turn_id = p.turn_id AND q.id < p.id) AS asked_before \
                     FROM permissions p WHERE p.task_id = ?1 AND p.state = 'pending' ORDER BY p.id",
                    params![task_id],
                )?,
                db::rows(
                    c,
                    &format!("SELECT * FROM (SELECT * FROM events WHERE task_id = ?1 ORDER BY id DESC LIMIT {MAX_VIEW_EVENTS}) ORDER BY id"),
                    params![task_id],
                )?,
                composer::queued_in(c, task_id)?,
            ))
        })?;
        let mut task = task.ok_or_else(|| not_found("task", task_id))?;
        // A turn its account's usage limit cut starts again by itself at this time; the page says so, not "failed".
        task["resumes_at"] = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT MAX(at) AS at FROM resume_after_limit WHERE task_id = ?1",
                    params![task_id],
                )
            })
            .ok()
            .and_then(|r| r.first().map(|r| r["at"].clone()))
            .unwrap_or(Value::Null);
        // What the person attached to the task's own prompt, by name and size.
        task["prompt_attachments"] = self.task_attached(task_id).shown();
        task["last_turn"] = self
            .last_author_turns()?
            .remove(&task_id)
            .unwrap_or(Value::Null);
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        // The words offered for "always allow" are those that would cover the command, with what the task allows.
        let allowed = if perms.is_empty() {
            (Vec::new(), rules::Rules::default())
        } else {
            self.allowed_now(task_id)
        };
        for p in perms.iter_mut() {
            let input = p["input"]
                .as_str()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or(Value::Null);
            p["prefix"] = json!(offered_prefix(
                p["tool"].as_str().unwrap_or(""),
                &input,
                &allowed
            ));
            p["input"] = input;
        }
        let chat = project["kind"] == chats::CHATS;
        task["chat"] = json!(chat);
        let agent = self.task_agent(task_id).ok();
        // Where the task stands in its workflow: its step, whether it waits for the person and why, the words
        // offered, and what the workflow last did.
        let workflow = self.flow_view(&task);
        // The step that ended its workflow, as the state's list of tasks says it: the page reads it here too.
        task["ended_in"] = self.ended_in_flow(&task, &mut HashMap::new());
        // Who speaks in it now, and what it runs as, in the person's words (an account's label, not its id).
        task["speaker"] = json!(self.speaker(task_id));
        task["runs_as_name"] = json!(self.account_name(&self.agent_id(task_id)));
        // The item's agent is the one it was made to run as; the one a step put on it is beside it (`agent_on`).
        actions::show_own_agent(&mut task);
        Ok(json!({
            "task": task,
            "project": project,
            // A quick chat: no project of the person's, nothing to finish.
            "chat": chat,
            // A cost no program reported is null here, with `no_cost` saying why.
            "sessions": db::unknown_costs(sessions),
            "turns": db::unknown_costs(turns),
            "permissions": perms,
            // What a person allowed without asking, in words: in this task, then for its project.
            "rules": self.grants(task_id).iter().map(|g| if !g.project { g.words() } else if chat { format!("{} (every quick chat)", g.words()) } else { format!("{} (this project)", g.words()) }).collect::<Vec<_>>(),
            "check": self.last_check(task_id),
            // The places the task's agent reaches, as its sandbox is made (`AgentEntry::reaches`): its account's own,
            // not those of what new work runs as. None when the settings no longer offer what it runs as.
            "network": agent.as_ref().map(|a| a.reaches()),
            // What a command the agent runs reaches: Claude Code's own command sandbox, switched on by the wall,
            // takes the network from its commands (`wall::settings`); another program's commands reach what it does.
            "commands_network": agent.as_ref().map(|a| if a.protocol() == Protocol::ClaudeStream { Vec::new() } else { a.reaches() }),
            "workflow": workflow,
            "queued": queued,
            "events_cut": events.len() >= MAX_VIEW_EVENTS,
            "events": Self::parse_events(events),
        }))
    }

    pub fn events_after(&self, after: i64) -> Vec<Value> {
        Self::parse_events(
            self.db(|c| {
                db::rows(
                    c,
                    &format!("SELECT * FROM events WHERE id > ?1 ORDER BY id LIMIT {EVENT_BATCH}"),
                    params![after],
                )
            })
            .unwrap_or_default(),
        )
    }

    pub fn diff(&self, task_id: i64) -> R<Value> {
        self.diff_cut(task_id, MAX_PATCH)
    }

    /// The task's change as `diff` gives it, with its patch cut at `max_patch` bytes: 0 for the list of files alone.
    pub(super) fn diff_cut(&self, task_id: i64, max_patch: usize) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        let (worktree, base) = (
            task["worktree"].as_str().unwrap_or(""),
            task["base_sha"].as_str().unwrap_or(""),
        );
        if worktree.is_empty() {
            return Ok(
                json!({"base": "", "head": "", "stat": "", "files": [], "patch": "", "cut": false}),
            );
        }
        let wt = Path::new(worktree);
        // Where the base branch is now, for an open task: it may have moved on since the task started, and a finish
        // merges onto where it is then, not onto `base`.
        let mut base_tip = String::new();
        // Files in the worktree that no commit holds (edited there by hand since the last turn): a finish does not
        // take them, and its confirm says so.
        let mut uncommitted = None;
        let (d, head, dir) = if wt.is_dir() && worktree::is_worktree(wt) {
            uncommitted = worktree::uncommitted_work(wt).ok();
            let d = worktree::diff(wt, base, max_patch).map_err(|e| no(500, e))?;
            if !TaskState::is_closed(&task) {
                let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
                base_tip = worktree::head_of(
                    Path::new(project["path"].as_str().unwrap_or("")),
                    project["base_branch"].as_str().unwrap_or(""),
                )
                .unwrap_or_default();
            }
            (d, worktree::head(wt).unwrap_or_default(), wt.to_path_buf())
        } else {
            // A merged task's worktree is removed (`tidy.rs`), a discarded one's too: the change is read in the
            // project folder, to the branch's tip while it is there, else to the last commit the task kept.
            let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
            let repo = Path::new(project["path"].as_str().unwrap_or(""));
            let branch = task["branch"].as_str().unwrap_or("");
            let head = if !branch.is_empty() && worktree::branch_exists(repo, branch) {
                worktree::head_of(repo, branch).unwrap_or_default()
            } else {
                task["head_sha"].as_str().unwrap_or("").to_string()
            };
            if head.is_empty() || base.is_empty() {
                return Ok(
                    json!({"base": base, "head": head, "branch": task["branch"], "stat": "", "files": [], "patch": "", "cut": false}),
                );
            }
            let d = worktree::diff_to(repo, base, &head, max_patch).map_err(|e| no(500, e))?;
            (d, head, repo.to_path_buf())
        };
        // How many commits the branch has since it left the base: what Finish would bring, as its confirmation says.
        let commits = worktree::commits_between(&dir, base, &head).ok();
        Ok(json!({
            "base": base,
            "base_tip": base_tip,
            "head": head,
            "branch": task["branch"],
            "commits": commits,
            "stat": d.stat,
            "files": d.files.iter().map(|(s, f)| json!({"status": s, "path": f})).collect::<Vec<_>>(),
            "patch": d.patch,
            "cut": d.cut,
            "uncommitted": uncommitted,
        }))
    }

    /// One file of the task's change as it was where the work started (`side` "old") and as it is (`side` "new"), for
    /// the Changes view's previews (rendered Markdown, a table, a picture): text up to 1 MB, a picture (PNG, JPEG, GIF
    /// or WebP, by its name) up to 5 MB as base64. Read from the same commits as the diff, never from the files on
    /// disk; `kind` is `missing` where that side has no such file (a new one, a removed one).
    pub fn task_file(&self, task_id: i64, path: &str, side: &str) -> R<Value> {
        const TEXT: usize = 1 << 20;
        const PICTURE: usize = 5 << 20;
        use base64ct::Encoding;
        let task = self.row("tasks", task_id)?;
        let base = task["base_sha"].as_str().unwrap_or("").to_string();
        let worktree = task["worktree"].as_str().unwrap_or("");
        let wt = Path::new(worktree);
        let (dir, head) = if !worktree.is_empty() && wt.is_dir() && worktree::is_worktree(wt) {
            (wt.to_path_buf(), worktree::head(wt).unwrap_or_default())
        } else {
            let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
            let repo = PathBuf::from(project["path"].as_str().unwrap_or(""));
            let branch = task["branch"].as_str().unwrap_or("");
            let head = if !branch.is_empty() && worktree::branch_exists(&repo, branch) {
                worktree::head_of(&repo, branch).unwrap_or_default()
            } else {
                task["head_sha"].as_str().unwrap_or("").to_string()
            };
            (repo, head)
        };
        let commit = match side {
            "old" => base,
            "new" => head,
            _ => return Err(no(400, "`side` is old or new")),
        };
        if commit.is_empty() {
            return Err(no(409, "the task has no work to show yet"));
        }
        let lower = path.to_ascii_lowercase();
        let picture = [
            ("png", "image/png"),
            ("jpg", "image/jpeg"),
            ("jpeg", "image/jpeg"),
            ("gif", "image/gif"),
            ("webp", "image/webp"),
        ]
        .iter()
        .find(|(end, _)| lower.ends_with(&format!(".{end}")))
        .map(|(_, t)| *t);
        let max = if picture.is_some() { PICTURE } else { TEXT };
        let Some((bytes, cut)) = worktree::blob_at(&dir, &commit, path, max) else {
            return Ok(json!({"path": path, "side": side, "kind": "missing"}));
        };
        Ok(match picture {
            Some(t) if !cut => {
                json!({"path": path, "side": side, "kind": "image", "type": t, "size": bytes.len(),
                "data": base64ct::Base64::encode_string(&bytes)})
            }
            Some(_) => json!({"path": path, "side": side, "kind": "too_large", "max": max}),
            None if bytes.contains(&0) => {
                json!({"path": path, "side": side, "kind": "binary", "size": bytes.len()})
            }
            None => {
                json!({"path": path, "side": side, "kind": "text", "text": String::from_utf8_lossy(&bytes), "cut": cut})
            }
        })
    }

    pub fn record_entries(&self, task_id: Option<i64>, limit: usize) -> R<Value> {
        let path = crate::paths::record_file(&self.home);
        let _lock = ledger::record::read_lock(&path);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(no(500, format!("the record cannot be read: {e}"))),
        };
        let want = task_id.map(subject);
        let mut entries: Vec<Value> = text
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            // A task's entries: those about it, and the decisions an earlier version kept for it, which are about
            // their area and name the task.
            .filter(|e| {
                want.as_deref().is_none_or(|s| {
                    e["subject"] == s
                        || (e["action"] == "decision" && e["detail"]["task"].as_i64() == task_id)
                })
            })
            .collect();
        let total = entries.len();
        if entries.len() > limit {
            entries.drain(..entries.len() - limit);
        }
        Ok(json!({"total": total, "entries": entries}))
    }

    /// "Before you start", as it reads with the settings this program runs with, and whether it is accepted.
    pub fn consent_view(&self) -> R<Value> {
        let last = self.consent_word().map_err(|e| no(500, e))?;
        Ok(crate::consent::status_of(last.as_ref(), &self.facts()))
    }

    /// The record's last word about consent. The record is read again only when it changed since the last reading:
    /// it is asked before every start of an agent, and it can be changed from a terminal while this program runs.
    fn consent_word(&self) -> Result<Option<crate::consent::Last>, String> {
        let file = crate::paths::record_file(&self.home);
        let mut cached = lock(&self.consent_word);
        let seen = Seen::of(std::slice::from_ref(&file));
        if let Some((was, last)) = cached.as_ref() {
            if *was == seen {
                return Ok(last.clone());
            }
        }
        let last = crate::consent::last_word(&file)?;
        *cached = Some((seen, last.clone()));
        Ok(last)
    }

    /// Accept the text the page showed. `hash` is that text's: a text that changed meanwhile is not accepted.
    pub fn accept_consent(&self, hash: &str) -> R<Value> {
        let facts = self.facts();
        if hash != crate::consent::hash(&facts) {
            return Err(no(
                409,
                "\"Before you start\" changed since this page showed it. Read it again.",
            ));
        }
        self.rec(
            "person",
            "consent.accept",
            "consent",
            crate::consent::accept_detail(&facts, "page"),
        )
        .map_err(|e| {
            no(
                500,
                format!("the acceptance could not be written to the record: {e}"),
            )
        })?;
        self.consent_view()
    }

    /// No agent starts before "Before you start" is accepted as it reads now.
    pub(crate) fn require_consent(&self) -> R<()> {
        match self.consent_word() {
            Ok(last) if crate::consent::accepts(last.as_ref(), &self.facts()) => Ok(()),
            Ok(_) => Err(no(409, crate::consent::REFUSAL)),
            Err(e) => Err(no(500, e)),
        }
    }

    fn facts(&self) -> crate::consent::Facts {
        crate::consent::Facts::of_agents(&self.agents(), &self.home)
    }

    /// The same check as `workroom record verify`: the chain against itself and against the anchor copy. The page
    /// asks often; while neither the record nor the database that holds its anchor copy has changed, the last answer
    /// is given again (`checked_ts` says when the check ran). Otherwise the check goes on from the last one that
    /// found the record intact, when every byte it read and every anchor up to there are still the same: only the
    /// entries added since are worked out (`whole` is false), and the answer is the one a check of everything gives.
    /// `fresh` checks every entry again, whatever. `check` is the record's check as `GET /api/health` lists it.
    pub fn verify(&self, fresh: bool) -> R<Value> {
        let file = crate::paths::record_file(&self.home);
        let db = crate::paths::db_file(&self.home);
        let _lock = ledger::record::read_lock(&file);
        let seen = (
            Seen::of(std::slice::from_ref(&file)),
            Seen::written(&[db.clone(), self.home.join("workroom.db-wal")]),
        );
        let mut cached = lock(&self.verified);
        if let Some((was, answer)) = cached.as_ref().filter(|_| !fresh) {
            if *was == seen {
                return Ok(answer.clone());
            }
        }
        let anchors = Store::open_read_only(&db)
            .and_then(|s| s.anchors())
            .map_err(|e| no(500, e))?;
        let since = if fresh {
            None
        } else {
            lock(&self.record_checked).clone()
        };
        let checked = ledger::report::verify_since(&file, Some(&anchors), since.as_ref())
            .map_err(|e| no(500, e))?;
        *lock(&self.record_checked) = checked.checked;
        let r = checked.report;
        let mut answer = json!({
            "whole": checked.whole,
            "ok": r.ok,
            "entries": r.entries,
            "anchored": r.anchored,
            "head": r.head,
            "problems": r.problems.iter().map(|p| json!({"line": p.line, "seq": p.seq, "problem": p.problem})).collect::<Vec<_>>(),
            "command": self.verify_command(),
            "checked_ts": now(),
        });
        // The same check, in the same words, as `GET /api/health` gives.
        answer["check"] = health::record_check(Ok(&answer)).json();
        *cached = Some((seen, answer.clone()));
        Ok(answer)
    }

    /// The command that checks this record, as a person can paste it: this program by its path, since `workroom` is
    /// usually not on PATH.
    pub fn verify_command(&self) -> String {
        format!(
            "{} record verify --home {}",
            agent::accounts::shell_word(&self.cfg.program_bin.to_string_lossy()),
            agent::accounts::shell_word(&self.home.to_string_lossy())
        )
    }
}

fn allow_response(request_id: &str, input: Value) -> Value {
    json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id,
        "response": {"behavior": "allow", "updatedInput": input}}})
}

fn deny_response(request_id: &str, message: &str) -> Value {
    json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id,
        "response": {"behavior": "deny", "message": message}}})
}

/// What a task on the project in `dir` can run, for a form: what it runs when nobody chooses first (`default`,
/// `agent.default` where it is offered there, else the project's own), then the others. `word` is what a task names
/// (a kind's word or an account's id); `own` marks the project's own agent and `server` an account on a model server
/// of the person's own, which has no sign-in.
pub(crate) fn kinds_offered(agents: &crate::settings::Agents, dir: &str) -> Vec<Value> {
    let default = agents.default_word(dir);
    let mut all: Vec<Value> = agents
        .offered(dir)
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let first = if default.is_empty() { i == 0 } else { o.id == default };
            // How it reaches its model, for the words of a choice: a model server of the person's own (no sign-in),
            // an API key, or the program's own sign-in.
            let way = match o.server.as_ref() {
                Some(s) if s.key.is_some() => "key",
                Some(_) => "server",
                None => "signin",
            };
            // Where its tasks reach, and the one model of an account that fixes it (a model server, or a key with
            // a model named): a menu of other models would change nothing.
            json!({"word": o.id, "name": agents.name_of(o), "kind": o.kind.word(), "default": first, "own": i == 0,
                "server": o.server.is_some(), "way": way, "network": o.reaches(), "model": composer::fixed_model(o)})
        })
        .collect();
    all.sort_by_key(|k| k["default"] != json!(true));
    all
}

/// Whether `host`, on the page's port, is the page: `localhost` or a name under it, a loopback address or "every
/// address", the host the page was started with (`started`, read as the start reads it), or a name whose addresses,
/// looked up as the proxy looks them up, include one of these. A page started on every address (`0.0.0.0`, `[::]`)
/// is reached on each address of this machine's interfaces as well, its address on the network among them. A name is
/// looked up only here, when the port is the page's.
fn names_the_page(host: &str, port: u16, started: Option<&str>) -> bool {
    use std::net::{IpAddr, ToSocketAddrs};
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    let started_ip = started
        .and_then(|h| crate::settings::parse_host(h).ok())
        .map(|ip| ip.to_canonical());
    let every = started_ip.is_some_and(|ip| ip.is_unspecified());
    let page = |ip: IpAddr| {
        let ip = ip.to_canonical();
        ip.is_loopback()
            || ip.is_unspecified()
            || Some(ip) == started_ip
            || (every && proxy::is_this_machine(ip))
    };
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return page(ip);
    }
    if started.is_some_and(|h| h.eq_ignore_ascii_case(&host)) {
        return true;
    }
    (host.as_str(), port)
        .to_socket_addrs()
        .is_ok_and(|mut addrs| addrs.any(|a| page(a.ip())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agents_lines_are_read_up_to_the_bound_and_a_longer_one_is_said() {
        let mut r = BufReader::new(&b"one\ntwo is long\nend"[..]);
        let mut buf = Vec::new();
        assert!(matches!(read_line(&mut r, &mut buf, 8), Line::Read));
        assert_eq!(buf, b"one\n");
        assert!(matches!(read_line(&mut r, &mut buf, 8), Line::TooLong));
        let mut r = BufReader::new(&b"last"[..]);
        assert!(matches!(read_line(&mut r, &mut buf, 8), Line::Read));
        assert_eq!(buf, b"last", "a last line without its end is still a line");
        assert!(matches!(read_line(&mut r, &mut buf, 8), Line::End));
    }

    #[test]
    fn refusals_say_what_is_missing_one_way_and_by_where_it_was_named() {
        let task = not_found("task", 5);
        assert_eq!(
            (task.status, task.text.as_str()),
            (404, "there is no task 5")
        );
        let org = not_found("organization", "news");
        assert_eq!(
            (org.status, org.text.as_str()),
            (404, "there is no organization \"news\"")
        );
        // Named in the body, not the path: a wrong request.
        let in_body = named_in_body(not_found("project", 9));
        assert_eq!(
            (in_body.status, in_body.text.as_str()),
            (400, "there is no project 9")
        );
        assert_eq!(named_in_body(conflict("in use")).status, 409);
        assert_eq!(bad_input("x").status, 400);
    }

    #[test]
    fn the_walls_settings_are_private_and_written_beside_their_folder() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let home = std::env::temp_dir().join(format!("wr-wall-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("wall")).unwrap();
        let file = home.join("wall").join("managed-settings.json");
        // One that is wrong and open to others is replaced by one for this user alone.
        std::fs::write(&file, "{}").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_wall(&home).unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().mode() & 0o777, 0o600);
        assert!(std::fs::read_to_string(&file).unwrap().contains("deny"));
        // Nothing is left beside it, in its folder or in the data folder.
        for dir in [home.join("wall"), home.clone()] {
            let new: Vec<_> = std::fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".new"))
                .collect();
            assert!(new.is_empty(), "{new:?}");
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_name_whose_address_is_this_machine_is_the_page() {
        for host in [
            "localhost",
            "models.localhost",
            "127.0.0.1",
            "127.0.0.2",
            "0.0.0.0",
            "[::1]",
            "::ffff:127.0.0.1",
        ] {
            assert!(names_the_page(host, 7480, None), "{host}");
        }
        // `127.1` is no address as written here, but the resolver (and so the proxy) takes it for 127.0.0.1: a name
        // whose DNS answer is this machine.
        assert!(names_the_page("127.1", 7480, None));
        // The host the page was started on, by its name or by a name of that address.
        let lan = [192, 168, 1, 20].map(|b: u8| b.to_string()).join(".");
        assert!(names_the_page("Desk", 7480, Some("desk")));
        assert!(names_the_page(&lan, 7480, Some(&lan)));
        // Another machine's address, and a name that is no machine's, are not.
        assert!(!names_the_page(&lan, 7480, None));
        assert!(!names_the_page("nowhere.invalid", 7480, None));
    }

    /// A page started on every address (`0.0.0.0`, `[::]`) is reached on each address of this machine, its address
    /// on the network among them: that address, or a name that resolves to it, is the page too. And the host it was
    /// started with is read as the start reads it, brackets and all.
    #[test]
    fn a_page_on_every_address_is_reached_on_this_machines_network_address() {
        let probe = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
        if probe.connect("192.0.2.1:9").is_ok() {
            let own = probe.local_addr().unwrap().ip();
            if !own.is_unspecified() && !own.is_loopback() {
                let own = own.to_string();
                for every in ["0.0.0.0", "[::]", "::"] {
                    assert!(names_the_page(&own, 7480, Some(every)), "{own} on {every}");
                }
                assert!(!names_the_page(&own, 7480, Some("127.0.0.1")), "{own}");
                assert!(!names_the_page(&own, 7480, None), "{own}");
            }
        }
        // An address of no interface here is not the page, however the page was started.
        assert!(!names_the_page("93.184.216.34", 7480, Some("0.0.0.0")));
        let v6 = "2001:db8::5";
        assert!(names_the_page(v6, 7480, Some(&format!("[{v6}]"))));
        assert!(names_the_page(
            &format!("[{v6}]"),
            7480,
            Some(&format!("[{v6}]"))
        ));
    }

    #[test]
    fn a_subject_is_cut_between_words() {
        assert_eq!(subject_line("Fix the board", 60), "Fix the board");
        assert_eq!(subject_line("  Fix the board  \nmore", 60), "Fix the board");
        assert_eq!(
            subject_line("Make the reply box grow with its text", 20),
            "Make the reply box…"
        );
        // Ending on a whole word already: nothing more is taken off.
        assert_eq!(
            subject_line("Make the reply box grow", 18),
            "Make the reply box…"
        );
        // A comma or dash left at the end goes with the cut.
        assert_eq!(
            subject_line("Mend it, then check the rest of it", 10),
            "Mend it…"
        );
        // One long word is cut where it must be, on a character.
        assert_eq!(
            subject_line(&"é".repeat(40), 11),
            format!("{}…", "é".repeat(5))
        );
        // A space too early would lose most of the line: the cut stays on the character.
        assert_eq!(
            subject_line("A verylongwordthatgoeson", 12),
            "A verylongwo…"
        );
    }

    #[test]
    fn a_long_text_is_cut_on_a_character_and_says_so() {
        assert_eq!(clip("short", 10), "short");
        let cut = clip("ééééé", 3);
        assert!(
            cut.starts_with('é') && cut.contains("more bytes not shown"),
            "{cut}"
        );
    }

    #[test]
    fn a_long_error_keeps_its_start_and_its_end() {
        assert_eq!(clip_ends("short", 10), "short");
        let said = format!(
            "API Error: 500 {} Jinja Exception: tool_reference is not a known part",
            "x".repeat(700)
        );
        let cut = clip_ends(&said, 120);
        assert!(cut.starts_with("API Error: 500"), "{cut}");
        assert!(cut.ends_with("tool_reference is not a known part"), "{cut}");
        assert!(cut.contains("bytes not shown"), "{cut}");
        assert!(cut.len() < 160, "{cut}");
        let cut = clip_ends(&"é".repeat(100), 51);
        assert!(cut.starts_with('é') && cut.ends_with('é'), "{cut}");
    }

    #[test]
    fn a_title_becomes_a_branch_name_part() {
        assert_eq!(slug("Add a README, please!"), "add-a-readme-please");
        assert_eq!(slug("***"), "");
        assert!(slug(&"x".repeat(100)).len() <= 32);
    }

    #[test]
    fn no_token_goes_into_the_record() {
        let fake = format!("sk-ant-api03-{}", "Ab1_Cd2-Ef".repeat(4));
        let v = to_ledger(&json!({"text": format!("here: {fake}"), "deep": [{"x": fake.clone()}]}));
        let line = ledger::json::canonical(&v).unwrap();
        assert!(!line.contains(&fake), "{line}");
        assert!(line.contains(agent::guards::TOKEN_REMOVED));
    }

    #[test]
    fn numbers_keep_their_kind_on_the_way_to_the_record() {
        let v = to_ledger(&json!({"n": 3, "f": 0.5, "s": "x", "l": [true, null]}));
        let LValue::Object(m) = v else {
            panic!("not an object")
        };
        assert_eq!(m["n"], LValue::Int("3".into()));
        assert_eq!(m["f"], LValue::Float(0.5));
        assert_eq!(
            m["l"],
            LValue::Array(vec![LValue::Bool(true), LValue::Null])
        );
    }

    #[test]
    fn a_tool_call_is_summed_up_in_one_line() {
        assert_eq!(summarize("Bash", &json!({"command": "ls"})), "ls");
        assert_eq!(
            summarize("Write", &json!({"file_path": "/w/a.txt", "content": "x"})),
            "/w/a.txt"
        );
        assert!(summarize("Other", &json!({"k": 1})).contains("\"k\""));
    }
}
