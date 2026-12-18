//! The Agents page: every agent program Workroom knows, whether it is on this machine, which version, whether it is
//! signed in, and how to install it or sign in.
//!
//! Nothing here opens a sign-in. Where a program has its own "am I signed in?" command (Claude Code's
//! `claude auth status`, Antigravity CLI's `agy login --status`), the program is asked, outside the sandbox, in an
//! empty folder, with no input, and only its yes or no (and, for Claude Code, how it is signed in and until when) is
//! kept: its account and the rest of what it prints are dropped. Copilot CLI, which has no such command, is described
//! by the shape of its own state file, never by its token (`copilot_login.rs`). What each said is kept a short while
//! (`said.rs`), so the pages open at once. Signing in stays the program's own: the page shows the command to run in a
//! terminal on this machine.

use std::process::ExitStatus;

use super::org_files::{cannot_remove, inside, FileEntry};
use super::said;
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

/// Why a program could not say its version: a short reason in plain words, with the program's name, for the
/// headline; and what it printed, for whoever wants to look closer, folded away on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NotStarted {
    pub(super) headline: String,
    pub(super) output: String,
}

impl NotStarted {
    /// Not on this machine at all: said as before, with nothing printed.
    pub(super) fn not_found() -> NotStarted {
        NotStarted {
            headline: "not found on PATH".to_string(),
            output: String::new(),
        }
    }

    /// What it printed, with the person's home folder written as `~`.
    pub(super) fn output_from(&self, home: Option<&Path>) -> String {
        match home
            .map(|h| h.display().to_string())
            .filter(|h| h.len() > 1)
        {
            Some(h) => self.output.replace(&h, "~"),
            None => self.output.clone(),
        }
    }
}

/// Why a program that was started ended badly, in a few plain words, from how it ended and what it printed. The raw
/// lines name paths and the program's own words, which say little to a person who did not write it.
fn plain_reason(code: Option<i32>, printed: &str) -> String {
    let p = printed.to_lowercase();
    if p.contains("no such file or directory") || code == Some(127) {
        "a file it needs is missing".into()
    } else if p.contains("permission denied") || code == Some(126) {
        "it is not allowed to run a file it needs".into()
    } else if p.contains("modulenotfounderror") || p.contains("cannot find module") {
        "a part it needs is not installed".into()
    } else {
        match code {
            Some(c) => format!("it stopped with exit code {c}"),
            None => "it was stopped by a signal".into(),
        }
    }
}

/// The program's version, as the first line it prints for `--version`. When it cannot say it, `name` (the program's
/// name for a person, "Hermes Agent") heads a short reason, and what it printed is kept apart.
pub(super) fn version(program: &Path, name: &str) -> Result<String, NotStarted> {
    let failed = |why: String, output: String| NotStarted {
        headline: format!("{name} could not start: {why}"),
        output: output.trim().chars().take(4000).collect(),
    };
    let a = match ask(program, &["--version"], ASK_TIME, &[]) {
        Ok(a) => a,
        // It could not be started at all (a script whose interpreter is gone, say), or it did not answer in time.
        Err(e) => {
            let why = if e.contains("did not answer") {
                e.clone()
            } else {
                plain_reason(None, &e)
            };
            return Err(failed(why, e));
        }
    };
    let line = first_line(&a.out);
    if a.status.success() {
        Ok(line)
    } else {
        Err(failed(plain_reason(a.status.code(), &a.out), a.out))
    }
}

