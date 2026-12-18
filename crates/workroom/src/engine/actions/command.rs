//! The `run_command` action: a step's command run in a sandbox of its own, on the task's last commit.

use super::*;

impl Engine {
    /// Run the action's program behind a fence of its own and say how it ended: `Ok(true)` for 0, `Ok(false)` for
    /// anything else it ended with and for a run that took too long. A command that could not run at all, or that
    /// a person stopped, is neither: the task waits for the person.
    pub(super) fn act_run_command(
        &self,
        at: &At,
        value: &Value,
        chain: &mut Chain,
    ) -> Result<bool, String> {
        let task_id = at.task_id;
        let run: Vec<String> = value["run"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|w| w.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if run.is_empty() {
            return Err("run_command names no program".into());
        }
        let timeout = value["timeout"]
            .as_i64()
            .unwrap_or(crate::workflows::DEFAULT_TIMEOUT)
            .clamp(1, crate::workflows::MAX_TIMEOUT);
        let shown = run
            .iter()
            .map(|w| agent::accounts::shell_word(w))
            .collect::<Vec<_>>()
            .join(" ");
        let refused = |why: String| {
            self.flow_log(
                at,
                chain,
                "run_command",
                "not run",
                &why,
                json!({"run": run, "why": why}),
            );
            why
        };
        // A command of a workflow starts by itself, so it waits for the same word an agent waits for.
        self.require_consent().map_err(|r| refused(r.text))?;
        // The item's work is its branch: made now when no agent has worked on it yet.
        self.worktree_and_session(task_id, &at.actor)
            .map_err(|r| refused(r.text))?;
        let task = self.row("tasks", task_id).map_err(|r| refused(r.text))?;
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .map_err(|r| refused(r.text))?;
        let worktree = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        let head = worktree::head(&worktree).unwrap_or_default();
        // The project's tool folders and folders shown are there, as they are for its agent and its check.
        let agent = self.agent_for(project["path"].as_str().unwrap_or(""));
        let stop = Arc::new(AtomicBool::new(false));
        lock(&self.commands).insert(task_id, stop.clone());
        let step_id = at.step_id().to_string();
        // Written before the command starts: nothing is run again after a restart.
        self.flow_put(task_id, |f| {
            f["waiting"] = json!("");
            f["why"] = json!("");
            f["running"] =
                json!({"action": "run_command", "step": step_id, "run": run, "since": now()});
        });
        self.emit(
            task_id,
            0,
            "workflow",
            json!({"step": at.step_id(), "trigger": at.trigger, "action": "run_command", "result": "running",
                "text": format!("running {shown}"), "run": run, "head": head}),
        );
        let clock = std::time::Instant::now();
        let env = BTreeMap::from([
            ("WORKROOM_ITEM_ID".to_string(), task_id.to_string()),
            ("WORKROOM_STEP".to_string(), at.step_id().to_string()),
            ("WORKROOM_WORKFLOW".to_string(), at.workflow.clone()),
        ]);
        let ran =
            self.command_in_sandbox(task_id, &agent, &worktree, &head, &run, timeout, &stop, env);
        lock(&self.commands).remove(&task_id);
        self.flow_put(task_id, |f| f["running"] = Value::Null);
        let ms = clock.elapsed().as_millis() as i64;
        let output = tail(&redact(&ran.output), MAX_COMMAND_OUTPUT);
        let (result, exit_code, why): (&str, Option<i32>, String) = match &ran.end {
            FencedEnd::Ended(Outcome::Program(0)) | FencedEnd::Ended(Outcome::Unrecorded(0)) => {
                (COMMAND_OK, Some(0), String::new())
            }
            FencedEnd::Ended(Outcome::Program(code))
            | FencedEnd::Ended(Outcome::Unrecorded(code)) => {
                (COMMAND_FAILED, Some(*code), format!("it ended with {code}"))
            }
            FencedEnd::Ended(Outcome::Killed(signal)) => (
                COMMAND_FAILED,
                None,
                format!("it was ended by signal {signal}"),
            ),
            FencedEnd::TimedOut => (
                COMMAND_FAILED,
                None,
                format!("it ran longer than {timeout} seconds and was ended"),
            ),
            FencedEnd::Ended(Outcome::Fence(why)) => {
                ("not run", None, format!("the sandbox: {why}"))
            }
            FencedEnd::NotStarted(why) => ("not run", None, why.clone()),
            FencedEnd::Unread => (
                "not run",
                None,
                "the command's end could not be read".into(),
            ),
            FencedEnd::Stopped => ("stopped", None, "it was stopped by a person".into()),
        };
        // The command ran on the commit `head`. Its word is about that commit and no other.
        let head_after = worktree::head(&worktree).unwrap_or_default();
        let text = if why.is_empty() {
            format!("{shown}: {result}")
        } else {
            format!("{shown}: {result} ({why})")
        };
        self.flow_log(
            at,
            chain,
            "run_command",
            result,
            &text,
            json!({"run": run, "timeout": timeout, "head": head, "head_after": head_after, "exit_code": exit_code, "duration_ms": ms,
                "why": clip(&why, 600), "network": "none", "output_sha256": ledger::hex::sha256_hex(&output), "output": output}),
        );
        let told = format!(
            "The command `{shown}` ran on the item's last commit: {result}{}. The end of what it wrote:\n\n{}",
            if why.is_empty() { String::new() } else { format!(" ({why})") },
            tail(&output, MAX_COMMAND_OUTPUT_TOLD)
        );
        // Kept with the item too, for the agent of a later step that says `show: [command_output]`. The commands
        // a step runs one after another on the same commit (the tests, then a linter) are kept together: the
        // agent shown them is told each one's end, not only the last one's.
        let before = self.flow_kept(task_id, "command");
        let all = match before["told_all"].as_str().or(before["told"].as_str()) {
            Some(earlier)
                if before["step"] == at.step_id()
                    && before["head"] == head
                    && chain.command.is_some() =>
            {
                format!("{earlier}\n\n{told}")
            }
            _ => told.clone(),
        };
        self.flow_keep(
            task_id,
            "command",
            &json!({"step": at.step_id(), "head": head, "result": result, "told": told, "told_all": all, "ts": now(),
                "run": run, "exit_code": exit_code, "duration_ms": ms, "why": clip(&why, 600),
                "output": tail(&output, MAX_COMMAND_OUTPUT_TOLD)}),
        );
        chain.command = Some(match chain.command.take() {
            Some(earlier) => format!("{earlier}\n\n{told}"),
            None => told,
        });
        if matches!(result, COMMAND_OK | COMMAND_FAILED) {
            // `ok` and `failed` are followed only while the task's branch is still at the commit the command
            // ran on: now, and again when a later `use_outcome` of the list reads the word.
            still_at(&head, &head_after, "the command")
                .map_err(|why| format!("{why}, so its result ({result}) was not followed"))?;
            chain.about = Some((head.clone(), "the command"));
            chain.stale = None;
        }
        match result {
            COMMAND_OK => Ok(true),
            COMMAND_FAILED => Ok(false),
            "stopped" => Err(format!("the command {shown} was stopped by a person")),
            _ => Err(format!("the command {shown} could not be run: {why}")),
        }
    }

    /// The sandbox a workflow's command runs in, made for this one run: the files of the task's commit as its
    /// working folder, the project's tool folders read-only, no login folder, no sign-in and no way to the
    /// network (no relay socket is made, so the fence has none at all). The environment is the fence's own short
    /// list and what is named here; nothing of Workroom's own environment is passed.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn command_in_sandbox(
        &self,
        task_id: i64,
        agent: &AgentEntry,
        worktree: &Path,
        head: &str,
        run: &[String],
        timeout: i64,
        stop: &AtomicBool,
        env: BTreeMap<String, String>,
    ) -> Fenced {
        let failed = |why: String| Fenced {
            end: FencedEnd::NotStarted(why),
            output: String::new(),
        };
        // The command runs on the commit, not on the worktree, as the project's check does: what an agent or a
        // tool left in the worktree and did not commit never reaches it.
        let key = command_copy(task_id);
        let copy = match self.check_copy(&key, worktree, head) {
            Ok(copy) => copy,
            Err(e) => {
                return failed(format!(
                    "the item's commit could not be laid out for the command: {e}"
                ))
            }
        };
        let dir = self.home.join("commands").join(format!("t{task_id}"));
        // What a run that Workroom's end cut off left behind goes first.
        if let Ok(top) = fence::sys::open_dir_readable(&dir) {
            let _ = fence::remove::empty_dir(&top);
        }
        if let Err(e) = crate::fsutil::private_dir(&dir) {
            return failed(e);
        }
        let mut start = Start::new(Backend::Bwrap, "command", &dir, &self.cfg.fence_bin);
        if std::fs::symlink_metadata(entry::SYSTEM_LINKS).is_ok_and(|m| m.is_dir()) {
            start.ro_binds.push((
                entry::SYSTEM_LINKS.to_string(),
                entry::SYSTEM_LINKS.to_string(),
            ));
        }
        start.ro_binds.extend(agent.tool_binds());
        start.ro_binds.extend(agent.extra_ro.iter().cloned());
        start.env = env;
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
        let argv: Vec<OsString> = run.iter().map(OsString::from).collect();
        let end = match fence.hand_in(&copy) {
            Err(e) => failed(format!(
                "the item's commit could not be handed to the sandbox: {e}"
            )),
            Ok(_) => self.run_in_fence(
                &mut fence,
                &argv,
                Duration::from_secs(timeout as u64),
                MAX_COMMAND_OUTPUT,
                Some(stop),
            ),
        };
        fence.stop();
        // What the command built comes back to the task's copy for commands, for the next run, and to nothing
        // else. A copy that did not come back whole is not used again.
        if fence.take_back().is_err() {
            self.drop_check_copy(&key);
        }
        let _ = fence.discard();
        let _ = std::fs::remove_dir(&dir);
        end
    }

    /// Stop the command a task's workflow runs now. Returns whether there was one.
    pub(in crate::engine) fn stop_command(&self, task_id: i64) -> R<bool> {
        let Some(stop) = lock(&self.commands).get(&task_id).cloned() else {
            return Ok(false);
        };
        stop.store(true, Ordering::SeqCst);
        self.rec(
            "person",
            "workflow.stop",
            &subject(task_id),
            json!({"what": "run_command"}),
        )
        .map_err(|e| no(500, e))?;
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": "Stop asked by a person. The workflow's command is ended."}),
        );
        Ok(true)
    }
}
