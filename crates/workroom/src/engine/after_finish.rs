//! After Finish: a command of the person's own, set on a project, that Workroom runs once a task of it is finished
//! (merged), such as a build and a restart of what the project runs (`make deploy`, `./scripts/release.sh`). Off for
//! every project until the person writes one.
//!
//! It is held to the rules for anything that runs outside the sandbox, as Push branch and Open draft PR are
//! (`publish.rs`):
//!
//! - **Set by the person only**, in the project's settings (`POST /api/projects/N/after-finish`), and written to the
//!   record (`project.after_finish`). An agent cannot reach the page's API, and no workflow action sets it.
//! - **Started by the person's Finish only**: nothing else runs it. Finish's confirm names it before anything is merged.
//! - **Run on this machine, outside the sandbox**, in the project folder, as the person: `/bin/sh -c COMMAND` with
//!   Workroom's own environment and `WORKROOM_TASK`, `WORKROOM_BRANCH`, `WORKROOM_BASE`, `WORKROOM_MERGE_COMMIT` and
//!   `WORKROOM_PROJECT`. What it runs is the merged work, which the person read before pressing Finish: a Makefile an
//!   agent changed is run as changed. That is what running `make` in the project folder after a merge does too.
//! - **Written to the record** when it starts (`task.after_finish_start`) and when it ends (`task.after_finish`), with
//!   how it ended and the end of what it printed; the task's conversation says both.
//!
//! It outlives Workroom: a command that restarts Workroom itself (a deploy of a new version) is not cut off by that
//! restart. Where systemd's user manager is there it runs as a unit of its own (`systemd-run --user`), else as a
//! process group of its own. It writes what it prints and how it ended into a folder of Workroom's
//! (`after-finish/tN-TIME/`), and the Workroom that is running when it ends (the new one, after a restart) reads that
//! and says it. It is ended after [`LIMIT`].

use super::*;

/// The longest command.
pub(super) const MAX_AFTER_FINISH: usize = 2000;
/// How long it may run before it is ended.
const LIMIT: Duration = Duration::from_secs(3600);
/// How much of what it printed the conversation and the record keep: the end of it.
const KEPT: usize = 4000;

/// The shell lines that run the command and leave how it ended where Workroom looks. Everything it uses comes in
/// variables, so nothing of the command is quoted into it.
const WRAPPER: &str = r#"run="$WORKROOM_AFTER_FINISH_RUN"
/usr/bin/timeout --kill-after=30 "$WORKROOM_AFTER_FINISH_LIMIT" /bin/sh -c "$WORKROOM_AFTER_FINISH" >"$run/log" 2>&1 </dev/null
echo $? >"$run/status.new" && mv "$run/status.new" "$run/status""#;

/// The variables of the person's environment a systemd unit is given: its manager's own may lack them.
const PASSED: [&str; 8] = [
    "PATH",
    "HOME",
    "USER",
    "LANG",
    "LC_ALL",
    "SSH_AUTH_SOCK",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
];