/// Whether the program says it is signed in. Only what is named here is kept from its answer. `env` is an
/// account's own folder, by the program's variable for it, so the program answers for that login; empty asks about
/// the program's default login. Copilot CLI, which has no such question, is judged from the shape of its own state
/// file, `login_file` (`copilot_login.rs`).
pub(super) fn sign_in_status(
    kind: AgentKind,
    program: &Path,
    env: &[(&str, String)],
    login_file: Option<&Path>,
) -> Value {
    if kind == AgentKind::Copilot {
        return match login_file {
            Some(f) => super::copilot_login::sign_in(f),
            None => {
                json!({"known": false, "why": "where Copilot CLI keeps its sign-in is not known"})
            }
        };
    }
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

/// What Workroom knows of a kind, for the pages, from `AgentKind` alone: the ways an account of it reaches its model
/// (`signin`, `key`, `server`), whether a second login of it can have a folder of its own (and the variable and usual
/// folder of that), whether it runs only on a model server of the person's own, and its program's usual name (none
/// for "any ACP agent", whose program must be given). `GET /api/agent-programs` and `GET /api/accounts` give it.
pub(super) fn kind_facts(kind: AgentKind) -> Value {
    json!({
        "kind": kind.word(),
        "name": kind.name(),
        "ways": kind.ways(),
        "movable_login": kind.movable_login(),
        "login_dir_variable": kind.login_dir_var(),
        "login_dir": kind.login_dir_file().map(|(dir, _)| format!("~/{dir}")),
        "needs_model_server": kind.needs_model_server(),
        "program": kind.program(),
    })
}

/// Every kind's facts ([`kind_facts`]), in [`AgentKind::ALL`]'s order.
pub(super) fn kinds_facts() -> Vec<Value> {
    AgentKind::ALL.into_iter().map(kind_facts).collect()
}

/// Why a login is said to be signed out when the settings give agents no sign-in of it, on Agents and Accounts.
pub(super) const NO_SIGN_IN_GIVEN: &str =
    "the settings give agents no sign-in (agent.login_file is none), so a task that runs as this login is not signed in";

/// How a program is asked about its sign-in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SignIn {
    /// Asked, with `env` naming an account's own folder, or nothing for the kind's own login.
    Ask,
    /// Not asked: the settings give agents no sign-in of this login ([`NO_SIGN_IN_GIVEN`]).
    NoneGiven,
    /// Not asked: an account on a model server of the person's own has no sign-in.
    NoneToAsk,
}

/// A program's version and what it says of its sign-in, as Agents and Accounts show them both.
/// Both are kept a short while ([`said`]): `fresh` asks the program again whatever was kept.
pub(super) fn probe(
    kind: AgentKind,
    program: Option<&Path>,
    env: &[(&str, String)],
    login_file: Option<&Path>,
    sign_in: SignIn,
    fresh: bool,
) -> (Result<String, NotStarted>, Value) {
    let Some(p) = program else {
        return (Err(NotStarted::not_found()), json!({"known": false}));
    };
    let status = match sign_in {
        SignIn::Ask => {
            // A new sign-in rewrites its file, whose time is in the key: it is asked again at once.
            let key = format!(
                "sign-in {} {} {:?} {:?} {}",
                kind.word(),
                p.display(),
                env,
                login_file,
                said::stamp(login_file)
            );
            said::now_or_kept(&key, said::SIGN_IN_AGE, fresh, || {
                sign_in_status(kind, p, env, login_file)
            })
        }
        SignIn::NoneGiven => {
            json!({"known": true, "signed_in": false, "method": null, "why": NO_SIGN_IN_GIVEN})
        }
        SignIn::NoneToAsk => json!({"known": false}),
    };
    (kept_version(p, kind.name(), fresh), status)
}

/// [`version`], kept a short while under the program's file's size and time: an update is a new key.
pub(super) fn kept_version(program: &Path, name: &str, fresh: bool) -> Result<String, NotStarted> {
    let key = format!(
        "version {} {}",
        program.display(),
        said::stamp(Some(program))
    );
    let v = said::now_or_kept(&key, said::VERSION_AGE, fresh, || {
        match version(program, name) {
            Ok(line) => json!({"ok": line}),
            Err(e) => json!({"headline": e.headline, "output": e.output}),
        }
    });
    match v["ok"].as_str() {
        Some(line) => Ok(line.to_string()),
        None => Err(NotStarted {
            headline: v["headline"].as_str().unwrap_or_default().to_string(),
            output: v["output"].as_str().unwrap_or_default().to_string(),
        }),
    }
}

/// The settings' agents: what every project runs, each project's own, then those a task may choose.
fn entries(now: &crate::settings::Agents) -> impl Iterator<Item = &AgentEntry> + Clone {
    std::iter::once(&now.every)
        .chain(now.projects.values())
        .chain(now.choices.values())
}

/// The program a task of a kind gets when nothing else names one: the settings' agent of the kind's own login,
/// else one of the kind that runs as an account without a program of its own (both run what `agent.program` names
/// for the kind), else the kind's program on PATH, else the program of any agent of the kind (an ACP agent has no
/// program of its own to look for).
pub(super) fn program_of(now: &crate::settings::Agents, kind: AgentKind) -> Option<PathBuf> {
    let own_program = |id: &str| {
        now.accounts
            .iter()
            .any(|a| a.id == id && a.program.is_some())
    };
    let all = entries(now).filter(|a| a.kind == kind);
    all.clone()
        .find(|a| a.id == kind.word())
        .or_else(|| all.clone().find(|a| !own_program(&a.id)))
        .map(|a| a.program_named.clone())
        .or_else(|| kind.program().and_then(entry::program_as_named))
        .or_else(|| all.clone().next().map(|a| a.program_named.clone()))
}

