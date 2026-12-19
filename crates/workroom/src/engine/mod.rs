//! Tasks, sessions, workspaces, merges.
//!
//! A task belongs to a project (a git repository on this machine). Starting it makes a git worktree on a branch of
//! its own and an author session. A session is one conversation of the agent program; each prompt is a turn, and
//! each turn is one run of the program behind the session's fence (`workroom-fence`), resumed by the program's own
//! conversation id. The agent works on a copy of the worktree with no git metadata in it (git reads a view of the
//! history kept outside it, read-only); when a turn ends the files come back through the fence's one way out and
//! Workroom commits them on the task's branch. Every step is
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
use crate::rows;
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
mod after_finish;
mod agents_page;
mod asking;
mod backups;
mod base_remote;
mod budgets;
mod chats;
mod check;
mod composer;
mod copilot_login;
mod examples;
mod gate;
mod git_view;
mod goals;
mod health;
mod intake;
mod links;
mod mcp;
mod messages;
mod news;
mod notices;
mod org_files;
mod orgs;
mod probe;
mod program_runs;
mod prompts;
mod proposals;
mod publish;
mod reading;
mod recover;
mod referred;
mod requests;
mod rest;
mod restart;
mod rooms;
mod said;
mod session;
mod settings_page;
mod task_agent;
use task_agent::*;
mod tasks;
mod tidy;
mod turn;
mod update_waits;
mod usage;
mod warm;
mod workflows;
use proxy::Proxy;

/// The longest line taken from the agent. A longer one ends the turn.
const MAX_LINE: usize = 16 << 20;
/// How much of an agent's reply or result text is kept in its conversation event.
pub(super) const MAX_SAY_BYTES: usize = 100_000;
/// Worst-case base64 payload for one message's attachments (excluding JSON framing).
#[cfg(test)]
pub(crate) const MAX_ATTACHMENTS_B64: usize = composer::MAX_ATTACHMENTS * composer::MAX_IMAGE_B64;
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
worktree. Git there reads the project's history read-only (git status, diff and log work); do not commit, branch or \
push: when your turn ends Workroom brings your files back, commits them on the task's branch and shows the person the \
diff. Finishing is the person's step: Finish merges the task's branch into the project's base branch and then runs the \
project's own command for after Finish, if it has one; Finish runs no check of its own. The network is closed except for your own model. Work only inside \
the working folder. A person answers your permission requests and questions in Workroom's page; when you need a decision \
from them, ask with the AskUserQuestion tool. Create and change files with your file tools (Edit, Write), not with a \
shell command that writes them (a heredoc script, sed -i, a redirect): the person sees a file edit as a diff and their \
rule for edits applies to it, while shell commands follow their rule for commands.";
/// Added to either note in a turn that may only read the work (a step with `access: read`).
const READER_NOTE: &str = "\n\nThis turn only reads. Your working folder is read-only in it: you cannot change, add or \
remove a file there, nothing you write anywhere is brought back, and nothing is committed. Requests to change files are \
refused, and so is every command that does more than read. Read what you need, and say what you found in your reply.";
/// The same for an agent spoken to over the Agent Client Protocol, which asks the person through its permission
/// requests and has no question tool of Workroom's.
const AUTHOR_NOTE_ACP: &str = "You are running inside Workroom, in a sandbox. Your working folder is a copy of the \
task's git worktree. Git there reads the project's history read-only (git status, diff and log work); do not commit, \
branch or push: when your turn ends Workroom brings your files back, commits them on the task's branch and shows the \
person the diff. Finishing is the person's step: Finish merges the task's branch into the project's base branch and \
then runs the project's own command for after Finish, if it has one; Finish runs no check of its own. The network is closed except for your own model. Work \
only inside the working folder. A person answers your permission requests in Workroom's page; when you need a decision \
from them, say so in your reply and end your turn. Create and change files with your file editing tool, not with a \
shell command that writes them (a heredoc script, sed -i, a redirect): the person sees a file edit as a diff and their \
rule for edits applies to it, while shell commands follow their rule for commands.";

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
    /// A question asked with Workroom's own tool `ask_user` (`messages/`): the call that waits for the answer, which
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
    /// The program kept ready after the last turn, held still (`warm.rs`); none when programs are not kept.
    warm: Mutex<Option<warm::Kept>>,
    /// The turn whose program may be kept after its answer: its answer asks for that ([`Live::park`]) instead of
    /// closing the program's input. 0: none.
    may_park: AtomicI64,
    /// The last turn whose answer asked for its program to be kept. A late ask of an earlier turn's, in the same
    /// program kept since, is lower than the turn that runs and ends nothing.
    park: AtomicI64,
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