impl Engine {
    /// Set or clear a project's after-finish command. An empty command means none.
    pub fn set_after_finish(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if project["kind"].as_str() == Some(chats::CHATS) {
            return Err(no(409, "a quick chat is never finished"));
        }
        let command = body["command"]
            .as_str()
            .ok_or_else(|| {
                no(
                    400,
                    "send {\"command\": \"...\"}; an empty command means none",
                )
            })?
            .trim()
            .to_string();
        if command.len() > MAX_AFTER_FINISH || command.contains('\0') {
            return Err(no(
                400,
                format!(
                    "the command run after Finish is one shell command of at most {MAX_AFTER_FINISH} bytes"
                ),
            ));
        }
        if project["after_finish"].as_str() == Some(command.as_str()) {
            return Ok(project);
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE projects SET after_finish = ?1 WHERE id = ?2",
                params![command, project_id],
            )
        })?;
        self.rec(
            "person",
            "project.after_finish",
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

    /// Start the project's after-finish command for a task just merged, when the project has one. Says so in the task's
    /// conversation; how it ended is said when it ends.
    pub(super) fn after_finish_start(&self, task: &Value, project: &Value, merged: &str) {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let branch = task["branch"].as_str().unwrap_or("");
        let _ = self.after_finish_launch(task_id, branch, project, merged, false);
    }

    /// Run the project's after-finish command again for a task finished before, with the merge its last Finish made
    /// (from the record): for a run that failed, once the person fixed what made it fail. The project's command as it
    /// is now is the one run. Refused while a run of the task has not ended yet.
    pub fn after_finish_again(&self, task_id: i64) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        let project_id = task["project_id"].as_i64().unwrap_or(0);
        let project = self.row("projects", project_id)?;
        if project["after_finish"]
            .as_str()
            .unwrap_or("")
            .trim()
            .is_empty()
        {
            return Err(no(
                409,
                "This project has no command for after Finish now. Set one in the project's settings, then run it again.",
            ));
        }
        if let Some(run) = self.after_finish_running(task_id) {
            return Err(no(
                409,
                format!(
                    "The command for after Finish of this task is still running; it prints to {}. Run it again once it ended.",
                    run.join("log").display()
                ),
            ));
        }
        let entries = self.record_entries(Some(task_id), usize::MAX)?;
        let last = entries["entries"]
            .as_array()
            .and_then(|l| l.iter().rev().find(|e| e["action"] == "task.merge"))
            .cloned();
        let Some(merge) = last else {
            return Err(no(
                409,
                "This task was never finished, so there is no merge to run the command for after Finish on.",
            ));
        };
        let merged = merge["detail"]["merge_commit"].as_str().unwrap_or("");
        let branch = merge["detail"]["branch"].as_str().unwrap_or("");
        if merged.is_empty() {
            return Err(no(
                409,
                "The record of this task's Finish names no merge commit.",
            ));
        }
        let run = self
            .after_finish_launch(task_id, branch, &project, merged, true)
            .map_err(|why| no(500, why))?;
        Ok(json!({"ok": true, "run": run.to_string_lossy(), "merge_commit": merged}))
    }

    /// A run of this task's command that has not been said to have ended yet.
    fn after_finish_running(&self, task_id: i64) -> Option<PathBuf> {
        let prefix = format!("t{task_id}-");
        std::fs::read_dir(self.home.join("after-finish"))
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|run| {
                run.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&prefix))
                    && run.join("about.json").is_file()
                    && !run.join("told").exists()
            })
    }

    fn after_finish_launch(
        &self,
        task_id: i64,
        branch: &str,
        project: &Value,
        merged: &str,
        again: bool,
    ) -> Result<PathBuf, String> {
        let command = project["after_finish"].as_str().unwrap_or("").trim();
        if command.is_empty() || task_id == 0 {
            return Err("no command for after Finish".into());
        }
        let dir = PathBuf::from(project["path"].as_str().unwrap_or(""));
        let started = now();
        // A folder of its own for each run, also for two in the same second (a run again right after one that failed
        // at once): a second run in the first's folder would find its ending there and never say its own.
        let runs = self.home.join("after-finish");
        let run = (0..100)
            .map(|n| match n {
                0 => runs.join(format!("t{task_id}-{started}")),
                n => runs.join(format!("t{task_id}-{started}-{n}")),
            })
            .find(|p| !p.exists())
            .unwrap_or_else(|| runs.join(format!("t{task_id}-{started}-{}", std::process::id())));
        let began = crate::fsutil::private_dir(&run)
            .and_then(|()| {
                std::fs::write(
                    run.join("about.json"),
                    json!({"task": task_id, "command": command, "started": started}).to_string(),
                )
                .map_err(|e| format!("cannot write in {}: {e}", run.display()))
            })
            .and_then(|()| {
                let vars = [
                    ("WORKROOM_TASK", task_id.to_string()),
                    ("WORKROOM_BRANCH", branch.to_string()),
                    (
                        "WORKROOM_BASE",
                        project["base_branch"].as_str().unwrap_or("").to_string(),
                    ),
                    ("WORKROOM_MERGE_COMMIT", merged.to_string()),
                    ("WORKROOM_PROJECT", dir.to_string_lossy().into_owned()),
                    ("WORKROOM_AFTER_FINISH", command.to_string()),
                    (
                        "WORKROOM_AFTER_FINISH_RUN",
                        run.to_string_lossy().into_owned(),
                    ),
                    ("WORKROOM_AFTER_FINISH_LIMIT", LIMIT.as_secs().to_string()),
                ];
                launch(&dir, &run, &vars)
            });
        match began {
            Ok(how) => {
                self.note(
                    task_id,
                    "person",
                    "task.after_finish_start",
                    json!({"command": command, "dir": dir.to_string_lossy(), "run": run.to_string_lossy(), "how": how, "again": again, "merge_commit": merged}),
                );
                let first = if again {
                    format!(
                        "Running the project's command for after Finish again, on the merge {}",
                        &merged[..merged.len().min(10)]
                    )
                } else {
                    "Now running the project's command for after Finish".to_string()
                };
                self.emit(
                    task_id,
                    0,
                    "note",
                    json!({"text": format!("{first}, in the project folder, outside the sandbox: {command}. This conversation says how it ended; until then what it prints goes to {}.", run.join("log").display()), "after_finish": "started"}),
                );
                if let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) {
                    let watched = run.clone();
                    std::thread::spawn(move || me.after_finish_watch(watched));
                }
                Ok(run)
            }
            Err(why) => {
                self.note(
                    task_id,
                    "person",
                    "task.after_finish",
                    json!({"command": command, "dir": dir.to_string_lossy(), "result": "not started", "why": why}),
                );
                self.emit(
                    task_id,
                    0,
                    "note",
                    json!({"text": format!("The project's command for after Finish could not start: {why}"), "warn": true, "after_finish": "failed"}),
                );
                Err(why)
            }
        }
    }

    /// After a start of Workroom: watch every run that has not been said yet. One that ended while no Workroom ran
    /// (a command that restarted Workroom) is said now.
    pub(super) fn after_finish_resume(self: &Arc<Self>) {
        let Ok(list) = std::fs::read_dir(self.home.join("after-finish")) else {
            return;
        };
        for entry in list.flatten() {
            let run = entry.path();
            if run.is_dir() && !run.join("told").exists() && run.join("about.json").is_file() {
                let me = self.clone();
                std::thread::spawn(move || me.after_finish_watch(run));
            }
        }
    }

    /// Wait for a run to end, then say how it ended. A run that wrote no ending well past its time limit (the machine
    /// went down under it) is said as such.
    fn after_finish_watch(self: Arc<Self>, run: PathBuf) {
        let about: Value = std::fs::read_to_string(run.join("about.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let started = about["started"].as_i64().unwrap_or_else(now);
        let give_up = started + LIMIT.as_secs() as i64 + 120;
        loop {
            if run.join("status").is_file() || now() > give_up {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        self.after_finish_end(&run, &about);
    }

    fn after_finish_end(&self, run: &Path, about: &Value) {
        // Said once: the first to get here says it.
        if std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(run.join("told"))
            .is_err()
        {
            return;
        }
        let task_id = about["task"].as_i64().unwrap_or(0);
        let command = about["command"].as_str().unwrap_or("");
        let seconds = now() - about["started"].as_i64().unwrap_or_else(now);
        let code: Option<i32> = std::fs::read_to_string(run.join("status"))
            .ok()
            .and_then(|t| t.trim().parse().ok());
        let said = std::fs::read(run.join("log"))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let said = clip_ends(&redact(said.trim()), KEPT);
        let (result, text, warn) = match code {
            Some(0) => (
                "done",
                format!("The command for after Finish ended well (0), after {seconds} s: {command}"),
                false,
            ),
            Some(124) | Some(137) => (
                "failed",
                format!(
                    "The command for after Finish ran longer than {} minutes and was ended: {command}",
                    LIMIT.as_secs() / 60
                ),
                true,
            ),
            Some(n) => (
                "failed",
                format!("The command for after Finish ended with {n}, after {seconds} s: {command}"),
                true,
            ),
            None => (
                "unknown",
                format!("The command for after Finish wrote no ending (it was stopped, or the machine went down while it ran): {command}"),
                true,
            ),
        };
        self.note(
            task_id,
            "person",
            "task.after_finish",
            json!({"command": command, "run": run.to_string_lossy(), "result": result, "exit_code": code, "seconds": seconds, "output": said}),
        );
        let text = if said.is_empty() {
            text
        } else {
            format!("{text}\nWhat it printed last:\n{said}")
        };
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": text, "warn": warn, "after_finish": result}),
        );
    }
}

/// Start the wrapper outside Workroom's own process tree, and say how: as a systemd unit of its own where the user
/// manager is there, else as a process group of its own.
fn launch(dir: &Path, run: &Path, vars: &[(&str, String)]) -> Result<String, String> {
    use std::os::unix::process::CommandExt;
    if !dir.is_dir() {
        return Err(format!("the project folder {} is not there", dir.display()));
    }
    let systemd_run = Path::new(fence::bwrap::SYSTEMD_RUN);
    if systemd_run.exists() && std::env::var_os("XDG_RUNTIME_DIR").is_some() {
        // Named after its run's folder (t7-1797625976, t7-1797625976-1), which is the run's own.
        let unit = format!(
            "workroom-after-finish-{}",
            run.file_name().and_then(|n| n.to_str()).unwrap_or("run")
        );
        let mut c = Command::new(systemd_run);
        c.args(["--user", "--collect", "--quiet", "--no-ask-password"])
            .arg(format!("--unit={unit}"))
            .arg(format!("--working-directory={}", dir.display()));
        for name in PASSED {
            if let Ok(v) = std::env::var(name) {
                c.arg(format!("--setenv={name}={v}"));
            }
        }
        for (name, value) in vars {
            c.arg(format!("--setenv={name}={value}"));
        }
        c.args(["/bin/sh", "-c", WRAPPER])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        if let Ok(out) = c.output() {
            if out.status.success() {
                return Ok(format!("systemd unit {unit}.service"));
            }
            let _ = std::fs::write(
                run.join("systemd-run.txt"),
                String::from_utf8_lossy(&out.stderr).as_bytes(),
            );
        }
    }
    let mut child = Command::new("/bin/sh")
        .args(["-c", WRAPPER])
        .current_dir(dir)
        .envs(vars.iter().map(|(k, v)| (*k, v.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("/bin/sh could not start: {e}"))?;
    let pid = child.id();
    // Waited for here, so it leaves no zombie; how it ended is read from its folder, not from here.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(format!("process group {pid}"))
}
