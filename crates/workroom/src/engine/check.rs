//! A project's check: one command the person sets for a project (its tests, a linter, a spell check, a build:
//! anything that ends with 0 when the work is fine). Workroom runs it itself after each turn of the author that
//! committed work, and when the person asks. It runs in a sandbox of its own, on the files of the task's commit (not
//! its worktree: see `check_copy`), with no network and no sign-in, and with the agent's tool folders, so its result is
//! Workroom's evidence and not the agent's word. Each result is tied to the commit it ran on; a reviewer is told it.
//!
//! What this does not promise: that the check means anything. It is the person's command. Its copy has no git
//! metadata, as the agent's has none, so a command that runs git finds no repository. It may run for
//! `CHECK_TIMEOUT` at most. The result changes nothing by itself: nothing is merged or refused because of it.

use super::*;

/// The longest a check may run before Workroom ends it.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// How much of the end of a check's output is kept and shown.
const MAX_CHECK_OUTPUT: usize = 32 * 1024;
/// How much of it a reviewer is given.
const MAX_REVIEW_CHECK_OUTPUT: usize = 4 * 1024;
/// The longest command taken.
const MAX_COMMAND: usize = 2000;
/// The most folders a check carries in, and the longest path of one.
const MAX_CARRY: usize = 20;
const MAX_CARRY_PATH: usize = 200;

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