/// A kind's own login, as Agents and Accounts both list it.
pub(super) struct KindLogin {
    pub kind: AgentKind,
    /// The settings' agent that runs as this login, when one does.
    pub agent: Option<AgentEntry>,
    pub program: Option<PathBuf>,
    /// Its sign-in file: the one the settings give it, else the kind's own place in the home folder.
    pub login_file: Option<PathBuf>,
    pub sign_in: SignIn,
}

/// Every kind's own login, in [`AgentKind::ALL`]'s order. "Any ACP agent" is left out until the settings name an
/// agent of it: until then there is no program it stands for.
pub(super) fn kind_logins(now: &crate::settings::Agents, home: Option<&Path>) -> Vec<KindLogin> {
    AgentKind::ALL
        .into_iter()
        .filter(|k| *k != AgentKind::Acp || entries(now).any(|a| a.kind == *k))
        .map(|kind| {
            let agent = entries(now).find(|a| a.id == kind.word()).cloned();
            let login_file = agent
                .as_ref()
                .and_then(|a| a.login_file.clone())
                .or_else(|| kind.sign_in().zip(home).map(|(f, h)| h.join(f)));
            // Agents are given no sign-in of the login every project runs (`agent.login_file = none`): its program
            // may be signed in on this machine, but a task of it is not.
            let none_given = now.sign_in_none && now.every.id == kind.word();
            KindLogin {
                kind,
                program: program_of(now, kind),
                agent,
                login_file,
                sign_in: if none_given {
                    SignIn::NoneGiven
                } else {
                    SignIn::Ask
                },
            }
        })
        .collect()
}

