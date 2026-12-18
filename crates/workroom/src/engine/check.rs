//! A project's check: one command the person sets for a project (its tests, a linter, a spell check, a build:
//! anything that ends with 0 when the work is fine). Workroom runs it itself after each turn of the author that
//! committed work, and when the person asks; a project can have it run only when asked (`check_when`). It runs in a sandbox of its own, on the files of the task's commit (not
//! its worktree: see `check_copy`), with no network and no sign-in, and with the agent's tool folders, so its result is
//! Workroom's evidence and not the agent's word. Each result is tied to the commit it ran on.
//!
//! What this does not promise: that the check means anything. It is the person's command. Its copy has no git
//! metadata, as the agent's has none, so a command that runs git finds no repository. It may run for
//! `CHECK_TIMEOUT` at most. The result changes nothing by itself: nothing is merged or refused because of it.

use super::*;

/// The longest a check may run before Workroom ends it.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// How much of the end of a check's output is kept and shown.
const MAX_CHECK_OUTPUT: usize = 32 * 1024;
/// The longest command taken.
const MAX_COMMAND: usize = 2000;
/// The most folders a check carries in, and the longest path of one.
const MAX_CARRY: usize = 20;
const MAX_CARRY_PATH: usize = 200;
/// The most entries a new check copy is seeded with ([`Engine::seed_check_copy`]).
const MAX_SEED_ENTRIES: u64 = 1_000_000;

/// The name of a project's seed among the check copies.
fn seed_key(project: i64) -> String {
    format!("s{project}")
}

/// Give `rel` below `to` (a folder this program made, empty there) the entries of `rel` below `from` as second names:
/// folders made anew, files as hard links, links as links with the same text, nothing else. No link is followed on
/// the way to `rel` or inside it. Ends after `left` entries.
fn link_tree(from: &Path, to: &Path, rel: &str, left: &mut u64) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    let mut on_the_way = PathBuf::new();
    for part in Path::new(rel)
        .parent()
        .into_iter()
        .flat_map(Path::components)
    {
        on_the_way.push(part);
        if !std::fs::symlink_metadata(from.join(&on_the_way))?.is_dir() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "not a folder on the way",
            ));
        }
        let made = to.join(&on_the_way);
        match std::fs::symlink_metadata(&made) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    "not a folder on the way",
                ))
            }
            Err(_) => std::fs::create_dir(&made)?,
        }
    }
    fn walk(src: &Path, dst: &Path, left: &mut u64) -> std::io::Result<()> {
        *left = left
            .checked_sub(1)
            .ok_or_else(|| Error::other("too many entries"))?;
        let meta = std::fs::symlink_metadata(src)?;
        if meta.is_dir() {
            std::fs::create_dir(dst)?;
            for entry in std::fs::read_dir(src)? {
                let name = entry?.file_name();
                walk(&src.join(&name), &dst.join(&name), left)?;
            }
        } else if meta.is_file() {
            std::fs::hard_link(src, dst)?;
        } else if meta.is_symlink() {
            std::os::unix::fs::symlink(std::fs::read_link(src)?, dst)?;
        }
        Ok(())
    }
    walk(&from.join(rel), &to.join(rel), left)
}

/// When a project's check runs by itself: `turn`, after each turn of the author that moved the task's commit (the
/// default), or `asked`, only when the person asks for it (the task's Run the check). A check that takes long, or that
/// is only wanted before the work is handed on, is then run when it is wanted.
pub(super) const CHECK_WHEN: [&str; 2] = ["turn", "asked"];

/// A project's [`CHECK_WHEN`]: what its row says, `turn` when it says nothing.
pub(super) fn check_when(project: &Value) -> &str {
    match project["check_when"].as_str() {
        Some("asked") => "asked",
        _ => "turn",
    }
}

/// The folders a project's check carries in from the worktree, as the person wrote them (by commas or lines), each a
/// path below the project's top: no `..`, no `.git`, not absolute. Doubles go. Empty is none.
pub(super) fn carry_paths(text: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split([',', '\n']) {
        let p = raw.trim().trim_end_matches('/');
        if p.is_empty() {
            continue;
        }
        let parts: Vec<&str> = p.split('/').collect();
        if p.starts_with('/')
            || p.len() > MAX_CARRY_PATH
            || p.contains('\0')
            || parts
                .iter()
                .any(|c| c.is_empty() || *c == "." || *c == "..")
            || parts[0] == ".git"
        {
            return Err(format!(
                "{p}: a folder to carry in is a path below the project's top, such as node_modules or web/node_modules"
            ));
        }
        if !out.iter().any(|o| o == p) {
            out.push(p.to_string());
        }
    }
    if out.len() > MAX_CARRY {
        return Err(format!("a check carries in at most {MAX_CARRY} folders"));
    }
    Ok(out)
}

/// Said after a check that ended with 127: where the sandbox finds programs, and where to look for one it does not.
const NOT_THERE: &str =
    " in the check's sandbox, which shows the system's /usr and the folders of agent.tools; \
     `workroom doctor` names tools of this machine that agents are not shown";

/// Words that programs print when they wanted the network and found none, in small letters.
const NO_NETWORK: [&str; 10] = [
    "could not resolve host",
    "temporary failure in name resolution",
    "name or service not known",
    "network is unreachable",
    "enotfound",
    "eai_again",
    "getaddrinfo",
    "failed to connect to",
    "no matching package named",
    "attempting to make an http request, but --offline",
];

