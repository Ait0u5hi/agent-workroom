//! The Agents page: every agent program Workroom knows, whether it is on this machine, which version, whether it is
//! signed in, and how to install it or sign in.
//!
//! Nothing here opens a sign-in. Where a program has its own "am I signed in?" command (Claude Code's
//! `claude auth status`, Antigravity CLI's `agy login --status`), the program is asked, outside the sandbox, in an
//! empty folder, with no input, and only its yes or no (and, for Claude Code, how it is signed in and until when) is
//! kept: its account and the rest of what it prints are dropped. A program with no such command (Copilot CLI) is
//! described by whether its sign-in file is there, which is a look at the folder, not at the file. Signing in stays
//! the program's own: the page shows the command to run in a terminal on this machine.

use std::process::ExitStatus;

use super::org_files::{cannot_remove, inside, FileEntry};
use super::*;
use crate::agent_files;

/// How long a program is given to say its version or whether it is signed in.
const ASK_TIME: Duration = Duration::from_secs(15);
/// What a program printed and how it ended.
pub(super) struct Answer {
    pub(super) status: ExitStatus,
    pub(super) out: String,
}

/// Run a program with no input, in the system's temporary folder, and read what it prints (its output, or its errors
/// when it printed nothing else), waiting at most `wait`. `env` is set for this one run, on top of what Workroom itself
/// runs with: the variable that points the program at an account's own folder (`agent::accounts`).
pub(super) fn ask(
    program: &Path,
    args: &[&str],
    wait: Duration,
    env: &[(&str, String)],
) -> Result<Answer, String> {
    let p = crate::ask::ask(program, args, wait, env, Some(&std::env::temp_dir()))?;
    let out = if p.stdout.trim().is_empty() {
        p.stderr
    } else {
        p.stdout
    };
    Ok(Answer {
        status: p.status,
        out,
    })
}

fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .chars()
        .take(200)
        .collect()
}

/// The program's version, as the first line it prints for `--version`.
pub(super) fn version(program: &Path) -> Result<String, String> {
    let a = ask(program, &["--version"], ASK_TIME, &[])?;
    let line = first_line(&a.out);
    if a.status.success() {
        Ok(line)
    } else if line.is_empty() {
        Err(format!("--version ended with {}", a.status))
    } else {
        Err(line)
    }
}

/// Whether the program says it is signed in. Only what is named here is kept from its answer. `env` is an
/// account's own folder, by the program's variable for it, so the program answers for that login; empty asks about
/// the program's default login.
pub(super) fn sign_in_status(kind: AgentKind, program: &Path, env: &[(&str, String)]) -> Value {
    let Some(args) = kind.sign_in_status_args() else {
        return json!({"known": false});
    };
    let a = match ask(program, args, ASK_TIME, env) {
        Ok(a) => a,
        Err(why) => return json!({"known": false, "why": format!("it could not be asked: {why}")}),
    };
    match kind {
        AgentKind::Claude => {
            // Its JSON names the account too; only these three are kept.
            let v: Value = serde_json::from_str(a.out.trim()).unwrap_or(Value::Null);
            match v["loggedIn"].as_bool() {
                Some(yes) => json!({
                    "known": true,
                    "signed_in": yes,
                    "method": v["authMethod"].as_str().filter(|m| *m != "none"),
                    "until": v["loginExpiresAt"].clone(),
                }),
                None => json!({"known": true, "signed_in": a.status.success()}),
            }
        }
        _ => match a.status.code() {
            Some(0) => json!({"known": true, "signed_in": true}),
            Some(1) => json!({"known": true, "signed_in": false}),
            _ => json!({"known": false, "why": format!("it ended with {}", a.status)}),
        },
    }
}