impl Engine {
    /// Every agent program Workroom knows, as the Agents page shows it. Each program is asked its version and, where
    /// it can say, whether it is signed in; the programs are asked at the same time.
    pub fn agents_view(&self, fresh: bool) -> R<Value> {
        let projects =
            self.db(|c| db::rows(c, "SELECT id, name, path FROM projects ORDER BY id", []))?;
        let reports = self.reports_by_agent();
        // The agents as the settings file says now.
        let now = self.agents();
        let user_home = now.every.user_home.clone().or_else(crate::paths::user_home);
        let mut rows = Vec::new();
        std::thread::scope(|scope| {
            let mut asked = Vec::new();
            for login in kind_logins(&now, user_home.as_deref()) {
                let kind = login.kind;
                let default = now.every.kind == kind;
                // The projects whose own agent is of this kind.
                let in_projects: Vec<Value> = now
                    .projects
                    .iter()
                    .filter(|(_, a)| a.kind == kind)
                    .filter_map(|(dir, _)| {
                        projects.iter().find(|p| p["path"].as_str() == Some(dir))
                    })
                    .map(|p| p["name"].clone())
                    .collect();
                let home = user_home.clone();
                let report = reports.get(kind.word()).cloned().unwrap_or(Value::Null);
                asked.push(scope.spawn(move || {
                    let KindLogin { program, login_file, sign_in, .. } = login;
                    let (version, sign_in) =
                        probe(kind, program.as_deref(), &[], login_file.as_deref(), sign_in, fresh);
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
                        "version_error": version.as_ref().err().map(|e| e.headline.clone()),
                        // What it printed when it could not say its version, for whoever looks closer.
                        "version_output": version.as_ref().err().map(|e| e.output_from(home.as_deref())).filter(|o| !o.is_empty()),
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
        Ok(json!({"agents": rows, "kinds": kinds_facts()}))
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

/// The thinking levels a named agent's program offers: what its account's program reported (reports are kept by the
/// agent's id, an account's id for an account), with what the kind's own login reported. An account of `acp` runs
/// a program of its own, which only its own report names.
fn efforts_of(reports: &Value, a: &agent_files::NamedAgent) -> Vec<String> {
    let mut out = offered_efforts(&reports[a.kind.as_str()]);
    if !a.account.is_empty() {
        out.extend(offered_efforts(&reports[a.account.as_str()]));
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
        Err(not_found("named agent", id))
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
        let offered = efforts_of(&self.reports_by_agent(), a);
        a.check_effort(&offered, kept).map_err(|why| no(400, why))
    }

    /// A new named agent, in a file named after it. The record gets all of it; a file the record could not take is
    /// taken back.
    pub fn add_named_agent(&self, org: &str, body: &Value) -> R<Value> {
        // The lock first: the organization is not removed between the look at it and the write.
        let _one = lock(&SAVING_ORG_FILES);
        let (root, dir) = places(org)?;
        // The id is made from the name, never sent: two agents may have one name, so a taken id gets `-2`, `-3`
        // and so on (docs/agents.md). Everything else that is made with an id the request gives is refused with
        // 409 when the id is taken; the page sends no id for an agent, so this one is not.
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
        let before = std::fs::read_to_string(&file).map_err(|_| not_found("named agent", id))?;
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
        let before = std::fs::read_to_string(&file).map_err(|_| not_found("named agent", id))?;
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
    fn a_program_that_cannot_start_says_why_in_plain_words_and_keeps_what_it_printed_apart() {
        // As a Hermes install whose own Python is gone: its launcher script fails on the first line it runs.
        let home =
            std::env::temp_dir().join(format!("workroom-agents-test-{}-home", std::process::id()));
        let missing = home.join(".hermes/venv/bin/python");
        let p = script(
            "broken",
            &format!(
                "echo \"$0: line 4: {}: No such file or directory\" >&2; exit 127",
                missing.display()
            ),
        );
        let e = version(&p, "Hermes Agent").unwrap_err();
        assert_eq!(
            e.headline,
            "Hermes Agent could not start: a file it needs is missing"
        );
        assert!(
            e.output.contains("No such file or directory")
                && e.output.contains(&missing.display().to_string()),
            "{e:?}"
        );
        // Shown with the home folder written as ~, never a path of the machine in the headline.
        let shown = e.output_from(Some(&home));
        assert!(
            shown.contains("~/.hermes/venv/bin/python")
                && !shown.contains(&home.display().to_string()),
            "{shown}"
        );
        let p = script(
            "denied",
            "echo 'cannot open: Permission denied' >&2; exit 126",
        );
        assert_eq!(
            version(&p, "Hermes Agent").unwrap_err().headline,
            "Hermes Agent could not start: it is not allowed to run a file it needs"
        );
        let p = script("other", "echo 'something odd' >&2; exit 3");
        assert_eq!(
            version(&p, "Copilot CLI").unwrap_err().headline,
            "Copilot CLI could not start: it stopped with exit code 3"
        );
        // A program whose interpreter is gone is not started at all.
        let gone = script("nointerp", "true").with_file_name("gone");
        // Written by a child, as `script` writes, so no thread of these tests holds it open for writing.
        let made = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                "printf '#!/nonexistent/interpreter\\n' > \"$1\" && chmod 755 \"$1\"",
                "sh",
            ])
            .arg(&gone)
            .status()
            .unwrap();
        assert!(made.success());
        assert_eq!(
            version(&gone, "Hermes Agent").unwrap_err().headline,
            "Hermes Agent could not start: a file it needs is missing"
        );
        assert_eq!(
            version(&script("fine", "echo 1.2.3"), "X"),
            Ok("1.2.3".to_string())
        );
    }

    #[test]
    fn claude_codes_answer_keeps_only_the_yes_the_method_and_the_end() {
        let p = script(
            "claude-in",
            r#"echo '{"loggedIn": true, "authMethod": "claude.ai", "email": "someone@example.com", "orgName": "Org", "loginExpiresAt": "2027-01-01T00:00:00Z"}'"#,
        );
        let v = sign_in_status(AgentKind::Claude, &p, &[], None);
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
        let v = sign_in_status(AgentKind::Claude, &p, &[], None);
        assert_eq!(v["signed_in"], false);
        assert!(v["method"].is_null());
    }

    #[test]
    fn antigravity_is_read_from_its_exit_status_and_copilot_from_its_state_file() {
        let yes = script("agy-in", "exit 0");
        let no = script("agy-out", "echo not signed in; exit 1");
        let odd = script("agy-odd", "exit 7");
        assert_eq!(
            sign_in_status(AgentKind::Antigravity, &yes, &[], None)["signed_in"],
            true
        );
        assert_eq!(
            sign_in_status(AgentKind::Antigravity, &no, &[], None)["signed_in"],
            false
        );
        assert_eq!(
            sign_in_status(AgentKind::Antigravity, &odd, &[], None)["known"],
            false
        );
        assert_eq!(
            sign_in_status(AgentKind::Copilot, &yes, &[], None)["known"],
            false
        );
        // Copilot CLI is not asked: its state file says it, as `copilot login` leaves it on a machine with no keyring.
        let dir = testdir::TestDir::new("workroom-agents-copilot", "state");
        let state = dir.join("config.json");
        std::fs::write(
            &state,
            "// managed\n{\"lastLoggedInUser\": {\"host\": \"https://github.com\", \"login\": \"x\"},\n \
             \"authTokens\": {\"https://github.com:x\": {\"token\": \"t\"}}}",
        )
        .unwrap();
        let never = script("copilot-never", "echo asked >&2; exit 9");
        let v = sign_in_status(AgentKind::Copilot, &never, &[], Some(&state));
        assert_eq!(
            (v["known"].clone(), v["signed_in"].clone()),
            (json!(true), json!(true)),
            "{v}"
        );
        std::fs::remove_file(&state).unwrap();
        assert_eq!(
            sign_in_status(AgentKind::Copilot, &never, &[], Some(&state))["signed_in"],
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
            sign_in_status(AgentKind::Claude, &p, &work, None)["signed_in"],
            true
        );
        assert_eq!(
            sign_in_status(AgentKind::Claude, &p, &[], None)["signed_in"],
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

    /// The settings of a scratch home folder, as `Agents::of` reads them.
    fn settings_in(me: &Path, text: &str) -> crate::settings::Agents {
        let file = me.join("config.toml");
        std::fs::write(&file, text).unwrap();
        let s = crate::settings::Settings::load_from(Some(file)).unwrap();
        crate::settings::Agents::of(&s, Some(me), &me.join("data")).unwrap()
    }

    #[test]
    fn each_kind_s_own_login_is_worked_out_once_for_agents_and_accounts() {
        let me = std::env::temp_dir().join(format!("workroom-kind-logins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&me);
        for d in ["data", "bin", "logins/work"] {
            std::fs::create_dir_all(me.join(d)).unwrap();
        }
        let program = me.join("bin/agent");
        crate::test_script::script(&program, "echo 'agent 1.0'");
        let now = settings_in(
            &me,
            &format!(
                "[agent]\nprogram = \"{}\"\nlogin_file = \"none\"\n\n[accounts.work]\nkind = \"claude\"\nlogin_dir = \"~/logins/work\"\n",
                program.display()
            ),
        );
        let logins = kind_logins(&now, Some(&me));
        let kinds: Vec<AgentKind> = logins.iter().map(|l| l.kind).collect();
        assert!(
            !kinds.contains(&AgentKind::Acp),
            "no ACP agent is named: {kinds:?}"
        );
        let claude = logins.iter().find(|l| l.kind == AgentKind::Claude).unwrap();
        assert_eq!(claude.program.as_deref(), Some(program.as_path()));
        assert!(claude.sign_in == SignIn::NoneGiven);
        let copilot = logins
            .iter()
            .find(|l| l.kind == AgentKind::Copilot)
            .unwrap();
        assert!(copilot.sign_in == SignIn::Ask);
        assert_eq!(
            copilot.login_file,
            AgentKind::Copilot.sign_in().map(|f| me.join(f))
        );
        // An account with no program of its own runs what the settings give its kind.
        assert_eq!(
            program_of(&now, AgentKind::Claude).as_deref(),
            Some(program.as_path())
        );
        // Both pages say the login that gives agents no sign-in in the same words.
        let (said, status) = probe(
            AgentKind::Claude,
            claude.program.as_deref(),
            &[],
            None,
            claude.sign_in,
            true,
        );
        assert_eq!(said.as_deref(), Ok("agent 1.0"));
        assert_eq!(status["signed_in"], false);
        assert_eq!(status["why"], NO_SIGN_IN_GIVEN);
        let (said, status) = probe(AgentKind::Claude, None, &[], None, SignIn::Ask, true);
        assert!(said.is_err() && status["known"] == false);
        let _ = std::fs::remove_dir_all(&me);
    }

    #[test]
    fn the_levels_a_program_offers_are_read_from_its_report() {
        let acp = json!({"efforts": [{"value": "minimal", "name": "Minimal"}, {"value": "high"}]});
        assert_eq!(offered_efforts(&acp), ["high", "minimal"]);
        let claude = json!({"models": [{"value": "opus", "efforts": ["low", "max"]}, {"value": "haiku", "efforts": null}]});
        assert_eq!(offered_efforts(&claude), ["low", "max"]);
        assert!(offered_efforts(&Value::Null).is_empty());
        // A named agent on an account is checked against what that account's program offers, kept under its id.
        let reports = json!({"myacp": acp, "claude": claude});
        let mut a = agent_files::NamedAgent {
            id: "r".into(),
            name: "R".into(),
            kind: "acp".into(),
            account: "myacp".into(),
            effort: "minimal".into(),
            ..Default::default()
        };
        assert_eq!(efforts_of(&reports, &a), ["high", "minimal"]);
        assert!(a.check_effort(&efforts_of(&reports, &a), None).is_ok());
        a.account = String::new();
        assert!(a.check_effort(&efforts_of(&reports, &a), None).is_err());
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
