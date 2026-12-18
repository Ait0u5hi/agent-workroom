//! What an agent offers before any task has run it: its models, thinking levels, modes and commands, so that the
//! reply box's menus are full from the start.
//!
//! When Workroom starts, each agent of its settings (every project's own, each one a task may choose, and the one for the
//! rest) is asked once, with no prompt: Claude Code answers its `initialize` control request, an ACP agent its `initialize` and
//! `session/new`. No model is called, so nothing is charged. The program is started without its sign-in, in a new
//! empty folder of the system's temporary folder, with an empty home folder, both removed afterwards; it ends when
//! Workroom does. It gets only the variables a turn gives it besides `PATH` and `HOME`: it sees no project and no
//! sign-in, so there is nothing it could spend or read. An ACP agent that wants a sign-in before it opens a
//! conversation (Antigravity and Copilot do) says only what `initialize` says, and its menus fill at its first turn.
//! Hermes Agent is asked only `initialize`: its `session/new` starts a background service of its own and looks for
//! models on the network, which this ask, outside the sandbox, is not for. A task's own report, from its turns, comes before this one.

use super::*;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::DirBuilderExt;
use std::process::Child;
use std::sync::mpsc;
use std::time::Instant;

/// How long one agent is given to answer.
const PROBE_TIME: Duration = Duration::from_secs(30);
/// Once an ACP agent has opened its conversation, its list of commands may follow in a moment.
const COMMANDS_TIME: Duration = Duration::from_millis(1500);
/// A line longer than this is not read.
const MAX_PROBE_LINE: usize = 4 << 20;
/// The number of the next scratch folder of this run: asks at once, and asks of later changes, never share one.
static PROBE_SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The places the program is started in, removed afterwards.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn kill(child: &mut Child) {
    // Its own process group: whatever it started ends with it.
    if let Ok(pid) = i32::try_from(child.id()) {
        if let Some(pid) = rustix::process::Pid::from_raw(pid) {
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Ask one agent what it offers. `scratch` is made new first and removed after.
pub(super) fn probe(
    agent: &AgentEntry,
    scratch: &Path,
    first_acp: &Value,
) -> Result<Value, String> {
    let _ = std::fs::remove_dir_all(scratch);
    // Made new, by this process, for its owner alone: a folder someone else made there is not used.
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(scratch)
        .map_err(|e| format!("could not make {}: {e}", scratch.display()))?;
    let room = Scratch(scratch.to_path_buf());
    let (home, work) = (room.0.join("home"), room.0.join("work"));
    for dir in [&home, &work] {
        std::fs::create_dir(dir).map_err(|e| format!("could not make {}: {e}", dir.display()))?;
    }
    let acp = agent.protocol() == Protocol::Acp;
    let mut cmd = Command::new(agent.run_program());
    if acp {
        cmd.args(&agent.args);
    } else {
        // Settings from nowhere but the (empty) user folder, and no MCP servers: as a turn starts it.
        cmd.args([
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--setting-sources",
            "user",
            "--strict-mcp-config",
        ]);
    }
    let mut path: Vec<PathBuf> = agent.tools.iter().map(|t| t.join("bin")).collect();
    path.extend(agent.tools.iter().cloned());
    path.extend(["/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    let path = std::env::join_paths(path).map_err(|e| e.to_string())?;
    cmd.env_clear()
        .env("PATH", path)
        .env("HOME", &home)
        .env("LANG", "C.UTF-8")
        .envs(agent.kind.env().iter().copied())
        .current_dir(&work)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0);
    if !acp {
        cmd.env("CLAUDE_CONFIG_DIR", home.join(".claude"));
    }
    if agent.hermes.is_some() {
        // As in a turn: its own folder, and a folder for its install's state, so it repairs and builds nothing.
        let state = room.0.join("state");
        std::fs::create_dir(&state)
            .map_err(|e| format!("could not make {}: {e}", state.display()))?;
        cmd.env("HERMES_HOME", home.join(".hermes"))
            .env("HERMES_INSTALL_STATE_DIR", state);
    }
    // SAFETY: the closure runs in the child between fork and exec and makes one system call (prctl), which is
    // async-signal-safe; it touches no memory of the parent's. The program ends when Workroom does.
    #[allow(unsafe_code)]
    unsafe {
        cmd.pre_exec(|| {
            rustix::process::set_parent_process_death_signal(Some(rustix::process::Signal::KILL))?;
            Ok(())
        });
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("{} could not be started: {e}", agent.program.display()))?;
    let mut stdin = child.stdin.take().ok_or("no input")?;
    let stdout = child.stdout.take().ok_or("no output")?;
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match (&mut reader)
                .take(MAX_PROBE_LINE as u64 + 1)
                .read_until(b'\n', &mut buf)
            {
                Ok(0) | Err(_) => break,
                Ok(_) if buf.len() > MAX_PROBE_LINE => break,
                Ok(_) => {
                    if tx.send(String::from_utf8_lossy(&buf).into_owned()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    let mut send = |v: &Value| writeln!(stdin, "{v}").and_then(|()| stdin.flush());
    let first = if acp {
        first_acp.clone()
    } else {
        json!({"type": "control_request", "request_id": "workroom-probe", "request": {"subtype": "initialize"}})
    };
    if let Err(e) = send(&first) {
        kill(&mut child);
        return Err(format!("it did not take its first message: {e}"));
    }
    let deadline = Instant::now() + PROBE_TIME;
    let mut report = json!({});
    let mut done_at: Option<Instant> = None;
    let outcome = loop {
        let until = done_at.map_or(deadline, |d| d.min(deadline));
        let Some(left) = until.checked_duration_since(Instant::now()) else {
            break if done_at.is_some() {
                Ok(())
            } else {
                Err("it did not answer in time".to_string())
            };
        };
        let line = match rx.recv_timeout(left) {
            Ok(line) => line,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break if done_at.is_some() || report.get("protocol").is_some() {
                    Ok(())
                } else {
                    Err("it ended without answering".to_string())
                };
            }
        };
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if !acp {
            if v["type"] == "control_response" && v["response"]["request_id"] == "workroom-probe" {
                if v["response"]["subtype"] != "success" {
                    break Err(format!(
                        "it refused: {}",
                        clip(
                            v["response"]["error"].as_str().unwrap_or("no reason given"),
                            300
                        )
                    ));
                }
                report = composer::claude_offer(&v["response"]["response"]);
                break Ok(());
            }
            continue;
        }
        // ACP: the answers to `initialize` (id 1) and `session/new` (id 2), and the updates that follow.
        if v["method"] == "session/update" {
            let u = &v["params"]["update"];
            match u["sessionUpdate"].as_str().unwrap_or("") {
                "available_commands_update" => {
                    report["commands"] = composer::commands_of(&u["availableCommands"], |c| {
                        c["input"]["hint"].clone()
                    });
                }
                "current_mode_update" => report["mode_now"] = u["currentModeId"].clone(),
                _ => {}
            }
            continue;
        }
        if v["method"].is_string() && v["id"].is_number() {
            // A request of the agent's: none is answered yes here.
            let _ = send(
                &json!({"jsonrpc": "2.0", "id": v["id"], "error": {"code": -32601, "message": "not now"}}),
            );
            continue;
        }
        match v["id"].as_i64() {
            Some(1) => {
                if v.get("error").is_some() {
                    break Err(format!(
                        "it refused to start: {}",
                        clip(&v["error"].to_string(), 300)
                    ));
                }
                let r = &v["result"];
                report["protocol"] = json!("acp");
                report["images"] = json!(r["agentCapabilities"]["promptCapabilities"]["image"]
                    .as_bool()
                    .unwrap_or(false));
                if !agent.kind.probe_opens_session() {
                    break Ok(());
                }
                let new = json!({"jsonrpc": "2.0", "id": 2, "method": "session/new",
                    "params": {"cwd": work.to_string_lossy(), "mcpServers": []}});
                if send(&new).is_err() {
                    break Ok(());
                }
            }
            Some(2) => {
                if v.get("error").is_some() {
                    // Most likely: no sign-in. What `initialize` said is kept; the rest comes at the first turn.
                    report["why"] = json!(clip(
                        v["error"]["message"].as_str().unwrap_or("refused"),
                        200
                    ));
                    break Ok(());
                }
                let offer = composer::acp_offer(&v["result"]);
                if let (Some(r), Some(o)) = (report.as_object_mut(), offer.as_object()) {
                    for (k, val) in o {
                        r.insert(k.clone(), val.clone());
                    }
                }
                done_at = Some(Instant::now() + COMMANDS_TIME);
            }
            _ => {}
        }
    };
    drop(stdin);
    kill(&mut child);
    drop(room);
    outcome.map(|()| report)
}

/// Scratch folders of an earlier Workroom that was ended while it asked: a folder of this user's, named for a
/// process that is gone.
fn drop_stale_scratch() {
    use std::os::unix::fs::MetadataExt;
    let me = rustix::process::getuid().as_raw();
    for entry in std::fs::read_dir(std::env::temp_dir())
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(pid) = name
            .strip_prefix("workroom-probe-")
            .and_then(|rest| rest.split('-').next())
            .and_then(|p| p.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if meta.is_dir()
            && meta.uid() == me
            && pid != std::process::id()
            && !Path::new(&format!("/proc/{pid}")).exists()
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The parts of a turn's report that say what the agent offers to every task of it, not only to the one that ran.
const OFFER_KEYS: [&str; 5] = ["protocol", "models", "efforts", "images", "commands"];

/// What an agent offers, after a turn's agent said `offer`: each part it said (present, and not null) replaces what was
/// known before, and every part it did not say is kept, since an ACP agent says them in pieces (its commands in an
/// update of their own). Once it says what only an open conversation says (its models, thinking levels or commands),
/// the reason Workroom's ask at start could not open one (no sign-in then) is stale, and is dropped.
fn merged_offer(old: Option<&Value>, offer: &Value) -> Value {
    let mut next = old
        .filter(|o| o.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));
    let said = |key: &str| offer.get(key).filter(|v| !v.is_null());
    for key in OFFER_KEYS {
        if let Some(v) = said(key) {
            next[key] = v.clone();
        }
    }
    if ["models", "efforts", "commands"]
        .iter()
        .any(|k| said(k).is_some())
    {
        if let Some(o) = next.as_object_mut() {
            o.remove("why");
        }
    }
    next
}

/// Which program an offer is of: the agent's id, its program as named (a program that updates itself keeps this name
/// while its real path changes), and the words it is started with, as JSON. An agent whose program or words change is
/// another key, so what the old program offered is never shown for the new one.
pub(super) type OfferKey = (String, String, String);

pub(super) fn offer_key(agent: &AgentEntry) -> OfferKey {
    (
        agent.id.clone(),
        agent.program_named.to_string_lossy().into_owned(),
        serde_json::to_string(&agent.args).unwrap_or_default(),
    )
}

/// What each agent offers, read once from the `agent_offers` table at start and written through to it, so that a
/// request for the page's state reads no task row and parses no JSON.
#[derive(Default)]
pub(crate) struct Offers {
    known: HashMap<OfferKey, Value>,
    /// The agents asked at this run of Workroom: one is asked once, not at every change of the settings.
    asked: HashSet<OfferKey>,
}

impl Engine {
    /// What the agent of this entry offers, as last said: at a start, or by a turn.
    pub(super) fn offer_of(&self, agent: &AgentEntry) -> Option<Value> {
        lock(&self.offers).known.get(&offer_key(agent)).cloned()
    }

    /// Keep what an agent offers, in memory and in the table. Under the lock, so two writers keep the newer.
    fn keep_offer(&self, offers: &mut Offers, key: OfferKey, report: Value) {
        let text = report.to_string();
        let _ = self.db(|c| {
            db::exec(
                c,
                "INSERT INTO agent_offers (agent, program, args, report, ts) VALUES (?1, ?2, ?3, ?4, ?5) \
                 ON CONFLICT (agent, program, args) DO UPDATE SET report = ?4, ts = ?5",
                params![key.0, key.1, key.2, text, now()],
            )
        });
        offers.known.insert(key, report);
    }

    /// Forget what the agent `id` offered, of every program: an account that became another program, or is gone.
    pub(super) fn forget_offers(&self, id: &str) {
        let mut offers = lock(&self.offers);
        offers.known.retain(|k, _| k.0 != id);
        offers.asked.retain(|k| k.0 != id);
        let _ = self.db(|c| db::exec(c, "DELETE FROM agent_offers WHERE agent = ?1", params![id]));
    }

    /// Read the table once, at start. An agent of the settings that has no row at all, of any program (a database
    /// from before the table), takes the agent-wide parts of the newest report of a task it ran, as the menus did.
    pub(super) fn load_offers(&self) {
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT agent, program, args, report FROM agent_offers",
                    [],
                )
            })
            .unwrap_or_default();
        let mut offers = lock(&self.offers);
        for r in rows {
            let text = |k: &str| r[k].as_str().unwrap_or("").to_string();
            if let Ok(v) = serde_json::from_str::<Value>(&text("report")) {
                offers
                    .known
                    .insert((text("agent"), text("program"), text("args")), v);
            }
        }
        let now = self.agents();
        for agent in std::iter::once(&now.every)
            .chain(now.projects.values())
            .chain(now.choices.values())
        {
            if offers.known.keys().any(|k| k.0 == agent.id) {
                continue;
            }
            let old = self
                .db(|c| {
                    db::one(
                        c,
                        "SELECT agent_report FROM tasks WHERE agent_report != '' \
                         AND json_extract(agent_report, '$.agent') = ?1 ORDER BY id DESC LIMIT 1",
                        params![agent.id],
                    )
                })
                .ok()
                .flatten()
                .and_then(|r| serde_json::from_str::<Value>(r["agent_report"].as_str()?).ok());
            if let Some(old) = old {
                let mut next = merged_offer(None, &old);
                next["agent"] = json!(agent.id);
                self.keep_offer(&mut offers, offer_key(agent), next);
            }
        }
    }

    /// What a turn's agent said it offers replaces what it said before, for the tasks that have not run: the parts it
    /// said, over the parts known before ([`merged_offer`]).
    pub(super) fn refresh_offer(&self, task_id: i64, offer: &Value) {
        let entry = self
            .agent_of_task(task_id)
            .unwrap_or_else(|_| self.agents().every.clone());
        let key = offer_key(&entry);
        let mut offers = lock(&self.offers);
        let mut next = merged_offer(offers.known.get(&key), offer);
        composer::pin_models(&mut next, &entry);
        next["agent"] = json!(entry.id);
        next["probed"] = json!(true);
        if offers.known.get(&key) != Some(&next) {
            self.keep_offer(&mut offers, key, next.clone());
            drop(offers);
            self.emit(
                0,
                0,
                "agent_offer",
                json!({"agent": entry.id, "report": next}),
            );
        }
    }

    /// Ask every agent of the settings what it offers, all at once, in the background. Each answer is kept,
    /// over what was known of the same program before, and the page is told.
    pub(crate) fn probe_agents(self: &Arc<Self>) {
        let now = self.agents();
        let mut agents: Vec<AgentEntry> = vec![];
        // The one for the rest, every project's own agent, and each agent a task may choose instead (`agent.kinds`):
        // each program once, and none asked already at this run.
        {
            let mut offers = lock(&self.offers);
            for a in std::iter::once(&now.every)
                .chain(now.projects.values())
                .chain(now.choices.values())
            {
                if offers.asked.insert(offer_key(a)) {
                    agents.push(a.clone());
                }
            }
        }
        if agents.is_empty() {
            return;
        }
        let me = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("workroom-probe".into())
            .spawn(move || {
                drop_stale_scratch();
                let first = me.acp_first();
                // All at once, each in a scratch folder of its own: the menus wait for the slowest agent, not for the
                // sum of them (#258). Each folder's name is new to this run, so two asks never share one.
                std::thread::scope(|scope| {
                    for agent in &agents {
                        let n = PROBE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        // Not under Workroom's home: nothing of a task or of the record is near it.
                        let scratch = std::env::temp_dir()
                            .join(format!("workroom-probe-{}-{n}", std::process::id()));
                        let (me, first) = (&me, &first);
                        let _ = std::thread::Builder::new()
                            .name("workroom-probe-one".into())
                            .spawn_scoped(scope, move || me.probe_one(agent, &scratch, first));
                    }
                });
            });
    }

    /// Ask one agent, and keep its answer over what was known of the same program.
    fn probe_one(&self, agent: &AgentEntry, scratch: &Path, first: &Value) {
        match probe(agent, scratch, first) {
            Ok(mut report) => {
                // Asked with no server, the program lists its own models: an account that fixes its model offers
                // that one.
                composer::pin_models(&mut report, agent);
                let key = offer_key(agent);
                let mut offers = lock(&self.offers);
                // What the program said now wins; what it could not say without a sign-in (its models, once a turn
                // said them) is kept.
                let mut next = offers
                    .known
                    .get(&key)
                    .filter(|o| o.is_object())
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if let (Some(n), Some(r)) = (next.as_object_mut(), report.as_object()) {
                    if !r.contains_key("why") {
                        n.remove("why");
                    }
                    for (k, v) in r {
                        n.insert(k.clone(), v.clone());
                    }
                }
                next["agent"] = json!(agent.id);
                next["probed"] = json!(true);
                self.keep_offer(&mut offers, key, next.clone());
                drop(offers);
                self.emit(
                    0,
                    0,
                    "agent_offer",
                    json!({"agent": agent.id, "report": next}),
                );
            }
            Err(why) => {
                eprintln!(
                    "workroom: could not ask the agent {} what it offers: {why}",
                    agent.id
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_of_an_offer_keeps_the_rest() {
        let had = json!({"protocol": "acp", "images": true, "agent": "a", "probed": true,
            "models": [{"value": "fast"}], "efforts": [{"value": "low"}], "commands": [{"name": "old"}]});
        // An update of the commands alone: the models and thinking levels stay.
        let next = merged_offer(Some(&had), &json!({"commands": [{"name": "new"}]}));
        assert_eq!(next["models"], json!([{"value": "fast"}]));
        assert_eq!(next["efforts"], json!([{"value": "low"}]));
        assert_eq!(next["commands"], json!([{"name": "new"}]));
        assert_eq!(next["images"], true);
        // A part said as null is not said.
        let next = merged_offer(Some(&had), &json!({"models": null, "protocol": "acp"}));
        assert_eq!(next["models"], json!([{"value": "fast"}]));
    }

    #[test]
    fn an_offer_takes_new_models_and_thinking_levels() {
        let had = json!({"protocol": "acp", "models": [{"value": "fast"}]});
        let next = merged_offer(
            Some(&had),
            &json!({"models": [{"value": "smart"}], "efforts": [{"value": "high"}], "model_now": "smart"}),
        );
        assert_eq!(next["models"], json!([{"value": "smart"}]));
        assert_eq!(next["efforts"], json!([{"value": "high"}]));
        // What one conversation is set to is the task's, not the agent's.
        assert!(next.get("model_now").is_none());
        // Nothing known before: what was said.
        let first = merged_offer(None, &json!({"protocol": "claude", "images": true}));
        assert_eq!(first, json!({"protocol": "claude", "images": true}));
    }

    #[test]
    fn why_the_ask_at_start_stopped_goes_once_a_conversation_opened() {
        let had = json!({"protocol": "acp", "images": true, "why": "Authentication required"});
        // What `initialize` says is said before a conversation opens: the reason stays.
        let next = merged_offer(Some(&had), &json!({"protocol": "acp", "images": true}));
        assert_eq!(next["why"], "Authentication required");
        let next = merged_offer(Some(&had), &json!({"models": [{"value": "fast"}]}));
        assert!(next.get("why").is_none(), "{next}");
        let next = merged_offer(Some(&had), &json!({"commands": []}));
        assert!(next.get("why").is_none(), "{next}");
    }
}