/// A path under the person's home folder, written from there (`~/.copilot/config.json`).
pub(super) fn from_home(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

impl Engine {
    /// Every agent program Workroom knows, as the Agents page shows it. Each program is asked its version and, where
    /// it can say, whether it is signed in; the programs are asked at the same time.
    pub fn agents_view(&self) -> R<Value> {
        let projects =
            self.db(|c| db::rows(c, "SELECT id, name, path FROM projects ORDER BY id", []))?;
        let reports = self.reports_by_agent();
        // The agents as the settings file says now.
        let now = self.agents();
        let user_home = now.every.user_home.clone().or_else(crate::paths::user_home);
        let mut rows = Vec::new();
        std::thread::scope(|scope| {
            let mut asked = Vec::new();
            for kind in AgentKind::ALL {
                // The settings' own agents of this kind: the one every project gets, and each project's own.
                let mut used: Vec<&AgentEntry> = Vec::new();
                let default = now.every.kind == kind;
                if default {
                    used.push(&now.every);
                }
                let mut in_projects = Vec::new();
                for (dir, a) in &now.projects {
                    if a.kind == kind {
                        used.push(a);
                        if let Some(p) = projects.iter().find(|p| p["path"].as_str() == Some(dir)) {
                            in_projects.push(p["name"].clone());
                        }
                    }
                }
                // A program "any ACP agent" stands for is only known once the settings name one.
                if kind == AgentKind::Acp && used.is_empty() {
                    continue;
                }
                let program: Option<PathBuf> = used
                    .first()
                    .map(|a| a.program_named.clone())
                    .or_else(|| kind.program().and_then(entry::program_as_named));
                let login_file: Option<PathBuf> =
                    used.first().and_then(|a| a.login_file.clone()).or_else(|| {
                        kind.sign_in()
                            .zip(user_home.as_ref())
                            .map(|(f, h)| h.join(f))
                    });
                let home = user_home.clone();
                let report = reports.get(kind.word()).cloned().unwrap_or(Value::Null);
                // The settings give agents no sign-in of it (`agent.login_file = none`): what its program says of
                // this machine's sign-in is not what a task of it gets.
                let hidden = default && now.sign_in_none;
                asked.push(scope.spawn(move || {
                    let (version, sign_in) = match &program {
                        Some(p) if hidden => (
                            version(p),
                            json!({"known": true, "signed_in": false, "method": null,
                                "why": "the settings give agents no sign-in (agent.login_file is none)"}),
                        ),
                        Some(p) => (
                            version(p),
                            sign_in_status(kind, p, &[]),
                        ),
                        None => (Err("not found on PATH".to_string()), json!({"known": false})),
                    };
                    // Each model as the program names it, and the value a task sends for it.
                    let models: Vec<Value> = report["models"]
                        .as_array()
                        .map(|m| {
                            m.iter()
                                .filter_map(|x| {
                                    let value = x.get("value").or(x.get("name"))?.clone();
                                    Some(json!({"value": value, "name": x.get("name").unwrap_or(&value)}))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    json!({
                        "kind": kind.word(),
                        "name": kind.name(),
                        "program": program.as_ref().map(|p| p.display().to_string()),
                        "found": program.is_some(),
                        "version": version.as_ref().ok(),
                        "version_error": version.as_ref().err(),
                        "sign_in": sign_in,
                        "sign_in_file": login_file.as_ref().map(|f| from_home(f, home.as_deref())),
                        // Whether the file is there: a look at its folder; the file itself is not opened.
                        "sign_in_file_there": login_file.as_ref().map(|f| f.symlink_metadata().is_ok()),
                        "sign_in_command": kind.sign_in_command(),
                        "install": kind.install_steps(),
                        "docs": kind.docs_url(),
                        "account": kind.account(),
                        "network": kind.egress().iter().map(|(h, p)| format!("{h}:{p}")).collect::<Vec<_>>(),
                        "default": default,
                        "projects": in_projects,
                        "models": models,
                        "efforts": report["efforts"].as_array().map(|e| e.iter().filter_map(|x| x.get("value").cloned()).collect::<Vec<_>>()).unwrap_or_default(),
                    })
                }));
            }
            for a in asked {
                if let Ok(row) = a.join() {
                    rows.push(row);
                }
            }
        });
        Ok(json!({"agents": rows}))
    }
}

/// The thinking levels a program has said it offers, from what it reported when a task last started it: an ACP
/// agent's `thought_level` choices, and each Claude Code model's levels.
fn offered_efforts(report: &Value) -> Vec<String> {
    let word = |x: &Value| {
        x.as_str()
            .or_else(|| x["value"].as_str())
            .map(str::to_string)
    };
    let mut out: Vec<String> = report["efforts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(word)
        .collect();
    for m in report["models"].as_array().into_iter().flatten() {
        out.extend(
            m["efforts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(word),
        );
    }
    out.sort();
    out.dedup();
    out
}

/// One change to the folder of named agents at a time: two at once could each pick the same new file name.
pub(super) static SAVING_ORG_FILES: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The settings folder, and the folder of an organization's named agents in it. The organization must be one that
/// can be used: a folder whose `org.md` is wrong gets no agents added, and offers none.
fn places(org: &str) -> R<(PathBuf, PathBuf)> {
    let root = crate::orgs::root().ok_or_else(|| {
        no(
            409,
            "no place for named agents: set HOME or WORKROOM_CONFIG",
        )
    })?;
    super::orgs::usable(org)?;
    let dir = crate::orgs::agents_of(&root, org);
    Ok((root, dir))
}

/// The folder of an organization's named agents.
fn folder(org: &str) -> R<PathBuf> {
    places(org).map(|(_, dir)| dir)
}

/// A named agent a task is started as: its file in the task's organization, as it is now. One that is not there
/// (another organization's agent is not), or not usable, is refused.
pub(super) fn named_agent(org: &str, id: &str) -> R<agent_files::NamedAgent> {
    agent_files::load(&folder(org)?, id).map_err(|why| {
        no(
            400,
            if org == crate::orgs::DEFAULT {
                why
            } else {
                format!("{why} (in the organization {org:?})")
            },
        )
    })
}

fn named_id(id: &str) -> R<&str> {
    if agent_files::id_ok(id) {
        Ok(id)
    } else {
        Err(no(404, format!("there is no named agent {id:?}")))
    }
}

impl Engine {
    /// The named agents, from their files, each with what is wrong with it when it cannot be used; and what a new one
    /// may choose from.
    pub fn named_agents(&self, org: &str) -> R<Value> {
        let dir = folder(org)?;
        // An agent whose account is gone, or of another kind, is shown with that said and not used.
        // So is one that names a tool (an MCP server) the settings file does not have.
        let here = self.agents();
        let agents: Vec<Value> = agent_files::list(&dir)
            .into_iter()
            .map(|l| match l.agent.and_then(|a| a.check_here(&here).map(|()| a)) {
                Ok(a) => {
                    let mut v = a.json();
                    v["file"] = json!(l.file.display().to_string());
                    v["ok"] = json!(true);
                    v
                }
                Err(why) => json!({"id": l.id, "file": l.file.display().to_string(), "ok": false, "problem": why}),
            })
            .collect();
        Ok(json!({
            "org": org,
            "folder": dir.display().to_string(),
            "agents": agents,
            "kinds": AgentKind::ALL.iter().map(|k| json!({"kind": k.word(), "name": k.name()})).collect::<Vec<_>>(),
            // The words each choice may take, for the page's menus; a program that says which thinking levels it
            // offers adds its own (`efforts` of GET /api/agent-programs).
            "modes": agent_files::MODES,
            "messages": agent_files::MESSAGES,
            "efforts": agent_files::EFFORTS,
        }))
    }

    /// A named agent's thinking level, against what its program offers (`NamedAgent::check_effort`).
    fn check_effort(&self, a: &agent_files::NamedAgent, kept: Option<&str>) -> R<()> {
        let offered = offered_efforts(&self.reports_by_agent()[a.kind.as_str()]);
        a.check_effort(&offered, kept).map_err(|why| no(400, why))
    }

    /// A new named agent, in a file named after it. The record gets all of it; a file the record could not take is
    /// taken back.
    pub fn add_named_agent(&self, org: &str, body: &Value) -> R<Value> {
        // The lock first: the organization is not removed between the look at it and the write.
        let _one = lock(&SAVING_ORG_FILES);
        let (root, dir) = places(org)?;
        let stem = agent_files::id_from(body["name"].as_str().unwrap_or(""));
        let mut id = stem.clone();
        let mut n = 2;
        while dir.join(format!("{id}.md")).exists() {
            id = format!(
                "{}-{n}",
                stem.chars()
                    .take(36)
                    .collect::<String>()
                    .trim_end_matches('-')
            );
            n += 1;
        }
        let a = agent_files::NamedAgent::from_json(&id, body);
        a.check().map_err(|why| no(400, why))?;
        self.check_effort(&a, None)?;
        a.check_here(&self.agents()).map_err(|why| no(400, why))?;
        let file = agent_files::save(&dir, &a).map_err(|why| no(500, why))?;
        let mut detail = a.json();
        detail["file"] = json!(inside(&root, &file));
        detail["org"] = json!(org);
        self.record_written(
            &file,
            None,
            FileEntry {
                action: "named_agent.add",
                subject: "agents",
                detail,
            },
        )?;
        Ok(json!({"ok": true, "agent": a.json()}))
    }

    /// A named agent changed in place: its file is written again.
    pub fn change_named_agent(&self, org: &str, id: &str, body: &Value) -> R<Value> {
        let id = named_id(id)?;
        let _one = lock(&SAVING_ORG_FILES);
        let (root, dir) = places(org)?;
        let file = dir.join(format!("{id}.md"));
        let before = std::fs::read_to_string(&file)
            .map_err(|_| no(404, format!("there is no named agent {id:?}")))?;
        // What it may do with messages is a word: anything else would be read as none, which is `both`, and widen it.
        if body
            .get("messages")
            .is_some_and(|v| !v.is_null() && !v.is_string())
        {
            return Err(no(
                400,
                "messages is a word (both, send, receive or off), or left out to keep the agent's own",
            ));
        }
        let mut a = agent_files::NamedAgent::from_json(id, body);
        let mut kept_effort = None;
        // A page that does not know accounts sends none: the file's account stays, when the kind stays.
        // The same for its tools, whatever its kind: a page that does not know tools takes none away.
        if let Ok(was) = agent_files::NamedAgent::parse(id, &before) {
            if was.kind == a.kind {
                kept_effort = Some(was.effort.clone());
            }
            if body.get("account").is_none() && was.kind == a.kind {
                a.account = was.account;
            }
            if body.get("tools").is_none() {
                a.tools = was.tools;
            }
            // And what it may do with messages: a page that does not know the key, or sends it empty (null),
            // widens nothing.
            if body.get("messages").is_none_or(Value::is_null) {
                a.messages = was.messages;
            }
        }
        a.check().map_err(|why| no(400, why))?;
        self.check_effort(&a, kept_effort.as_deref())?;
        a.check_here(&self.agents()).map_err(|why| no(400, why))?;
        if before == a.render() {
            return Ok(json!({"ok": true, "agent": a.json(), "same": true}));
        }
        agent_files::save(&dir, &a).map_err(|why| no(500, why))?;
        let mut detail = a.json();
        detail["file"] = json!(inside(&root, &file));
        detail["org"] = json!(org);
        self.record_written(
            &file,
            Some(&before),
            FileEntry {
                action: "named_agent.change",
                subject: "agents",
                detail,
            },
        )?;
        Ok(json!({"ok": true, "agent": a.json()}))
    }

    /// A named agent taken away: its file is removed, and the record keeps what it said.
    pub fn remove_named_agent(&self, org: &str, id: &str) -> R<Value> {
        let id = named_id(id)?;
        let _one = lock(&SAVING_ORG_FILES);
        let (root, dir) = places(org)?;
        let file = dir.join(format!("{id}.md"));
        let before = std::fs::read_to_string(&file)
            .map_err(|_| no(404, format!("there is no named agent {id:?}")))?;
        let detail = json!({"id": id, "org": org, "file": inside(&root, &file), "text": before});
        self.remove_recorded(
            &[&file],
            FileEntry {
                action: "named_agent.remove",
                subject: "agents",
                detail,
            },
            cannot_remove,
        )?;
        Ok(json!({"ok": true}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(name: &str, body: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "workroom-agents-test-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("prog");
        crate::test_script::script(&path, body);
        path
    }

    #[test]
    fn claude_codes_answer_keeps_only_the_yes_the_method_and_the_end() {
        let p = script(
            "claude-in",
            r#"echo '{"loggedIn": true, "authMethod": "claude.ai", "email": "someone@example.com", "orgName": "Org", "loginExpiresAt": "2027-01-01T00:00:00Z"}'"#,
        );
        let v = sign_in_status(AgentKind::Claude, &p, &[]);
        assert_eq!(v["signed_in"], true);
        assert_eq!(v["method"], "claude.ai");
        assert_eq!(v["until"], "2027-01-01T00:00:00Z");
        let text = v.to_string();
        assert!(
            !text.contains("example.com") && !text.contains("Org"),
            "{text}"
        );
        let p = script(
            "claude-out",
            r#"echo '{"loggedIn": false, "authMethod": "none"}'; exit 1"#,
        );
        let v = sign_in_status(AgentKind::Claude, &p, &[]);
        assert_eq!(v["signed_in"], false);
        assert!(v["method"].is_null());
    }

    #[test]
    fn antigravity_is_read_from_its_exit_status_and_copilot_cannot_say() {
        let yes = script("agy-in", "exit 0");
        let no = script("agy-out", "echo not signed in; exit 1");
        let odd = script("agy-odd", "exit 7");
        assert_eq!(
            sign_in_status(AgentKind::Antigravity, &yes, &[])["signed_in"],
            true
        );
        assert_eq!(
            sign_in_status(AgentKind::Antigravity, &no, &[])["signed_in"],
            false
        );
        assert_eq!(
            sign_in_status(AgentKind::Antigravity, &odd, &[])["known"],
            false
        );
        assert_eq!(
            sign_in_status(AgentKind::Copilot, &yes, &[])["known"],
            false
        );
    }

    #[test]
    fn an_account_is_asked_with_its_own_folder_set_for_that_one_run() {
        // Signed in only where the account's folder is named, as a program with a second login answers.
        let p = script(
            "claude-account",
            r#"if [ "$CLAUDE_CONFIG_DIR" = /srv/person/.claude-work ]; then echo '{"loggedIn": true, "authMethod": "claude.ai"}'; else echo '{"loggedIn": false}'; exit 1; fi"#,
        );
        let work = [("CLAUDE_CONFIG_DIR", "/srv/person/.claude-work".to_string())];
        assert_eq!(
            sign_in_status(AgentKind::Claude, &p, &work)["signed_in"],
            true
        );
        assert_eq!(
            sign_in_status(AgentKind::Claude, &p, &[])["signed_in"],
            false
        );
        assert!(
            std::env::var_os("CLAUDE_CONFIG_DIR").is_none_or(|v| v != "/srv/person/.claude-work"),
            "the variable is the one run's, not Workroom's own"
        );
    }

    #[test]
    fn a_program_that_hangs_is_given_up_on() {
        let p = script("slow", "sleep 30");
        let started = std::time::Instant::now();
        assert!(ask(&p, &[], Duration::from_millis(300), &[]).is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn the_levels_a_program_offers_are_read_from_its_report() {
        let acp = json!({"efforts": [{"value": "minimal", "name": "Minimal"}, {"value": "high"}]});
        assert_eq!(offered_efforts(&acp), ["high", "minimal"]);
        let claude = json!({"models": [{"value": "opus", "efforts": ["low", "max"]}, {"value": "haiku", "efforts": null}]});
        assert_eq!(offered_efforts(&claude), ["low", "max"]);
        assert!(offered_efforts(&Value::Null).is_empty());
    }

    #[test]
    fn a_path_in_the_home_folder_is_written_from_there() {
        let home = Path::new("/srv/person");
        assert_eq!(
            from_home(Path::new("/srv/person/.copilot/config.json"), Some(home)),
            "~/.copilot/config.json"
        );
        assert_eq!(from_home(Path::new("/etc/x"), Some(home)), "/etc/x");
    }
}