/// When a failed check's output says that it wanted the network: what that means here. A check has no network, so
/// what it downloads must be in its sandbox already.
pub(super) fn offline_hint(output: &str) -> Option<String> {
    let low = output.to_lowercase();
    NO_NETWORK.iter().any(|w| low.contains(w)).then(|| {
        "; its output says it wanted the network, which a check does not have: what it downloads must be in the \
         sandbox already (folders the check carries in, or a read-only package cache in agent.extra_ro; \
         `workroom doctor` names the caches of this machine that agents are not shown)"
            .to_string()
    })
}

/// The end of a text, cut on a character, with what was cut said in front.
pub(super) fn tail(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut at = text.len() - max;
    while !text.is_char_boundary(at) {
        at += 1;
    }
    format!("… ({at} bytes before this not shown)\n{}", &text[at..])
}

/// How a program run behind a fence ended, and the end of what it wrote.
pub(super) struct Fenced {
    pub end: FencedEnd,
    pub output: String,
}

pub(super) enum FencedEnd {
    /// It never ran: the sandbox refused it or could not be started.
    NotStarted(String),
    /// Its end could not be read.
    Unread,
    /// It ran longer than it may and was ended.
    TimedOut,
    /// It was ended because a stop was asked for.
    Stopped,
    Ended(Outcome),
}

struct CheckEnd {
    state: &'static str,
    exit_code: Option<i32>,
    output: String,
    why: String,
}