/// The end of a text, cut on a character, with what was cut said in front.
fn tail(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut at = text.len() - max;
    while !text.is_char_boundary(at) {
        at += 1;
    }
    format!("… ({at} bytes before this not shown)\n{}", &text[at..])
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
        let mut changed = false;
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
                if !lock(&self.checking).contains_key(&id) {
                    self.drop_check_copy(&format!("t{id}"));
                }
            }
            if !lock(&self.checking).contains_key(&-project_id) {
                self.drop_check_copy(&format!("p{project_id}"));
            }
            changed = true;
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
            changed = true;
        }
        if project["check_command"].as_str() == Some(command.as_str()) {
            if changed {
                self.check_base_again(project_id);
            }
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
        self.check_base_again(project_id);
        self.row("projects", project_id)
    }

    /// The person asks for the check on the project's base branch now, at its tip.
    pub fn run_base_check(self: &Arc<Self>, project_id: i64) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if project["check_command"].as_str().unwrap_or("").is_empty() {
            return Err(no(
                409,
                "this project has no check command; set one beside the project",
            ));
        }
        self.start_base_check(project_id, "person")?;
        self.row("projects", project_id)
    }

    /// Check the base branch's tip again after the check changed (when there is a command to run).
    fn check_base_again(self: &Arc<Self>, project_id: i64) {
        let has = self
            .row("projects", project_id)
            .is_ok_and(|p| !p["check_command"].as_str().unwrap_or("").is_empty());
        if has {
            let _ = self.start_base_check(project_id, "workroom");
        }
    }

    /// Check `sha` of the project's base branch, unless it has been checked with the project's command already: a task
    /// started or updated from it then says whether its base was already broken.
    pub(super) fn check_base_if_new(self: &Arc<Self>, project_id: i64, sha: &str) {
        let Ok(project) = self.row("projects", project_id) else {
            return;
        };
        let command = project["check_command"].as_str().unwrap_or("");
        if command.is_empty() || sha.is_empty() {
            return;
        }
        let seen = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT id FROM checks WHERE task_id = 0 AND project_id = ?1 AND head = ?2 AND command = ?3 AND state != 'running'",
                    params![project_id, sha, command],
                )
            })
            .ok()
            .flatten()
            .is_some();
        if !seen {
            let _ = self.start_base_check(project_id, "workroom");
        }
    }

    /// Like `start_check`, for the project's base branch. One at a time per project; the `checking` map keeps it
    /// under the project's id made negative.
    fn start_base_check(self: &Arc<Self>, project_id: i64, by: &str) -> R<()> {
        {
            let mut checking = lock(&self.checking);
            if let Some(again) = checking.get_mut(&-project_id) {
                *again = true;
                return Ok(());
            }
            checking.insert(-project_id, false);
        }
        let me = self.clone();
        let by = by.to_string();
        let started = std::thread::Builder::new()
            .name(format!("check-base-{project_id}"))
            .spawn(move || loop {
                me.base_check_once(project_id, &by);
                let mut checking = lock(&me.checking);
                if checking.get(&-project_id) == Some(&true) {
                    checking.insert(-project_id, false);
                    continue;
                }
                checking.remove(&-project_id);
                break;
            });
        if let Err(e) = started {
            lock(&self.checking).remove(&-project_id);
            return Err(no(500, format!("the check could not be started: {e}")));
        }
        Ok(())
    }

    /// Run the project's check once on the tip of its base branch, in the project's own copy, and keep and record it.
    fn base_check_once(&self, project_id: i64, by: &str) {
        let Ok(project) = self.row("projects", project_id) else {
            return;
        };
        let command = project["check_command"].as_str().unwrap_or("").to_string();
        let repo = PathBuf::from(project["path"].as_str().unwrap_or(""));
        let base = project["base_branch"].as_str().unwrap_or("").to_string();
        if command.is_empty() || !repo.is_dir() {
            return;
        }
        let head = worktree::head_of(&repo, &base).unwrap_or_default();
        let Ok(cid) = self.db(|c| {
            db::insert(
                c,
                "INSERT INTO checks (task_id, project_id, head, command, by, state, started_ts) VALUES (0, ?1, ?2, ?3, ?4, 'running', ?5)",
                params![project_id, head, command, by, now()],
            )
        }) else {
            return;
        };
        self.emit(0, 0, "state", json!({"project": project_id}));
        let clock = std::time::Instant::now();
        let end = self.check_commit(cid, &project, &repo, &head, &format!("p{project_id}"));
        let ms = clock.elapsed().as_millis() as i64;
        let output = tail(&redact(&end.output), MAX_CHECK_OUTPUT);
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE checks SET state = ?1, exit_code = ?2, output = ?3, why = ?4, ended_ts = ?5, duration_ms = ?6 WHERE id = ?7",
                params![end.state, end.exit_code, output, end.why, now(), ms, cid],
            )
        });
        let _ = self.rec(
            "workroom",
            "check.base",
            &format!("project/{project_id}"),
            json!({"check": cid, "by": by, "command": command, "branch": base, "head": head, "state": end.state,
                   "exit_code": end.exit_code, "duration_ms": ms, "why": clip(&end.why, 600), "output_sha256": ledger_sha(&output)}),
        );
        self.emit(0, 0, "state", json!({"project": project_id}));
    }

    /// The latest check of the project's base branch: at `sha` when one is given, else at any commit, with whether
    /// it is at the branch's tip now. Null when there was none.
    pub(super) fn base_check(&self, project_id: i64, sha: Option<&str>) -> Value {
        let row = self
            .db(|c| match sha {
                Some(sha) => db::one(
                    c,
                    "SELECT * FROM checks WHERE task_id = 0 AND project_id = ?1 AND head = ?2 ORDER BY id DESC LIMIT 1",
                    params![project_id, sha],
                ),
                None => db::one(
                    c,
                    "SELECT * FROM checks WHERE task_id = 0 AND project_id = ?1 ORDER BY id DESC LIMIT 1",
                    params![project_id],
                ),
            })
            .ok()
            .flatten();
        let Some(mut row) = row else {
            return Value::Null;
        };
        let tip = self
            .row("projects", project_id)
            .ok()
            .and_then(|p| {
                worktree::head_of(
                    Path::new(p["path"].as_str().unwrap_or("")),
                    p["base_branch"].as_str().unwrap_or(""),
                )
                .ok()
            })
            .unwrap_or_default();
        row["current"] = json!(!tip.is_empty() && row["head"].as_str() == Some(tip.as_str()));
        row["output"] = json!(tail(row["output"].as_str().unwrap_or(""), 4000));
        row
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
        if ["merged", "discarded"].contains(&task["state"].as_str().unwrap_or("")) {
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

    /// Start a check in its own thread. A check asked for while one runs in the task runs when that one ends.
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
                *again = true;
                return Ok(());
            }
            checking.insert(task_id, false);
        }
        let me = self.clone();
        let by = by.to_string();
        let started = std::thread::Builder::new()
            .name(format!("check-{task_id}"))
            .spawn(move || loop {
                me.check_once(task_id, &by);
                let mut checking = lock(&me.checking);
                if checking.get(&task_id) == Some(&true) {
                    checking.insert(task_id, false);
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
                   "duration_ms": ms, "why": clip(&end.why, 600), "output_sha256": ledger_sha(&output)}),
        );
        self.emit(
            task_id,
            0,
            "check",
            json!({"check": cid, "state": end.state, "command": command, "head": head, "exit_code": end.exit_code,
                   "duration_ms": ms, "why": end.why, "output": tail(&output, 4000)}),
        );
    }

    /// Run the project's check on `head` of the repository whose worktree (or folder) is `repo`: lay the commit out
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
                let mut end = self.check_in_sandbox(cid, key, &agent, &copy, prepare, command);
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
        prepare: &str,
        command: &str,
    ) -> CheckEnd {
        let failed = |why: String| CheckEnd {
            state: "error",
            exit_code: None,
            output: String::new(),
            why,
        };
        let dir = self.home.join("checks").join(format!("c{cid}"));
        if let Err(e) = make_private_dir(&dir) {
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
            Ok(_) => self.prepare_and_run(&mut fence, prepare, command),
        };
        fence.stop();
        // What the check built comes back to the task's check copy, for the next check. A copy that did not come
        // back whole is not used again.
        if fence.take_back().is_err() {
            self.drop_check_copy(key);
        }
        let _ = fence.discard();
        let _ = std::fs::remove_dir(&dir);
        end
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
        let mut run = match fence.command(&argv, now()) {
            Ok(run) => run,
            Err(e) => {
                return CheckEnd {
                    state: "error",
                    exit_code: None,
                    output: String::new(),
                    why: format!("the sandbox refused the check: {e}"),
                }
            }
        };
        run.command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Its own process group, so that ending it ends what it started, also while its sandbox is set up.
            .process_group(0);
        let mut child = match run.command.spawn() {
            Ok(c) => c,
            Err(e) => {
                return CheckEnd {
                    state: "error",
                    exit_code: None,
                    output: String::new(),
                    why: format!("the sandbox program could not be started: {e}"),
                }
            }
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
                    if out.len() > 2 * MAX_CHECK_OUTPUT {
                        let cut = tail(&out, MAX_CHECK_OUTPUT);
                        *out = cut;
                    }
                }
            })
        })
        .collect();
        let deadline = std::time::Instant::now() + CHECK_TIMEOUT;
        let mut timed_out = false;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) if std::time::Instant::now() >= deadline => {
                    timed_out = true;
                    if let Some(pid) = rustix::process::Pid::from_raw(child.id() as i32) {
                        let _ =
                            rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
                    }
                    let _ = child.kill();
                    if let Some(unit) = run.unit() {
                        kill_unit(unit);
                    }
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                Err(_) => break None,
            }
        };
        if let Some(unit) = run.unit() {
            kill_unit(unit);
            forget_unit(unit);
        }
        for r in readers {
            let _ = r.join();
        }
        let output = std::mem::take(&mut *lock(&output));
        let Some(status) = status else {
            return CheckEnd {
                state: "error",
                exit_code: None,
                output,
                why: "the check's end could not be read".into(),
            };
        };
        if timed_out {
            return CheckEnd {
                state: "failed",
                exit_code: None,
                output,
                why: format!(
                    "it ran longer than {} minutes and was ended",
                    CHECK_TIMEOUT.as_secs() / 60
                ),
            };
        }
        match fence.outcome(&run, status) {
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
                    "it ended with {code}: a program it names {}, so nothing was checked",
                    if code == 127 {
                        "is not there"
                    } else {
                        "could not be started"
                    }
                ),
            },
            Outcome::Program(code) => CheckEnd {
                state: "failed",
                exit_code: Some(code),
                output,
                why: format!("it ended with {code}"),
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

    /// The task's latest check, with whether it was on the commit the task is at now. Null when there was none.
    /// The task's check copy, made to hold exactly `head`'s files and the build output earlier checks of the task
    /// left (`worktree::check_copy`). So a check's result is about the commit it is recorded with: a file an agent or
    /// a tool left in the worktree and did not commit (an empty folder that breaks a build, say), or build output
    /// the agent made, never reaches it. A copy that cannot be brought to the commit is made again from nothing.
    /// `key` names the copy: `tN` for task N, `pN` for project N's base branch.
    fn check_copy(&self, key: &str, worktree: &Path, head: &str) -> Result<PathBuf, String> {
        if head.is_empty() {
            return Err("the worktree has no commit".into());
        }
        let (copy, index) = self.check_copy_paths(key);
        make_private_dir(&copy)?;
        if worktree::check_copy(worktree, head, &copy, &index).is_ok() {
            return Ok(copy);
        }
        self.drop_check_copy(key);
        make_private_dir(&copy)?;
        worktree::check_copy(worktree, head, &copy, &index)?;
        Ok(copy)
    }

    fn check_copy_paths(&self, key: &str) -> (PathBuf, PathBuf) {
        let base = self.home.join("check-copies");
        (base.join(key), base.join(format!("{key}.index")))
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

    /// What a reviewer is told about the project's check on the commit it reviews.
    pub(super) fn check_for_reviewer(&self, task_id: i64, head: &str) -> String {
        let c = self.last_check(task_id);
        if c.is_null() || c["head"].as_str() != Some(head) {
            return String::new();
        }
        if c["state"] == "running" {
            return format!(
                "\n\nWorkroom is running the project's check on this commit (`{}`) while you review; the person sees its result.\n",
                c["command"].as_str().unwrap_or("")
            );
        }
        let result = match c["state"].as_str().unwrap_or("") {
            "passed" => "passed (it ended with 0)".to_string(),
            "failed" => format!("failed: {}", c["why"].as_str().unwrap_or("")),
            _ => format!("could not run: {}", c["why"].as_str().unwrap_or("")),
        };
        let mut said = format!(
            "\n\nWorkroom itself ran the project's check on this commit, in a sandbox of its own: `{}`. It {result}. The end of \
             its output:\n\n```\n{}\n```\n",
            c["command"].as_str().unwrap_or(""),
            tail(c["output"].as_str().unwrap_or(""), MAX_REVIEW_CHECK_OUTPUT)
        );
        if c["state"] == "error" {
            said.push_str("The check could not run, so it says nothing about whether the work is right or wrong; judge the work by reading it.\n");
        }
        // Did the same check pass on the commit the task started from? A failure there is not this work's.
        let task = self.row("tasks", task_id).unwrap_or(Value::Null);
        let b = self.base_check(
            task["project_id"].as_i64().unwrap_or(0),
            task["base_sha"].as_str(),
        );
        if c["state"] != "passed" && b["command"] == c["command"] {
            let short =
                &b["head"].as_str().unwrap_or("")[..b["head"].as_str().unwrap_or("").len().min(10)];
            match b["state"].as_str().unwrap_or("") {
                "passed" => said.push_str(&format!("On the commit the task started from ({short}) the same check passed.\n")),
                "failed" | "error" => said.push_str(&format!(
                    "On the commit the task started from ({short}) the same check did not pass either, so its failure may not be this work's.\n"
                )),
                _ => {}
            }
        }
        said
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

fn ledger_sha(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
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
}
