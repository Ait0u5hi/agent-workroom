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
    pub fn set_check_command(&self, project_id: i64, body: &Value) -> R<Value> {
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
        if project["check_command"].as_str() == Some(command.as_str()) {
            return Ok(project);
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
        self.start_check(task_id, "person")?;
        self.task_view(task_id)
    }

    /// After a turn of the author: check the work when it moved on since the last check.
    pub(super) fn check_after_turn(self: &Arc<Self>, task_id: i64) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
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
                "INSERT INTO checks (task_id, head, command, by, state, started_ts) VALUES (?1, ?2, ?3, ?4, 'running', ?5)",
                params![task_id, head, command, by, started],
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
        // The project's own tool folders, when it has them: the check runs what the agent ran with.
        let agent = self.agent_for(project["path"].as_str().unwrap_or(""));
        let end = self.check_in_sandbox(cid, task_id, agent, &worktree, &head, &command);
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

    fn check_in_sandbox(
        &self,
        cid: i64,
        task_id: i64,
        agent: &AgentEntry,
        worktree: &Path,
        head: &str,
        command: &str,
    ) -> CheckEnd {
        let failed = |why: String| CheckEnd {
            state: "error",
            exit_code: None,
            output: String::new(),
            why,
        };
        // The check runs on the commit, not on the worktree: see `check_copy`.
        let copy = match self.check_copy(task_id, worktree, head) {
            Ok(copy) => copy,
            Err(e) => {
                return failed(format!(
                    "the commit could not be laid out for the check: {e}"
                ))
            }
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
        let end = match fence.hand_in(&copy) {
            Err(e) => failed(format!(
                "the commit could not be handed to the sandbox: {e}"
            )),
            Ok(_) => self.run_fenced(&mut fence, command),
        };
        fence.stop();
        // What the check built comes back to the task's check copy, for the next check. A copy that did not come
        // back whole is not used again.
        if fence.take_back().is_err() {
            self.drop_check_copy(task_id);
        }
        let _ = fence.discard();
        let _ = std::fs::remove_dir(&dir);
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
    fn check_copy(&self, task_id: i64, worktree: &Path, head: &str) -> Result<PathBuf, String> {
        if head.is_empty() {
            return Err("the worktree has no commit".into());
        }
        let (copy, index) = self.check_copy_paths(task_id);
        make_private_dir(&copy)?;
        if worktree::check_copy(worktree, head, &copy, &index).is_ok() {
            return Ok(copy);
        }
        self.drop_check_copy(task_id);
        make_private_dir(&copy)?;
        worktree::check_copy(worktree, head, &copy, &index)?;
        Ok(copy)
    }

    fn check_copy_paths(&self, task_id: i64) -> (PathBuf, PathBuf) {
        let base = self.home.join("check-copies");
        (
            base.join(format!("t{task_id}")),
            base.join(format!("t{task_id}.index")),
        )
    }

    /// Remove a task's check copy and its index: when it is not to be used again, and when the task ends.
    pub(super) fn drop_check_copy(&self, task_id: i64) {
        let (copy, index) = self.check_copy_paths(task_id);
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
        format!(
            "\n\nWorkroom itself ran the project's check on this commit, in a sandbox of its own: `{}`. It {result}. The end of \
             its output:\n\n```\n{}\n```\n",
            c["command"].as_str().unwrap_or(""),
            tail(c["output"].as_str().unwrap_or(""), MAX_REVIEW_CHECK_OUTPUT)
        )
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
    fn the_end_of_a_long_output_is_kept_on_a_character() {
        assert_eq!(tail("short", 10), "short");
        let t = tail(&format!("{}é end", "x".repeat(50)), 5);
        assert!(
            t.ends_with(" end") && t.contains("bytes before this not shown"),
            "{t}"
        );
    }
}