#[cfg(test)]
impl TurnCtx {
    /// A turn's context with nothing in it, for tests of what reads one.
    fn for_tests() -> TurnCtx {
        TurnCtx {
            rules: agent::rules::Rules::default(),
            sid: 1,
            task_id: 1,
            turn_id: 1,
            turn_no: 1,
            role: "author".into(),
            prompt: String::new(),
            resume: String::new(),
            cost_before: 0.0,
            kind: AgentKind::Claude,
            own_server: false,
            server_url: String::new(),
            model: String::new(),
            effort: String::new(),
            mode: "ask".into(),
            read_only: false,
            head: String::new(),
            worktree: PathBuf::new(),
            extra: composer::Extra::default(),
            allowed: Vec::new(),
            switch_told: String::new(),
            by: "person".into(),
            principal: None,
        }
    }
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
    /// What the program reported the turn used, for the meter (`budgets/`): the tokens of its answers added
    /// up, the model that answered last, and an ACP agent's last word on what its conversation has cost so far
    /// (an amount and its unit). Each is none or empty when the program did not say.
    tokens: Option<crate::budgets::Tokens>,
    model: String,
    acp_cost: Option<(f64, String)>,
    /// Where an ACP agent's turn stands.
    acp: acp::AcpTurn,
    /// The program said its account's usage limit refused it (`rest.rs`).
    limit: Option<rest::Limit>,
    /// The program was kept ready after its answer, held still (`warm.rs`), instead of being ended.
    parked: bool,
}

/// Shared state and locks for the running Workroom server.
///
/// Lock ordering (audited: no cycles; never acquire an outer lock while holding an inner one):
/// - `starting` is the outermost lifecycle gate (turn start, merge, update, reopen, discard,
///   restart). It may acquire any lock below; none below may acquire `starting`.
/// - `hub`, `offers`, and `awaiting` may call `self.db(...)` while held (`emit`, `keep_offer`,
///   `steer_messages`). `db` is a leaf and calls no other `Engine` lock.
/// - `verified` may acquire `record_checked` (both under `ledger::record::read_lock`).
/// - `seeding`, `firing`, `flowing`, and `checking` are independent operation gates.
/// - `db`, `record`, `live`, `retried`, `consent_word`, `agents`, `commands`, `intake`,
///   `backup_next`, and `tidied` are leaf locks.
/// - Outside `Engine`, `SAVING_ORG_FILES` is always acquired before `SAVING_SETTINGS`.
pub struct Engine {
    pub home: PathBuf,
    pub cfg: Config,
    db: Mutex<Connection>,
    record: Mutex<(Record, Store)>,
    hub: Mutex<Vec<SyncSender<(i64, String)>>>,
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
    /// The calls of `send_message` that wait for the answer to their message (`messages/`): the answer goes to the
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
        engine.after_finish_resume();
        engine.drop_open_grants();
        engine.news_sync();
        engine.load_offers();
        engine.probe_agents();
        engine.start_schedules();
        // What Accounts shows is asked once now, so the first visit to it does not wait on the programs (`said.rs`).
        let warm = Arc::clone(&engine);
        let _ = std::thread::Builder::new()
            .name("accounts-warm".into())
            .spawn(move || {
                let _ = warm.accounts_view(false);
            });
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

    /// A task's row, typed (`rows.rs`): a column named wrong is an error where [`Engine::row`] would give null.
    fn task(&self, id: i64) -> R<rows::Task> {
        self.db(|c| {
            db::typed_one(
                c,
                "SELECT * FROM tasks WHERE id = ?1",
                params![id],
                rows::Task::from_row,
            )
        })?
        .ok_or_else(|| not_found("task", id))
    }

    /// A turn's row, typed as [`Engine::task`] is.
    fn turn(&self, id: i64) -> R<rows::Turn> {
        self.db(|c| {
            db::typed_one(
                c,
                "SELECT * FROM turns WHERE id = ?1",
                params![id],
                rows::Turn::from_row,
            )
        })?
        .ok_or_else(|| not_found("turn", id))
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
        hub.retain(|tx| tx.try_send((id, line.clone())).is_ok());
        drop(hub);
        // An ask answered or cancelled, an item that moved on: what the bell told of it is settled, and read.
        if task_id != 0 && matches!(kind, "state" | "answer") {
            self.read_settled_notices(task_id);
        }
        id
    }

    pub fn subscribe(&self) -> Receiver<(i64, String)> {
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
}

fn allow_response(request_id: &str, input: Value) -> Value {
    json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id,
        "response": {"behavior": "allow", "updatedInput": input}}})
}

fn deny_response(request_id: &str, message: &str) -> Value {
    json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id,
        "response": {"behavior": "deny", "message": message}}})
}

#[cfg(test)]
mod tests;