impl Engine {
    /// Set or clear a project's check command. An empty command means no check.
    pub fn set_check_command(self: &Arc<Self>, project_id: i64, body: &Value) -> R<Value> {
        let project = self.row("projects", project_id)?;
        let command = body["command"]
            .as_str()
            .ok_or_else(|| {
                no(
                    400,
                    "send {\"command\": \"...\"}; an empty command means no check",
                )
            })?
            .trim()
            .to_string();
        if command.len() > MAX_COMMAND || command.contains('\0') {
            return Err(no(
                400,
                format!("a check command is one shell command of at most {MAX_COMMAND} bytes"),
            ));
        }
        // The prepare step, when it is sent: one shell command like the check's.
        let prepare = match &body["prepare"] {
            Value::Null => None,
            Value::String(t) if t.trim().len() <= MAX_COMMAND && !t.contains('\0') => {
                Some(t.trim().to_string())
            }
            _ => {
                return Err(no(
                    400,
                    format!("a prepare step is one shell command of at most {MAX_COMMAND} bytes"),
                ))
            }
        };
        // The folders the check carries in, when they are sent: checked before anything is changed.
        let carry = match &body["carry"] {
            Value::Null => None,
            Value::String(t) => Some(carry_paths(t).map_err(|e| no(400, e))?.join(",")),
            Value::Array(list) => {
                let words: Vec<&str> = list.iter().map(|v| v.as_str().unwrap_or("/")).collect();
                Some(
                    carry_paths(&words.join(","))
                        .map_err(|e| no(400, e))?
                        .join(","),
                )
            }
            _ => {
                return Err(no(
                    400,
                    "carry is a list of folders, or one text with commas",
                ))
            }
        };
        // When it runs by itself, when it is sent: after each turn that moved the commit, or only when asked.
        let when = match &body["when"] {
            Value::Null => None,
            Value::String(w) if CHECK_WHEN.contains(&w.as_str()) => Some(w.clone()),
            _ => return Err(no(400, format!("when is one of {}", CHECK_WHEN.join(", ")))),
        };
        if let Some(when) = when.filter(|w| check_when(&project) != w.as_str()) {
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE projects SET check_when = ?1 WHERE id = ?2",
                    params![when, project_id],
                )
            })?;
            self.rec(
                "person",
                "project.check_when",
                &format!("project/{project_id}"),
                json!({"project": project_id, "when": when}),
            )
            .map_err(|e| {
                no(
                    500,
                    format!("the change could not be written to the record: {e}"),
                )
            })?;
            self.emit(0, 0, "state", json!({"project": project_id}));
        }
        if let Some(carry) = carry.filter(|c| project["check_carry"].as_str() != Some(c.as_str())) {
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE projects SET check_carry = ?1 WHERE id = ?2",
                    params![carry, project_id],
                )
            })?;
            self.rec(
                "person",
                "project.check_carry",
                &format!("project/{project_id}"),
                json!({"project": project_id, "carry": carry}),
            )
            .map_err(|e| {
                no(
                    500,
                    format!("the change could not be written to the record: {e}"),
                )
            })?;
            // What an earlier check carried in stays in a task's check copy as ignored files: start those afresh.
            let tasks = self.db(|c| {
                db::rows(
                    c,
                    "SELECT id FROM tasks WHERE project_id = ?1",
                    params![project_id],
                )
            })?;
            for t in tasks {
                let id = t["id"].as_i64().unwrap_or(0);
                self.drop_task_check_copy(id);
            }
            self.emit(0, 0, "state", json!({"project": project_id}));
        }
        if let Some(prepare) =
            prepare.filter(|p| project["check_prepare"].as_str() != Some(p.as_str()))
        {
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE projects SET check_prepare = ?1 WHERE id = ?2",
                    params![prepare, project_id],
                )
            })?;
            self.rec(
                "person",
                "project.check_prepare",
                &format!("project/{project_id}"),
                json!({"project": project_id, "prepare": prepare}),
            )
            .map_err(|e| {
                no(
                    500,
                    format!("the change could not be written to the record: {e}"),
                )
            })?;
            self.emit(0, 0, "state", json!({"project": project_id}));
        }
        if project["check_command"].as_str() == Some(command.as_str()) {
            return self.row("projects", project_id);
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE projects SET check_command = ?1 WHERE id = ?2",
                params![command, project_id],
            )
        })?;
        self.rec(
            "person",
            "project.check_command",
            &format!("project/{project_id}"),
            json!({"project": project_id, "command": command}),
        )
        .map_err(|e| {
            no(
                500,
                format!("the change could not be written to the record: {e}"),
            )
        })?;
        self.emit(0, 0, "state", json!({"project": project_id}));
        self.row("projects", project_id)
    }

    /// The person asks for the check now, on the task's branch as it is.
    pub fn run_check(self: &Arc<Self>, task_id: i64) -> R<Value> {
        self.not_for_a_chat(task_id, "check")?;
        self.start_check(task_id, "person")?;
        self.task_view(task_id)
    }

    /// After a turn of the author: check the work when it moved on since the last check.
    pub(super) fn check_after_turn(self: &Arc<Self>, task_id: i64) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        // A question to a finished task that changed nothing leaves it finished, with nothing new to check.
        if TaskState::is_closed(&task) {
            return;
        }
        // A project whose check runs only when the person asks for it.
        let asked_only = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .is_ok_and(|p| check_when(&p) == "asked");
        if asked_only {
            return;
        }
        let head =
            worktree::head(Path::new(task["worktree"].as_str().unwrap_or(""))).unwrap_or_default();
        let last = self.last_check(task_id);
        if head.is_empty() || last["head"].as_str() == Some(head.as_str()) {
            return;
        }
        let _ = self.start_check(task_id, "workroom");
    }

    /// Start a check in its own thread. A check asked for while one runs in the task runs when that one ends, as
    /// the check of whoever asked for it: the person's ask is not shown as Workroom's own after-turn check.
    fn start_check(self: &Arc<Self>, task_id: i64, by: &str) -> R<()> {
        let task = self.row("tasks", task_id)?;
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let command = project["check_command"].as_str().unwrap_or("").to_string();
        if command.is_empty() {
            return Err(no(
                409,
                "this project has no check command; set one beside the project",
            ));
        }
        let worktree = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        if !worktree.is_dir() {
            return Err(no(
                409,
                "this task has no worktree to check; start it first",
            ));
        }
        // The check runs with the task's agent's tool folders and folders shown. A task whose agent is no longer
        // offered gets no check: it is not run with another agent's instead.
        self.agent_of_task(task_id)?;
        {
            let mut checking = lock(&self.checking);
            if let Some(again) = checking.get_mut(&task_id) {
                // The person's ask outranks Workroom's: one check is run next either way.
                if again.as_deref() != Some("person") {
                    *again = Some(by.to_string());
                }
                return Ok(());
            }
            checking.insert(task_id, None);
        }
        let me = self.clone();
        let mut by = by.to_string();
        let started = std::thread::Builder::new()
            .name(format!("check-{task_id}"))
            .spawn(move || loop {
                me.check_once(task_id, &by);
                let mut checking = lock(&me.checking);
                if let Some(Some(next)) = checking.insert(task_id, None) {
                    by = next;
                    continue;
                }
                checking.remove(&task_id);
                break;
            });
        if let Err(e) = started {
            lock(&self.checking).remove(&task_id);
            return Err(no(500, format!("the check could not be started: {e}")));
        }
        Ok(())
    }

    /// Run the project's check once on the worktree as it is now, and keep, show and record the result.
    fn check_once(&self, task_id: i64, by: &str) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        let Ok(project) = self.row("projects", task["project_id"].as_i64().unwrap_or(0)) else {
            return;
        };
        let command = project["check_command"].as_str().unwrap_or("").to_string();
        let worktree = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        if command.is_empty() || !worktree.is_dir() {
            return;
        }
        let head = worktree::head(&worktree).unwrap_or_default();
        let started = now();
        let Ok(cid) = self.db(|c| {
            db::insert(
                c,
                "INSERT INTO checks (task_id, project_id, head, command, by, state, started_ts) VALUES (?1, ?2, ?3, ?4, ?5, 'running', ?6)",
                params![task_id, project["id"].as_i64().unwrap_or(0), head, command, by, started],
            )
        }) else {
            return;
        };
        self.emit(
            task_id,
            0,
            "check",
            json!({"check": cid, "state": "running", "command": command, "head": head, "by": by}),
        );
        let clock = std::time::Instant::now();
        // A task whose agent the settings do not offer gets no check: it is not run with the project's agent instead.
        // The check itself runs with the project's tool folders and folders shown, which are the task's agent's too.
        let end = match self.agent_of_task(task_id) {
            Ok(_) => self.check_commit(cid, &project, &worktree, &head, &format!("t{task_id}")),
            Err(refused) => CheckEnd {
                state: "error",
                exit_code: None,
                output: String::new(),
                why: refused.text,
            },
        };
        let ms = clock.elapsed().as_millis() as i64;
        let output = tail(&redact(&end.output), MAX_CHECK_OUTPUT);
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE checks SET state = ?1, exit_code = ?2, output = ?3, why = ?4, ended_ts = ?5, duration_ms = ?6 WHERE id = ?7",
                params![end.state, end.exit_code, output, end.why, now(), ms, cid],
            )
        });
        // Kept and recorded before the closing event, so whoever acts on the event finds both.
        self.note(
            task_id,
            "workroom",
            "check.run",
            json!({"check": cid, "by": by, "command": command, "head": head, "state": end.state, "exit_code": end.exit_code,
                   "duration_ms": ms, "why": clip(&end.why, 600), "output_sha256": ledger::hex::sha256_hex(&output)}),
        );
        self.emit(
            task_id,
            0,
            "check",
            json!({"check": cid, "state": end.state, "command": command, "head": head, "exit_code": end.exit_code,
                   "duration_ms": ms, "why": end.why, "output": tail(&output, 4000)}),
        );
    }

    /// Run the project's check on `head` of the task whose worktree is `repo`: lay the commit out
    /// in the check copy named `key`, carry in what the project names, and run the prepare step and the command in a
    /// sandbox. The project's own tool folders are there: the check runs what the agent ran with.
    fn check_commit(
        &self,
        cid: i64,
        project: &Value,
        repo: &Path,
        head: &str,
        key: &str,
    ) -> CheckEnd {
        let agent = self.agent_for(project["path"].as_str().unwrap_or(""));
        let carry = carry_paths(project["check_carry"].as_str().unwrap_or("")).unwrap_or_default();
        let prepare = project["check_prepare"].as_str().unwrap_or("");
        let command = project["check_command"].as_str().unwrap_or("");
        // The check runs on the commit, not on the worktree: see `check_copy`.
        match self.check_copy(key, repo, head) {
            Err(e) => CheckEnd {
                state: "error",
                exit_code: None,
                output: String::new(),
                why: format!("the commit could not be laid out for the check: {e}"),
            },
            Ok(copy) => {
                let carried = carry_in(repo, &copy, &carry);
                let mut end = self.check_in_sandbox(
                    cid,
                    key,
                    &agent,
                    &copy,
                    (repo, head),
                    (prepare, command),
                );
                if !carried.is_empty() {
                    end.output = format!("{}\n{}", carried.join("\n"), end.output);
                }
                end
            }
        }
    }

    fn check_in_sandbox(
        &self,
        cid: i64,
        key: &str,
        agent: &AgentEntry,
        copy: &Path,
        (repo, head): (&Path, &str),
        (prepare, command): (&str, &str),
    ) -> CheckEnd {
        let failed = |why: String| CheckEnd {
            state: "error",
            exit_code: None,
            output: String::new(),
            why,
        };
        let dir = self.home.join("checks").join(format!("c{cid}"));
        if let Err(e) = crate::fsutil::private_dir(&dir) {
            return failed(e);
        }
        let mut start = Start::new(Backend::Bwrap, "check", &dir, &self.cfg.fence_bin);
        if std::fs::symlink_metadata(entry::SYSTEM_LINKS).is_ok_and(|m| m.is_dir()) {
            start.ro_binds.push((
                entry::SYSTEM_LINKS.to_string(),
                entry::SYSTEM_LINKS.to_string(),
            ));
        }
        start.ro_binds.extend(agent.tool_binds());
        start.ro_binds.extend(agent.extra_ro.iter().cloned());
        // The repository, read-only (`worktree::view`), at the commit checked: its folder and the repository's objects
        // at their own paths. The work copy gets a `.git` file that names it, below.
        let view_dir = self.home.join("git-views").join(format!("c{cid}"));
        let objects = worktree::objects_of(repo).ok();
        if let Some(objects) = &objects {
            if crate::fsutil::private_dir(&view_dir).is_ok() {
                for p in [&view_dir, objects] {
                    let p = p.to_string_lossy().into_owned();
                    start.ro_binds.push((p.clone(), p));
                }
            }
        }
        if let Some(path) = agent.fenced_path() {
            start.env.insert("PATH".into(), path);
        }
        if std::env::var_os("XDG_RUNTIME_DIR").is_some()
            && Path::new(fence::bwrap::SYSTEMD_RUN).exists()
        {
            start.scope = Some(Scope {
                unit: None,
                memory_max: "4G".to_string(),
                tasks_max: 512,
                extra_props: Vec::new(),
            });
        }
        start.now = now();
        let mut fence = match Session::start(start) {
            Ok(f) => f,
            Err(e) => return failed(format!("the sandbox could not be made: {e}")),
        };
        let end = match fence.hand_in(copy) {
            Err(e) => failed(format!(
                "the commit could not be handed to the sandbox: {e}"
            )),
            Ok(_) => {
                if objects.is_some() && view_dir.is_dir() {
                    self.check_git_view(&view_dir, repo, fence.work_copy(), head);
                }
                self.prepare_and_run(&mut fence, prepare, command)
            }
        };
        fence.stop();
        // What the check built comes back to the task's check copy, for the next check. A copy that did not come
        // back whole is not used again.
        if fence.take_back().is_err() {
            self.drop_check_copy(key);
        }
        let _ = fence.discard();
        let _ = std::fs::remove_dir(&dir);
        let _ = std::fs::remove_dir_all(&view_dir);
        end
    }

    /// Lay out the view of `repo` at `head` for a check, and name it in a `.git` file at the top of the check's work
    /// copy, which the sandbox was just handed and nothing has run in yet. The file never comes back (`fence`'s copy
    /// leaves every `.git` out). A view that cannot be made leaves the check without git, as before.
    fn check_git_view(&self, view_dir: &Path, repo: &Path, work: &Path, head: &str) {
        let branch = worktree::branch_at(repo).unwrap_or_else(|| "workroom-check".into());
        if worktree::view(view_dir, repo, work, &branch, head).is_ok() {
            let _ = std::fs::write(
                work.join(".git"),
                format!("gitdir: {}\n", view_dir.display()),
            );
        }
    }

    /// The prepare step, when the project has one, then the check. A prepare step that does not end with 0 (an
    /// install or a build that failed) means the work was not checked: the check "could not run", which is not "failed".
    fn prepare_and_run(&self, fence: &mut Session, prepare: &str, command: &str) -> CheckEnd {
        if prepare.is_empty() {
            return self.run_fenced(fence, command);
        }
        let ready = self.run_fenced(fence, prepare);
        let said = format!("$ {prepare}\n{}", ready.output);
        if ready.state != "passed" {
            return CheckEnd {
                state: "error",
                exit_code: ready.exit_code,
                output: said,
                why: format!(
                    "the prepare step `{prepare}` did not end with 0 ({}), so the work was not checked",
                    ready.why
                ),
            };
        }
        let mut end = self.run_fenced(fence, command);
        end.output = format!(
            "{}\n$ {command}\n{}",
            tail(&said, MAX_CHECK_OUTPUT / 4),
            end.output
        );
        end
    }

    fn run_fenced(&self, fence: &mut Session, command: &str) -> CheckEnd {
        let argv: Vec<OsString> = ["/bin/sh", "-c", command]
            .iter()
            .map(OsString::from)
            .collect();
        let ran = self.run_in_fence(fence, &argv, CHECK_TIMEOUT, MAX_CHECK_OUTPUT, None);
        let output = ran.output;
        let outcome = match ran.end {
            FencedEnd::NotStarted(why) => {
                return CheckEnd {
                    state: "error",
                    exit_code: None,
                    output,
                    why,
                }
            }
            FencedEnd::Unread | FencedEnd::Stopped => {
                return CheckEnd {
                    state: "error",
                    exit_code: None,
                    output,
                    why: "the check's end could not be read".into(),
                }
            }
            FencedEnd::TimedOut => {
                return CheckEnd {
                    state: "failed",
                    exit_code: None,
                    output,
                    why: format!(
                        "it ran longer than {} minutes and was ended",
                        CHECK_TIMEOUT.as_secs() / 60
                    ),
                }
            }
            FencedEnd::Ended(outcome) => outcome,
        };
        match outcome {
            Outcome::Program(0) => CheckEnd {
                state: "passed",
                exit_code: Some(0),
                output,
                why: String::new(),
            },
            // The shell's words for a program it could not find or start: nothing was checked.
            Outcome::Program(code @ (126 | 127)) => CheckEnd {
                state: "error",
                exit_code: Some(code),
                output,
                why: format!(
                    "it ended with {code}: a program it names {}, so nothing was checked{}",
                    if code == 127 {
                        "is not there"
                    } else {
                        "could not be started"
                    },
                    if code == 127 { NOT_THERE } else { "" }
                ),
            },
            Outcome::Program(code) => CheckEnd {
                state: "failed",
                why: format!(
                    "it ended with {code}{}",
                    offline_hint(&output).unwrap_or_default()
                ),
                exit_code: Some(code),
                output,
            },
            Outcome::Fence(why) => CheckEnd {
                state: "error",
                exit_code: None,
                output,
                why: format!("the sandbox: {why}"),
            },
            Outcome::Killed(signal) => CheckEnd {
                state: "error",
                exit_code: None,
                output,
                why: format!("it was ended by signal {signal}"),
            },
            Outcome::Unrecorded(code) => CheckEnd {
                state: if code == 0 { "passed" } else { "failed" },
                exit_code: Some(code),
                output,
                why: if code == 0 {
                    String::new()
                } else {
                    format!("it ended with {code}")
                },
            },
        }
    }

    /// Run one program behind a fence that is there already, and wait for it: its words as they are, both of its
    /// outputs read together with the end of them kept (`keep` bytes), ended when it runs longer than `timeout` or
    /// when `stop` is set. The program leads a process group of its own, so ending it ends what it started. A
    /// project's check and a workflow's command both run through here.
    pub(super) fn run_in_fence(
        &self,
        fence: &mut Session,
        argv: &[OsString],
        timeout: Duration,
        keep: usize,
        stop: Option<&AtomicBool>,
    ) -> Fenced {
        let not_started = |why: String| Fenced {
            end: FencedEnd::NotStarted(why),
            output: String::new(),
        };
        let mut run = match fence.command(argv, now()) {
            Ok(run) => run,
            Err(e) => return not_started(format!("the sandbox refused to run it: {e}")),
        };
        run.command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Its own process group, so that ending it ends what it started, also while its sandbox is set up.
            .process_group(0);
        let mut child = match run.command.spawn() {
            Ok(c) => c,
            Err(e) => return not_started(format!("the sandbox program could not be started: {e}")),
        };
        let output = Arc::new(Mutex::new(String::new()));
        let readers: Vec<_> = [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn Read + Send>),
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn Read + Send>),
        ]
        .into_iter()
        .flatten()
        .map(|mut stream| {
            let output = output.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 8192];
                while let Ok(n) = stream.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let mut out = lock(&output);
                    out.push_str(&String::from_utf8_lossy(&buf[..n]));
                    if out.len() > 2 * keep {
                        let cut = tail(&out, keep);
                        *out = cut;
                    }
                }
            })
        })
        .collect();
        let waited = worktree::wait::wait_bounded(&mut child, timeout, stop, |child| {
            kill_group(child);
            if let Some(unit) = run.unit() {
                kill_unit(unit);
            }
        });
        if let Some(unit) = run.unit() {
            kill_unit(unit);
            forget_unit(unit);
        }
        for r in readers {
            let _ = r.join();
        }
        let output = std::mem::take(&mut *lock(&output));
        let end = match waited {
            Err(_) => FencedEnd::Unread,
            // A stop that a person asked for comes before the clock: it was their word that ended it.
            Ok(worktree::wait::Waited::Stopped) => FencedEnd::Stopped,
            Ok(worktree::wait::Waited::TimedOut) => FencedEnd::TimedOut,
            Ok(worktree::wait::Waited::Ended(status)) => {
                FencedEnd::Ended(fence.outcome(&run, status))
            }
        };
        Fenced { end, output }
    }

    /// The task's latest check, with whether it was on the commit the task is at now. Null when there was none.
    /// The task's check copy, made to hold exactly `head`'s files and the build output earlier checks of the task
    /// left (`worktree::check_copy`). So a check's result is about the commit it is recorded with: a file an agent or
    /// a tool left in the worktree and did not commit (an empty folder that breaks a build, say), or build output
    /// the agent made, never reaches it. A copy that cannot be brought to the commit is made again from nothing.
    /// `key` names the copy: `tN` for task N.
    pub(super) fn check_copy(
        &self,
        key: &str,
        worktree: &Path,
        head: &str,
    ) -> Result<PathBuf, String> {
        if head.is_empty() {
            return Err("the worktree has no commit".into());
        }
        let (copy, index) = self.check_copy_paths(key);
        let fresh = std::fs::symlink_metadata(&copy).is_err();
        crate::fsutil::private_dir(&copy)?;
        if fresh {
            self.seed_check_copy(key, worktree, &copy);
        }
        if worktree::check_copy(worktree, head, &copy, &index).is_ok() {
            return Ok(copy);
        }
        self.drop_check_copy(key);
        crate::fsutil::private_dir(&copy)?;
        worktree::check_copy(worktree, head, &copy, &index)?;
        Ok(copy)
    }

    /// Give a task's new check copy (`tN`, made empty just now) the build output of its project's seed: the check copy
    /// of the project's task that was merged last, kept at its merge (`sP`). Only what the seed's ignore rules leave
    /// out is taken (its build output), not what the project carries in from a worktree (installed packages are the
    /// task's own), each file as a second name of the seed's (a hard link: no byte is copied, and no disk is used).
    /// Nothing writes into a check copy's files where they are: a check's results come back as new files moved into
    /// place, and git and the carrying in remove a file before they write it, so a file changed in one copy is a new
    /// file there and the other copy keeps its own. Anything that goes wrong leaves the copy empty, as it was: the
    /// check then builds from nothing, as before.
    fn seed_check_copy(&self, key: &str, worktree: &Path, copy: &Path) {
        let Some(task_id) = key.strip_prefix('t').and_then(|n| n.parse::<i64>().ok()) else {
            return;
        };
        let Some(project) = self.row("tasks", task_id).ok().and_then(|t| {
            self.row("projects", t["project_id"].as_i64().unwrap_or(0))
                .ok()
        }) else {
            return;
        };
        let carry = carry_paths(project["check_carry"].as_str().unwrap_or("")).unwrap_or_default();
        let _held = lock(&self.seeding);
        let (seed, seed_index) =
            self.check_copy_paths(&seed_key(project["id"].as_i64().unwrap_or(0)));
        if !seed.is_dir() || !seed_index.is_file() {
            return;
        }
        let Ok(ignored) = worktree::ignored_in_copy(worktree, &seed, &seed_index) else {
            return;
        };
        let mut left = MAX_SEED_ENTRIES;
        for rel in ignored {
            let rel = rel.trim_end_matches('/');
            let carried = carry.iter().any(|c| {
                rel == c || rel.starts_with(&format!("{c}/")) || c.starts_with(&format!("{rel}/"))
            });
            if carried || rel.is_empty() {
                continue;
            }
            if link_tree(&seed, copy, rel, &mut left).is_err() {
                if let Ok(top) = fence::sys::open_dir_readable(copy) {
                    let _ = fence::remove::empty_dir(&top);
                }
                return;
            }
        }
    }

    /// At a task's merge: its check copy becomes its project's seed ([`Engine::seed_check_copy`]), in place of the
    /// one before, and its other copies go. A copy whose check runs now is not kept.
    pub(super) fn keep_as_seed(&self, task_id: i64) {
        let project = self.task(task_id).map(|t| t.project_id).unwrap_or(0);
        let (copy, index) = self.check_copy_paths(&format!("t{task_id}"));
        if project != 0
            && !lock(&self.checking).contains_key(&task_id)
            && copy.is_dir()
            && index.is_file()
        {
            let key = seed_key(project);
            let old = format!("{key}-old");
            let (seed, seed_index) = self.check_copy_paths(&key);
            let (old_seed, old_index) = self.check_copy_paths(&old);
            self.drop_check_copy(&old);
            {
                let _held = lock(&self.seeding);
                let _ = std::fs::rename(&seed, &old_seed);
                let _ = std::fs::rename(&seed_index, &old_index);
                if std::fs::rename(&copy, &seed).is_ok()
                    && std::fs::rename(&index, &seed_index).is_err()
                {
                    // A seed without its index cannot say what is build output: it is not used.
                    let _ = std::fs::rename(&seed, &copy);
                }
            }
            self.drop_check_copy(&old);
        }
        self.drop_task_copies(task_id);
    }

    fn check_copy_paths(&self, key: &str) -> (PathBuf, PathBuf) {
        let base = self.home.join("check-copies");
        (base.join(key), base.join(format!("{key}.index")))
    }

    /// Remove the copies a task's work was run on, when the task ends: its check's (`tN`), and its workflow's
    /// commands' (`actions::command_copy`). Every way a task ends (merged, discarded, finished again with nothing
    /// new) calls this; a check copy whose check is running right now is left alone so `hand_in` never loses files
    /// mid-copy.
    pub(super) fn drop_task_copies(&self, task_id: i64) {
        self.drop_task_check_copy(task_id);
        self.drop_check_copy(&super::actions::command_copy(task_id));
    }

    /// Remove a task's check copy unless a check is currently running for it. Holds `checking` across the check and
    /// removal so a new check cannot start reading the copy while it is being emptied.
    fn drop_task_check_copy(&self, task_id: i64) {
        let checking = lock(&self.checking);
        if !checking.contains_key(&task_id) {
            self.drop_check_copy(&format!("t{task_id}"));
        }
    }

    /// Remove a check copy and its index: when it is not to be used again, and when its task ends.
    pub(super) fn drop_check_copy(&self, key: &str) {
        let (copy, index) = self.check_copy_paths(key);
        if let Ok(top) = fence::sys::open_dir_readable(&copy) {
            let _ = fence::remove::empty_dir(&top);
        }
        let _ = std::fs::remove_dir(&copy);
        let _ = std::fs::remove_file(&index);
    }

    pub(super) fn last_check(&self, task_id: i64) -> Value {
        let row = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT * FROM checks WHERE task_id = ?1 ORDER BY id DESC LIMIT 1",
                    params![task_id],
                )
            })
            .ok()
            .flatten();
        let Some(mut row) = row else {
            return Value::Null;
        };
        let head = self
            .row("tasks", task_id)
            .ok()
            .and_then(|t| worktree::head(Path::new(t["worktree"].as_str().unwrap_or(""))).ok())
            .unwrap_or_default();
        row["current"] = json!(!head.is_empty() && row["head"].as_str() == Some(head.as_str()));
        row
    }

    /// Workroom once ran the check on a project's base branch too. What that left is removed at a start: its results
    /// (task 0) and its check copies (`pN`), which hold build output nothing reads again. The record keeps its
    /// `check.base` entries, as it keeps every entry.
    pub(super) fn drop_base_check_leftovers(&self) {
        let _ = self.db(|c| db::exec(c, "DELETE FROM checks WHERE task_id = 0", []));
        let Ok(copies) = std::fs::read_dir(self.home.join("check-copies")) else {
            return;
        };
        for entry in copies.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let number = name.strip_prefix('p').unwrap_or("");
            if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) {
                self.drop_check_copy(&name);
            }
            // A seed a merge was putting in its place when this program ended.
            if name.starts_with('s') && name.ends_with("-old") {
                self.drop_check_copy(&name);
            }
        }
    }

    /// A check that was running when this program last ended did not finish.
    pub(super) fn forget_running_checks(&self) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE checks SET state = 'error', why = 'Workroom ended while it ran' WHERE state = 'running'",
                [],
            )
        });
    }
}

/// The SHA-256 of a text, in hex: the record keeps the output's hash, not the output.
/// Is every folder on the way from `top` to `rel` a folder and not a link? One that is not there counts as
/// `missing_ok` says.
fn no_link_on_the_way(top: &Path, rel: &str, missing_ok: bool) -> bool {
    let mut at = top.to_path_buf();
    for part in rel.split('/') {
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return false,
            Err(_) => return missing_ok,
        }
    }
    true
}

/// Bring the folders the project names from the worktree into the check's copy, in place of what an earlier check
/// left there: only a folder the ignore rules leave out and git does not track (installed packages, say), since the
/// commit holds the rest. Its contents are the agent's, as they are in the worktree; the person chose to let them in.
/// No link is followed on the way to it, in the worktree or the copy. Returns a line for each, for the output.
fn carry_in(worktree: &Path, copy: &Path, carry: &[String]) -> Vec<String> {
    let mut said = Vec::new();
    for rel in carry {
        let (src, dst) = (worktree.join(rel), copy.join(rel));
        let not = |why: &str| format!("Workroom: {rel} not carried in: {why}");
        if !no_link_on_the_way(worktree, rel, false) {
            said.push(not("no such folder in the worktree"));
            continue;
        }
        if !worktree::ignored_untracked(worktree, rel) {
            said.push(not(
                "the ignore rules do not leave it out, so the commit's files are what count",
            ));
            continue;
        }
        if !no_link_on_the_way(copy, rel, true) {
            said.push(not("the commit has a link or a file on its way"));
            continue;
        }
        if std::fs::symlink_metadata(&dst).is_ok() {
            if let Ok(top) = fence::sys::open_dir_readable(&dst) {
                let _ = fence::remove::empty_dir(&top);
            }
            let _ = std::fs::remove_dir(&dst);
        }
        let made = dst
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .map_err(|e| e.to_string())
            .and_then(|_| {
                std::process::Command::new("/usr/bin/cp")
                    .args(["-a", "--no-target-directory", "--"])
                    .arg(&src)
                    .arg(&dst)
                    .output()
                    .map_err(|e| e.to_string())
            });
        said.push(match made {
            Ok(out) if out.status.success() => {
                format!("Workroom: carried in {rel} from the worktree")
            }
            Ok(out) => not(String::from_utf8_lossy(&out.stderr).trim()),
            Err(e) => not(&e),
        });
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_to_carry_in_stay_below_the_top() {
        assert_eq!(
            carry_paths(" node_modules/ ,web/vendor\n\nnode_modules").unwrap(),
            ["node_modules", "web/vendor"]
        );
        assert!(carry_paths("").unwrap().is_empty());
        for bad in [
            "/abs",
            "../up",
            "a/../b",
            "./x",
            ".git",
            ".git/hooks",
            "a//b",
        ] {
            assert!(carry_paths(bad).is_err(), "{bad}");
        }
        let many: Vec<String> = (0..=MAX_CARRY).map(|i| format!("d{i}")).collect();
        assert!(carry_paths(&many.join(",")).is_err());
    }

    #[test]
    fn the_end_of_a_long_output_is_kept_on_a_character() {
        assert_eq!(tail("short", 10), "short");
        let t = tail(&format!("{}é end", "x".repeat(50)), 5);
        assert!(
            t.ends_with(" end") && t.contains("bytes before this not shown"),
            "{t}"
        );
    }

    #[test]
    fn a_check_that_wanted_the_network_is_told_it_has_none() {
        for said in [
            "error: no matching package named `serde` found\nlocation searched: registry `crates-io`",
            "npm ERR! request to https://registry.npmjs.org/x failed, reason: getaddrinfo EAI_AGAIN",
            "fatal: unable to access 'https://example.invalid/': Could not resolve host: example.invalid",
        ] {
            let hint = offline_hint(said).expect(said);
            assert!(hint.contains("a check does not have"), "{hint}");
        }
        assert!(offline_hint("test result: FAILED. 1 passed; 2 failed").is_none());
    }

    #[test]
    fn a_seeded_tree_is_second_names_of_files_and_follows_no_link() {
        use std::os::unix::fs::MetadataExt;
        let base = std::env::temp_dir().join(format!("workroom-seed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (from, to) = (base.join("seed"), base.join("copy"));
        std::fs::create_dir_all(from.join("a/target/deps")).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(from.join("a/target/deps/lib.rlib"), "built").unwrap();
        std::os::unix::fs::symlink("deps/lib.rlib", from.join("a/target/latest")).unwrap();
        let mut left = 100;
        link_tree(&from, &to, "a/target", &mut left).unwrap();
        let (s, d) = (
            std::fs::metadata(from.join("a/target/deps/lib.rlib")).unwrap(),
            std::fs::metadata(to.join("a/target/deps/lib.rlib")).unwrap(),
        );
        assert_eq!((s.ino(), s.nlink()), (d.ino(), 2), "one file, two names");
        assert_eq!(
            std::fs::read_link(to.join("a/target/latest")).unwrap(),
            Path::new("deps/lib.rlib")
        );
        assert_eq!(left, 100 - 4);
        // A file replaced in the copy, as a check's results come back, leaves the seed's as it was.
        std::fs::write(base.join("new"), "rebuilt").unwrap();
        std::fs::rename(base.join("new"), to.join("a/target/deps/lib.rlib")).unwrap();
        assert_eq!(
            std::fs::read_to_string(from.join("a/target/deps/lib.rlib")).unwrap(),
            "built"
        );
        // A link on the way in the seed is not followed, and a limit ends the seeding.
        std::os::unix::fs::symlink(&from, from.join("b")).unwrap();
        assert!(link_tree(&from, &to, "b/a/target", &mut 100).is_err());
        assert!(!to.join("b").exists());
        std::fs::create_dir_all(base.join("other")).unwrap();
        assert!(link_tree(&from, &base.join("other"), "a", &mut 2).is_err());
        assert!(link_tree(&from, &base.join("other"), "a/target/deps", &mut 2).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }
}
