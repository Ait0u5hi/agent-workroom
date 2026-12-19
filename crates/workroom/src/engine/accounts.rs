//! Accounts over the API: the logins a person has, each an agent program with the folder it keeps one login in
//! (`agent::accounts`), listed, added, changed and removed.
//!
//! - `GET /api/accounts` lists each kind's own default login and every account of the settings file: whether its
//!   program is found and which version, its login folder, whether it is signed in, and the exact command that signs
//!   it in. The program is asked as the Agents page asks it (`agents_page.rs`), with the account's folder set for that
//!   one run. Nothing here opens a sign-in file: for a program with no "am I signed in?" only whether the file is
//!   there is told.
//! - `POST /api/accounts`, `/api/accounts/ID` and `/api/accounts/ID/remove` write the `[accounts.ID]` table of the
//!   settings file. A change is checked as a start would check it, written to the file and to the record (by
//!   "person"); one the record could not take is taken back.
//! - A local-model account (`base_url` and `model`, `agent::server`) has no sign-in: its program is not asked about
//!   one, and the list shows its server and model instead.
//! - A key account (`api`, or `base_url` with `key_header`) is listed with its place and header and, as `key`, with
//!   what is told of its key (`keys::Held`): whether one is set, when, for which place, and its last four
//!   characters. `POST /api/accounts/ID/key` with `{"key": "..."}` keeps a key and `/api/accounts/ID/key/remove`
//!   takes it away; both write to the record that it happened, never the key. No answer of this API holds a key,
//!   the one that sets it included.
//! - Each row has `usage`, what the account says of its own use (`usage.rs`), asked with the rest and not stored.
//! - Workroom signs nobody in and moves no sign-in: the command is for the person's own terminal.
//! - An account is offered for a task once `agent.kinds` names it, and "Before you start" asks again then.

use std::sync::Arc;

use agent::accounts::{self, Account};

use super::agents_page::{from_home, kind_logins, kinds_facts, probe, program_of, SignIn};
use super::settings_page::{unusable, SAVING_SETTINGS};
use super::*;
use crate::keys;
use crate::keys_cli;
use crate::settings::{self, AccountText, Settings, ACCOUNT_KEYS};

/// `agent.kinds` as the file names it, with `id` put in (`offer`) or taken out; `None` when that changes nothing.
/// The value is `Some(None)` when nothing is left to name.
fn kinds_with(named: Option<String>, id: &str, offer: bool) -> Option<Option<String>> {
    let mut words: Vec<String> = named
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect();
    let there = words.iter().any(|w| w == id);
    if there == offer {
        return None;
    }
    if offer {
        words.push(id.to_string());
    } else {
        words.retain(|w| w != id);
    }
    Some((!words.is_empty()).then(|| words.join(",")))
}

/// Why an account new work runs as by default is not taken away: the work would quietly run as another.
fn default_named(id: &str) -> String {
    format!(
        "new work runs as {id} when nobody chooses (agent.default): make another the default first, on Accounts \
         (Use for new work) or with workroom config set agent.default WORD"
    )
}

/// One login as the list shows it, before its program is asked.
struct Row {
    id: String,
    label: String,
    kind: AgentKind,
    /// The kind's own default login, which is in no file.
    default: bool,
    program: Option<PathBuf>,
    login_dir: Option<PathBuf>,
    login_file: Option<PathBuf>,
    /// The variable that names the account's folder for one run of the program.
    env: Vec<(&'static str, String)>,
    sign_in_command: Option<String>,
    offered: bool,
    /// `agent.kinds` names it: what the page's switch shows and changes. A login can be offered without that, where
    /// a project's own agent (its `agent.kind`) or its own `agent.kinds` runs it.
    in_agent_kinds: bool,
    /// The page's switch can change whether it is offered (`offer_account` takes it): an account, or a kind's own
    /// login other than ACP's.
    switch: bool,
    /// The agent every project runs (`agent.kind`'s login): offered always, not by `agent.kinds`.
    always: bool,
    /// The person's own model server, for a local-model account: it has no sign-in to ask about.
    server: Option<agent::server::ModelServer>,
    /// How its program is asked about its sign-in.
    sign_in: SignIn,
    /// What an open ACP agent's account names of its own: its words and network list.
    acp: agent::accounts::AcpOwn,
}

use crate::paths::user_home;

/// Whether a model server offers the model an account names, asked when the account is added or its server or model
/// changes: a warning, not a refusal, since a server may serve one model whatever name is asked (llama.cpp's does) or
/// fetch one on demand. Gives the words to say and what the page shows, or nothing where the server's answer holds
/// no list or lists the model. Only a server of the person's own is asked, not a provider a key account names.
fn model_check(server: &agent::server::ModelServer) -> Option<(String, Value)> {
    if server.key.is_some() || server.model.is_empty() {
        return None;
    }
    let asked = usage::server_answers(server);
    if asked["model_listed"] != json!(false) {
        return None;
    }
    let offers: Vec<&str> = asked["models"]
        .as_array()
        .map(|m| m.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let model = &server.model;
    let said = if offers.is_empty() {
        format!(
            "{} lists no model, so {model:?} may not be one it serves: check the name.",
            server.base_url()
        )
    } else {
        format!(
            "{} does not list the model {model:?}; it offers: {}. A task that asks for {model:?} may be refused: check the name.",
            server.base_url(),
            offers.join(", ")
        )
    };
    Some((
        said,
        json!({"model": model, "listed": false, "offers": offers}),
    ))
}

/// "yes", "no" or "unknown" from what the program said of its sign-in.
fn signed_in(status: &Value) -> &'static str {
    match (status["known"].as_bool(), status["signed_in"].as_bool()) {
        (Some(true), Some(true)) => "yes",
        (Some(true), Some(false)) => "no",
        _ => "unknown",
    }
}

fn static_json(a: &Account, text: &AccountText) -> Value {
    json!({
        "id": a.id,
        "kind": a.kind.word(),
        "label": a.label,
        "name": a.name(),
        "login_dir": text.login_dir,
        "program": text.program,
        "base_url": text.base_url,
        "model": text.model,
        "api": text.api,
        "key_header": text.key_header,
        "context_tokens": a.server.as_ref().and_then(|s| s.context_tokens).map(|n| n.get()),
        "args": text.args,
        "egress": text.egress,
        "login_file": text.login_file,
        "sign_in_command": a.sign_in_command(),
    })
}

impl Engine {
    /// Every project Workroom knows, by its folder: a login folder is kept outside each of them. An error when the
    /// database cannot be read: a check against an empty list would let anything through.
    pub(crate) fn project_folders(&self) -> R<Vec<PathBuf>> {
        self.db(project_paths)
    }

    /// Why `dir` may not be a project, when an account's login folder is in it or it is in one: git would take the
    /// sign-in into a commit, and a task's work copy would show it to the agent.
    pub(crate) fn login_in(&self, dir: &Path) -> Result<(), String> {
        settings::logins_outside(&self.agents(), &[dir.to_path_buf()])
    }

    /// Each kind's default login and every account of the settings file, as Accounts lists them, unasked.
    fn account_rows(&self, now: &crate::settings::Agents, home: Option<&Path>) -> Vec<Row> {
        let home = home.map(Path::to_path_buf);
        let offered = |id: &str| {
            now.every.id == id
                || now.projects.values().any(|a| a.id == id)
                || now.choices.keys().any(|(_, k)| k == id)
        };
        // What agent.kinds names, as the program reads it (its environment variable before the file).
        let kinds: Vec<String> = Settings::load()
            .ok()
            .and_then(|s| s.get("agent.kinds"))
            .map(|(v, _)| v.split(',').map(|w| w.trim().to_string()).collect())
            .unwrap_or_default();
        let in_kinds = |id: &str| kinds.iter().any(|w| w == id);
        // The agent of the settings that runs as this login, when one does: its program is the one a task gets.
        let used = |id: &str| {
            std::iter::once(&now.every)
                .chain(now.projects.values())
                .chain(now.choices.values())
                .find(|a| a.id == id)
        };
        let mut rows: Vec<Row> = Vec::new();
        for login in kind_logins(now, home.as_deref()) {
            let kind = login.kind;
            // "Any ACP agent" has a login of its own only when the settings run one as it; one that runs only on a
            // model server of the person's own has none: its accounts are its rows.
            if (kind == AgentKind::Acp && login.agent.is_none()) || kind.needs_model_server() {
                continue;
            }
            rows.push(Row {
                id: kind.word().into(),
                label: kind.name().into(),
                kind,
                default: true,
                program: login.program,
                login_dir: login
                    .login_file
                    .as_ref()
                    .and_then(|f| f.parent().map(Path::to_path_buf)),
                login_file: login.login_file,
                env: vec![],
                sign_in_command: accounts::sign_in_command(kind, None),
                offered: offered(kind.word()),
                in_agent_kinds: in_kinds(kind.word()),
                switch: kind != AgentKind::Acp,
                always: now.every.id == kind.word(),
                server: None,
                sign_in: login.sign_in,
                acp: Default::default(),
            });
        }
        for a in &now.accounts {
            let agent = used(&a.id);
            // An account of the kind's default place is the default login under another name. A local-model
            // account has no login at all.
            let login_file = a
                .login_file()
                .or_else(|| a.kind.sign_in().zip(home.as_ref()).map(|(f, h)| h.join(f)))
                .filter(|_| a.server.is_none());
            rows.push(Row {
                id: a.id.clone(),
                label: a.name(),
                kind: a.kind,
                default: false,
                // The program a task of the account gets: the account's own, else the one the settings give its kind
                // (`agent.program`, where the settings are for that kind), else the kind's own as found on PATH.
                program: agent
                    .map(|x| x.program_named.clone())
                    .or_else(|| match &a.program {
                        Some(named) => entry::program_as_named(named).filter(|p| p.is_file()),
                        None => program_of(now, a.kind),
                    }),
                login_dir: a.login_dir.clone().or_else(|| {
                    login_file
                        .as_ref()
                        .and_then(|f| f.parent().map(Path::to_path_buf))
                }),
                login_file,
                env: a.env().into_iter().collect(),
                sign_in_command: a.sign_in_command(),
                offered: offered(&a.id),
                in_agent_kinds: in_kinds(&a.id),
                switch: true,
                always: now.every.id == a.id,
                server: a.server.clone(),
                // A local-model account has no sign-in: its program is not asked about one, which would be the
                // default login's.
                sign_in: if a.server.is_some() {
                    SignIn::NoneToAsk
                } else {
                    SignIn::Ask
                },
                acp: a.acp.clone(),
            });
        }
        rows
    }

    /// Each kind's default login and every account of the settings file. The programs are asked at the same time.
    pub fn accounts_view(&self, fresh: bool) -> R<Value> {
        let now = self.agents();
        let home = now.every.user_home.clone().or_else(user_home);
        let rows = self.account_rows(&now, home.as_deref());
        // What new work runs as when nobody chooses: `agent.default`, else what every project runs.
        let new_work = match now.default_word("") {
            w if w.is_empty() => now.every.id.clone(),
            w => w,
        };
        let mut out = Vec::new();
        std::thread::scope(|scope| {
            let asked: Vec<_> = rows
                .iter()
                .map(|row| {
                    let home = home.clone();
                    let hidden = row.sign_in == SignIn::NoneGiven;
                    let new_work = new_work == row.id;
                    scope.spawn(move || {
                        let (said, status) = probe(
                            row.kind,
                            row.program.as_deref(),
                            &row.env,
                            row.login_file.as_deref(),
                            row.sign_in,
                            fresh,
                        );
                        // What the account says of its own use (`usage.rs`): asked of the program or of the
                        // person's own server, never read from a sign-in.
                        // What is told of a key account's key: never the key.
                        let key = row.server.as_ref().and_then(keys::Bound::of).map(|bound| {
                            match keys::status(&self.home, &row.id) {
                                Ok(None) => json!({"set": false, "usable": false}),
                                Ok(Some(held)) => {
                                    let mut told = held.to_json();
                                    told["usable"] = json!(held.bound == bound);
                                    if held.bound != bound {
                                        told["why"] = json!(format!(
                                            "it was set for {}, and the account now names {}: set the key again",
                                            held.bound.words(),
                                            bound.words()
                                        ));
                                    }
                                    told
                                }
                                Err(why) => json!({"set": true, "usable": false, "why": why}),
                            }
                        });
                        // The slow ones are kept a short while and asked again in the background (`said.rs`).
                        let usage = match (&row.server, row.kind, &row.program) {
                            (Some(server), _, _) if server.key.is_some() => usage::key_usage(server),
                            (Some(server), _, _) => {
                                let server = server.clone();
                                let key = format!("server {} {}", server.base_url(), server.model);
                                said::kept_then_again(&key, said::USAGE_AGE, fresh, move || {
                                    usage::server_answers(&server)
                                })
                            }
                            (None, AgentKind::Claude, _) => usage::claude_usage(&status),
                            // Antigravity CLI has the one login of this machine, whichever account names it.
                            (None, AgentKind::Antigravity, Some(p)) => {
                                let (p, version) = (p.clone(), said.as_ref().ok().cloned());
                                let key = format!("agy usage {} {version:?}", p.display());
                                said::kept_then_again(&key, said::USAGE_AGE, fresh, move || {
                                    usage::agy_usage(&p, version.as_deref())
                                })
                            }
                            (None, _, None) => json!({"known": false, "why": "its program was not found"}),
                            (None, kind, _) => json!({
                                "known": false,
                                "why": format!("{} has no command that says its usage", kind.name()),
                            }),
                        };
                        let at = |p: &Option<PathBuf>| p.as_ref().map(|p| from_home(p, home.as_deref()));
                        json!({
                            "id": row.id,
                            "label": row.label,
                            "kind": row.kind.word(),
                            "kind_name": row.kind.name(),
                            "default": row.default,
                            "program": row.program.as_ref().map(|p| p.display().to_string()),
                            "found": row.program.is_some(),
                            "version": said.as_ref().ok(),
                            "version_error": said.as_ref().err().map(|e| e.headline.clone()),
                            "version_output": said.as_ref().err().map(|e| e.output_from(home.as_deref())).filter(|o| !o.is_empty()),
                            "login_dir": at(&row.login_dir),
                            "sign_in_file": at(&row.login_file),
                            // Whether the file is there: a look at its folder; the file itself is not opened.
                            "sign_in_file_there": row.login_file.as_ref().map(|f| f.symlink_metadata().is_ok()),
                            // "none": a local-model account, which has no sign-in.
                            "signed_in": if row.server.is_some() { "none" } else { signed_in(&status) },
                            "base_url": row.server.as_ref().map(|s| s.base_url()),
                            "model": row.server.as_ref().map(|s| s.model.clone()).filter(|m| !m.is_empty()),
                            "api": row.server.as_ref().and_then(|s| s.key.as_ref()).and_then(|k| k.api),
                            "key_header": row.server.as_ref().and_then(|s| s.key.as_ref()).map(|k| k.header.clone()),
                            // How many tokens the model takes, when a local-model account says so.
                            "context_tokens": row.server.as_ref().and_then(|s| s.context_tokens).map(|n| n.get()),
                            // An open ACP agent's account: the words that start its program and its network list.
                            "args": row.acp.args.join(" "),
                            "egress": row.acp.egress.iter().map(|(h, p)| format!("{h}:{p}")).collect::<Vec<_>>().join(","),
                            "key": key,
                            "usage": usage,
                            "sign_in_method": status["method"],
                            "expires": status["until"],
                            "sign_in_unknown_why": status["why"],
                            "sign_in_command": row.sign_in_command,
                            // What the page can run for it in a terminal of Workroom's own (`program_runs.rs`): its
                            // program's sign-in and update, and, for a kind's own login not on this machine, the
                            // maker's installer.
                            "can_sign_in": row.server.is_none() && row.program.is_some() && row.kind.sign_in_args().is_some(),
                            "can_update": row.server.is_none() && row.program.is_some() && row.kind.update_args().is_some(),
                            "install_line": if row.default && row.program.is_none() { row.kind.install_line() } else { None },
                            "install_docs": if row.server.is_none() { row.kind.docs_url() } else { None },
                            // Whether a task can run as it now: it is the agent of the settings, or agent.kinds names it.
                            "offered": row.offered,
                            // Whether agent.kinds names it, which the page's switch changes; and whether there is
                            // such a switch (no ACP agent's login has one).
                            "in_agent_kinds": row.in_agent_kinds,
                            "offer_switch": row.switch && !row.always,
                            // The default login (the one of `agent.kind`): offered always, so it has no switch. New
                            // work runs as it only when `agent.default` names no other account.
                            "always_offered": row.always,
                            // What new work runs as when nobody chooses (`agent.default`).
                            "new_work_default": new_work,
                            // Agents get no sign-in of it, whatever its program says (`agent.login_file = none`).
                            "sign_in_hidden": hidden,
                        })
                    })
                })
                .collect();
            for a in asked {
                if let Ok(row) = a.join() {
                    out.push(row);
                }
            }
        });
        // An account resting after its usage limit says until when (`rest.rs`); null when it does not rest.
        for row in out.iter_mut() {
            let rest = self.resting(row["id"].as_str().unwrap_or(""));
            row["resting_until"] = json!(rest.as_ref().map(|r| r.0));
            row["resting_kind"] = json!(rest.map(|r| r.1));
        }
        Ok(json!({
            "accounts": out,
            "file": settings::file_path().map(|p| p.display().to_string()),
            "keys": ACCOUNT_KEYS,
            // What each kind is: the ways an account of it reaches its model, whether a second login of it has a
            // folder of its own (and the variable that names it), and the rest of `agents_page::kind_facts`.
            "kinds": kinds_facts(),
            "problem": self.agents_problem(),
            "consent_needed": self.require_consent().is_err(),
        }))
    }

    /// Write the settings file as `after` says, when every account in it may be had and the program would start with
    /// it, and write the change to the record. A change the record could not take is taken back. `changed` names an
    /// account that is now another program, or gone.
    fn save_accounts(
        self: &Arc<Self>,
        before: &Settings,
        after: &Settings,
        action: &str,
        detail: Value,
        changed: Option<&str>,
    ) -> R<PathBuf> {
        let home = user_home();
        settings::accounts_of(after, home.as_deref(), &self.home, &self.project_folders()?)
            .map_err(|why| no(400, format!("not saved: {why}")))?;
        let file = self.save_settings(
            before,
            after,
            super::settings_page::SettingsChange {
                check_key: None,
                action,
                subject: "settings",
                detail,
            },
        )?;
        // An account's program is asked what it offers (models, modes), as at a start. With `changed`, the account
        // became another program or is gone: what its old program offered is forgotten first, as the asking skips
        // an id it has an answer for.
        if let Some(id) = changed {
            self.forget_offers(id);
        }
        self.probe_agents();
        Ok(file)
    }

    /// The account `id` as the file `s` has it, read and checked.
    fn account_in(&self, s: &Settings, id: &str) -> R<(Account, AccountText)> {
        let all = settings::accounts_of(s, user_home().as_deref(), &self.home, &[])
            .map_err(|why| no(400, format!("not saved: {why}")))?;
        let account = all
            .into_iter()
            .find(|a| a.id == id)
            .ok_or_else(|| no(500, format!("the account {id} is not in the file")))?;
        Ok((account, s.account_text(id).unwrap_or_default()))
    }

    /// A new account: `{"id", "kind", "label", "login_dir", "program"}`, with `base_url`, `model` and
    /// `context_tokens` for a local-model account. Without an id it is named after its label.
    pub fn add_account(self: &Arc<Self>, body: &Value) -> R<Value> {
        let text = text_of(body, None);
        let id = match body["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => id.to_string(),
            None => crate::agent_files::id_from(&text.label)
                .chars()
                .take(accounts::MAX_ID)
                .collect::<String>()
                .trim_end_matches('-')
                .to_string(),
        };
        accounts::id_ok(&id).map_err(|why| no(400, why))?;
        let one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        if before.account_text(&id).is_some() {
            return Err(no(409, format!("there is an account {id} already")));
        }
        // An id that was removed while items or named agents still used it: a new account under it would be another
        // program that resumes the old one's conversations, the change `change_account` refuses. Refused while
        // anything uses the id, whatever the new account's kind.
        let users = self.account_users(&id)?;
        if !users.is_empty() {
            return Err(no(
                409,
                format!(
                    "the id {id} is still used by {}, from an account of that id that was removed: a new account \
                     under it could resume the old program's conversations. Give the new account another id, or \
                     merge or discard those items and take the id out of those named agents first",
                    users.join(", ")
                ),
            ));
        }
        let mut after = before.clone();
        after.put_account(&id, Some(&text));
        // Offered for new tasks in the same write, as an account is in most tools once it is added: `agent.kinds`
        // names it, and "Before you start" asks again before an agent starts.
        let offer = body["offer"] == json!(true);
        if offer {
            kinds_by_environment(&before, &id)?;
            if let Some(kinds) = kinds_with(before.file_value("agent.kinds"), &id, true) {
                after.put("agent.kinds", kinds.as_deref());
            }
        }
        // New work runs as it when nobody chooses (`agent.default`), in the same write: only an offered one can be.
        let default = offer && body["default"] == json!(true);
        if default {
            after.put(settings::AGENT_DEFAULT, Some(&id));
        }
        let (account, text) = self.account_in(&after, &id)?;
        let shown = static_json(&account, &text);
        let mut detail = shown.clone();
        detail["offered"] = json!(offer);
        detail["default"] = json!(default);
        let file = self.save_accounts(&before, &after, "settings.account.add", detail, None)?;
        drop(one);
        let mut said = vec![format!("Account {id} saved to {}.", file.display())];
        // The server is asked once the file is saved, outside the lock: it may take a few seconds to answer.
        let checked = account.server.as_ref().and_then(model_check);
        if let Some(command) = account.sign_in_command() {
            said.push(format!(
                "Sign it in in a terminal on this machine: {command}"
            ));
        }
        match &account.server {
            Some(server) if server.key.is_some() => said.push(format!(
                "It has no sign-in: its tasks reach {} and no other place, with a key that Workroom adds outside \
                 the sandbox. Give it the key in a terminal on this machine: workroom config account {id} key",
                server.base_url()
            )),
            Some(server) => said.push(format!(
                "It has no sign-in: its tasks reach {} and no other place.",
                server.base_url()
            )),
            None => {}
        }
        if let Some((words, _)) = &checked {
            said.push(words.clone());
        }
        if default {
            said.push("New work runs as it unless you choose another.".to_string());
        }
        said.push(if offer {
            "It is offered for new tasks; \"Before you start\" asks you again before an agent starts.".to_string()
        } else {
            format!("A task can run as it once it is offered (agent.kinds names {id}); \"Before you start\" asks you again then.")
        });
        Ok(json!({
            "ok": true, "account": shown, "said": said.join(" "), "offered": offer, "default": default,
            "consent_needed": self.require_consent().is_err(),
            "model_check": checked.map(|(_, v)| v),
        }))
    }

    /// An account changed in place. A key the body leaves out stays as it is; an empty value takes it out.
    pub fn change_account(self: &Arc<Self>, id: &str, body: &Value) -> R<Value> {
        let one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let was = self.written(&before, id)?;
        let text = text_of(body, Some(&was));
        if text == was {
            let (account, text) = self.account_in(&before, id)?;
            return Ok(json!({"ok": true, "same": true, "account": static_json(&account, &text)}));
        }
        // Another program under the same id: a conversation of the old one would be resumed by the new one, and a
        // named agent of the old kind would run the new one. Refused while anything uses the id.
        let program_changed =
            was.program != text.program && (was.kind == "acp" || text.kind == "acp");
        if was.kind != text.kind || program_changed {
            let users = self.account_users(id)?;
            if !users.is_empty() {
                return Err(no(
                    409,
                    format!(
                        "the account {id} is used by {}: its {} is not changed while a conversation of the old \
                         program could be resumed by the new one. Add a new account for the other program instead",
                        users.join(", "),
                        if was.kind != text.kind { "kind" } else { "program" }
                    ),
                ));
            }
        }
        let mut after = before.clone();
        after.put_account(id, Some(&text));
        let (account, text) = self.account_in(&after, id)?;
        let shown = static_json(&account, &text);
        // Its words too: what an open ACP agent offers is the program's as started with them.
        let other_program =
            (was.kind != text.kind || was.program != text.program || was.args != text.args)
                .then_some(id);
        let file = self.save_accounts(
            &before,
            &after,
            "settings.account.change",
            shown.clone(),
            other_program,
        )?;
        drop(one);
        let mut said = vec![format!("Account {id} saved to {}.", file.display())];
        let mut checked = None;
        if was.base_url != text.base_url
            || was.model != text.model
            || was.api != text.api
            || was.key_header != text.key_header
            || was.context_tokens != text.context_tokens
        {
            said.push("Its tasks reach the server and ask for the model it names now, from their next turn.".into());
            if was.base_url != text.base_url || was.model != text.model {
                checked = account.server.as_ref().and_then(model_check);
            }
        }
        if let Some((words, _)) = &checked {
            said.push(words.clone());
        }
        if let Some(bound) = account.server.as_ref().and_then(keys::Bound::of) {
            if keys::status(&self.home, id).is_ok_and(|held| held.is_some_and(|h| h.bound != bound))
            {
                said.push(format!(
                    "Its key was set for another place or header and is not used for {}: set the key again.",
                    bound.words()
                ));
            }
        }
        if was.login_dir != text.login_dir || was.kind != text.kind {
            said.push("Its tasks run with the login it names now, from their next turn.".into());
            if let Some(command) = account.sign_in_command() {
                said.push(format!("Sign it in with: {command}"));
            }
        }
        let consent_needed = self.require_consent().is_err();
        if consent_needed {
            said.push("\"Before you start\" asks you again before the next agent starts.".into());
        }
        Ok(
            json!({"ok": true, "account": shown, "said": said.join(" "), "consent_needed": consent_needed,
                "model_check": checked.map(|(_, v)| v)}),
        )
    }

    /// Offer a login for new tasks, or stop offering it: `{"offer": true|false}` puts its id in `agent.kinds` or takes
    /// it out, as the setting is changed on the page, so the change is checked, in the record and asked about again
    /// in "Before you start" when it widens what runs. A kind's own default login is named by the kind's word. The
    /// agent every project runs is offered always, and a task already made keeps the login it was made with.
    pub fn offer_account(self: &Arc<Self>, id: &str, body: &Value) -> R<Value> {
        let offer = body["offer"]
            .as_bool()
            .ok_or_else(|| no(400, "send {\"offer\": true} or {\"offer\": false}"))?;
        let now = self.agents();
        let account = now.accounts.iter().any(|a| a.id == id);
        let kind = AgentKind::ALL
            .into_iter()
            .find(|k| k.word() == id)
            .filter(|k| *k != AgentKind::Acp && !k.needs_model_server());
        if !account && kind.is_none() {
            return Err(not_found("account", id));
        }
        if now.every.id == id {
            return Err(no(
                409,
                format!("{id} is the agent every project runs, so it is always offered"),
            ));
        }
        if !offer && now.default == id {
            return Err(no(409, default_named(id)));
        }
        // Read and written under the one lock of the settings file: a second quick change starts from the first's
        // list, so neither is lost.
        let changed = self.change_setting_from("agent.kinds", |s| {
            kinds_by_environment(s, id)?;
            Ok(kinds_with(s.file_value("agent.kinds"), id, offer))
        })?;
        let Some(mut v) = changed else {
            let mut v = self.settings_view()?;
            v["said"] = json!(if offer {
                format!("{id} is offered already.")
            } else {
                format!("{id} is not offered.")
            });
            return Ok(v);
        };
        let first = if offer {
            format!("{id} is offered for new tasks.")
        } else {
            format!("{id} is no longer offered for new tasks; a task made with it keeps it.")
        };
        v["said"] = json!(format!("{first} {}", v["said"].as_str().unwrap_or(""))
            .trim()
            .to_string());
        Ok(v)
    }

    /// An account taken out of the file, and out of `agent.kinds` there. Its login folder and the sign-in in it are
    /// not touched. A task made to run as it no longer runs: it is not given another login instead.
    pub fn remove_account(self: &Arc<Self>, id: &str) -> R<Value> {
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let was = self.written(&before, id)?;
        if before.agent_default().as_deref() == Some(id) {
            return Err(no(409, default_named(id)));
        }
        // agent.kinds as the program reads it: a list in its environment wins over the file's, and Workroom does not
        // change its own environment. Taken out of the file alone, the account would still be named, and the
        // settings refused.
        if let Some((named, settings::Source::Environment)) = before.get("agent.kinds") {
            if named.split(',').map(str::trim).any(|w| w == id) {
                return Err(no(
                    409,
                    format!(
                        "the account {id} is named in agent.kinds by the environment variable WORKROOM_AGENT_KINDS, \
                         which Workroom does not change: take {id} out of it and start Workroom again, then remove \
                         the account"
                    ),
                ));
            }
        }
        let mut after = before.clone();
        after.put_account(id, None);
        if let Some(named) = before.file_value("agent.kinds") {
            let left: Vec<&str> = named
                .split(',')
                .map(str::trim)
                .filter(|w| !w.is_empty() && *w != id)
                .collect();
            if left.len() != named.split(',').filter(|w| !w.trim().is_empty()).count() {
                let rest = left.join(",");
                after.put("agent.kinds", (!left.is_empty()).then_some(rest.as_str()));
            }
        }
        let detail = json!({
            "id": id, "kind": was.kind, "label": was.label, "login_dir": was.login_dir, "program": was.program,
            "base_url": was.base_url, "model": was.model, "api": was.api, "key_header": was.key_header,
            "context_tokens": was.context_tokens,
        });
        let file =
            self.save_accounts(&before, &after, "settings.account.remove", detail, Some(id))?;
        // A key goes with its account: one left behind would be given to an account of the same name made later.
        let key_said = match keys::remove(&self.home, id) {
            Ok(true) => {
                let _ = self.rec(
                    "person",
                    "account.key.remove",
                    keys_cli::SUBJECT,
                    json!({"account": id, "via": "page", "with": "the account"}),
                );
                " Its key is removed from this machine."
            }
            Ok(false) => "",
            Err(_) => " Its key file could not be removed: remove it by hand from the keys folder of the data folder.",
        };
        Ok(json!({
            "ok": true,
            "said": format!(
                "Account {id} taken out of {}. Its login folder is left as it is.{key_said} A task made to run as \
                 it does not run until the account is back.",
                file.display()
            ),
        }))
    }

    /// The place and header the account's key is for, or why `id` names no key account.
    fn key_place(&self, id: &str) -> R<keys::Bound> {
        let s = Settings::load().map_err(unusable)?;
        self.written(&s, id)?;
        let (account, _) = self.account_in(&s, id)?;
        account.server.as_ref().and_then(keys::Bound::of).ok_or_else(|| {
            no(
                400,
                format!(
                    "the account {id} is not a key account: it has no api, and no base_url with key_header, so \
                     there is no place a key would be sent to"
                ),
            )
        })
    }

    /// Keep a key account's key: `{"key": "..."}`. The answer says what is told of it, never the key. The record
    /// gets an entry that a key was set; a key the record could not take is not kept.
    pub fn set_account_key(self: &Arc<Self>, id: &str, body: &Value) -> R<Value> {
        let _one = lock(&SAVING_SETTINGS);
        let bound = self.key_place(id)?;
        let key = body["key"]
            .as_str()
            .map(str::trim)
            .ok_or_else(|| no(400, "give the key as {\"key\": \"...\"}"))?;
        keys::acceptable(key).map_err(|why| no(400, why))?;
        let held = keys_cli::set_recorded(&self.home, id, key, &bound, "page", |detail| {
            self.rec("person", "account.key.set", keys_cli::SUBJECT, detail)
        })
        .map_err(|why| no(500, why))?;
        let mut told = held.to_json();
        told["usable"] = json!(true);
        Ok(json!({
            "ok": true, "key": told,
            "said": format!(
                "Key kept for the account {id}, outside every sandbox. It is sent only to {}, from the next \
                 connection on.",
                bound.words()
            ),
        }))
    }

    /// Take a key account's key away. Running tasks of the account get no key from their next connection on.
    pub fn remove_account_key(self: &Arc<Self>, id: &str) -> R<Value> {
        let _one = lock(&SAVING_SETTINGS);
        // A key left from when the account was a key account can be taken away too.
        let bound = match self.key_place(id) {
            Ok(bound) => Some(bound),
            Err(why) => match keys::status(&self.home, id) {
                Ok(None) => return Err(why),
                Ok(Some(held)) => Some(held.bound),
                Err(_) => None,
            },
        };
        let removed = keys_cli::remove_recorded(
            &self.home,
            id,
            |last4| match &bound {
                Some(bound) => keys_cli::detail(id, bound, last4, "page"),
                None => json!({"account": id, "via": "page"}),
            },
            |detail| self.rec("person", "account.key.remove", keys_cli::SUBJECT, detail),
        )
        .map_err(|why| no(500, why))?;
        if !removed {
            return Ok(
                json!({"ok": true, "same": true, "key": {"set": false, "usable": false},
                "said": format!("The account {id} had no key.")}),
            );
        }
        Ok(json!({
            "ok": true, "key": {"set": false, "usable": false},
            "said": format!(
                "Key of the account {id} removed from this machine. To end the key itself, revoke it where it \
                 was made."
            ),
        }))
    }

    /// An account's table as written, or why `id` names none that can be changed.
    /// What uses the account `id`, in words: each item not merged or discarded that runs as it or has a
    /// conversation of it that could be resumed, and each named agent whose file names it.
    /// An error when the database cannot be read: the rules that ask this refuse then, rather than pass.
    fn account_users(&self, id: &str) -> R<Vec<String>> {
        let mut out: Vec<String> = self
            .db(|c| items_using(c, id))?
            .into_iter()
            .map(|t| format!("item {t}"))
            .collect();
        if let Some(root) = crate::orgs::root() {
            for org in crate::orgs::list(&root) {
                for listed in org.agents {
                    if let Some(a) = listed.agent.ok().filter(|a| a.account == id) {
                        out.push(if org.id == crate::orgs::DEFAULT {
                            format!("the named agent {}", a.id)
                        } else {
                            format!("the named agent {}/{}", org.id, a.id)
                        });
                    }
                }
            }
        }
        Ok(out)
    }

    fn written(&self, s: &Settings, id: &str) -> R<AccountText> {
        if let Some(kind) = AgentKind::of_default_login(id) {
            return Err(no(
                400,
                format!(
                    "{id} is {}'s own default login, which is in no file: it cannot be changed or removed here",
                    kind.name()
                ),
            ));
        }
        s.account_text(id).ok_or_else(|| not_found("account", id))
    }
}

/// Every project's folder.
fn project_paths(c: &Connection) -> Result<Vec<PathBuf>, String> {
    Ok(db::rows(c, "SELECT path FROM projects", [])?
        .iter()
        .filter_map(|r| r["path"].as_str().map(PathBuf::from))
        .collect())
}

/// The items not merged or discarded that run as the account `id` or have a conversation of it that could be resumed.
fn items_using(c: &Connection, id: &str) -> Result<Vec<i64>, String> {
    Ok(db::rows(
        c,
        "SELECT id FROM tasks WHERE state NOT IN ('merged', 'discarded') AND (kind = ?1 OR id IN \
         (SELECT task_id FROM sessions WHERE agent = ?1 AND agent_session != '')) ORDER BY id",
        params![id],
    )?
    .iter()
    .filter_map(|r| r["id"].as_i64())
    .collect())
}

/// An account's values from the page's JSON. With `was`, a key the body does not hold keeps its value.
fn text_of(body: &Value, was: Option<&AccountText>) -> AccountText {
    let pick = |key: &str, old: Option<&String>| match body.get(key).and_then(Value::as_str) {
        Some(v) => v.trim().to_string(),
        None => old.cloned().unwrap_or_default(),
    };
    AccountText {
        kind: pick("kind", was.map(|w| &w.kind)),
        label: pick("label", was.map(|w| &w.label)),
        login_dir: pick("login_dir", was.map(|w| &w.login_dir)),
        program: pick("program", was.map(|w| &w.program)),
        base_url: pick("base_url", was.map(|w| &w.base_url)),
        model: pick("model", was.map(|w| &w.model)),
        api: pick("api", was.map(|w| &w.api)),
        key_header: pick("key_header", was.map(|w| &w.key_header)),
        // A number, or its digits in quotes.
        context_tokens: match body.get("context_tokens").filter(|v| v.is_number()) {
            Some(n) => n.to_string(),
            None => pick("context_tokens", was.map(|w| &w.context_tokens)),
        },
        args: pick("args", was.map(|w| &w.args)),
        egress: pick("egress", was.map(|w| &w.egress)),
        login_file: pick("login_file", was.map(|w| &w.login_file)),
    }
}

/// Refused when agent.kinds comes from the environment (WORKROOM_AGENT_KINDS): the file's list, the one the page
/// changes, is not the one read, so offering an account there, or taking it out, would change nothing while the
/// page said it did.
fn kinds_by_environment(s: &Settings, id: &str) -> R<()> {
    if let Some((_, settings::Source::Environment)) = s.get("agent.kinds") {
        return Err(no(
            409,
            format!(
                "agent.kinds is set by the environment variable WORKROOM_AGENT_KINDS, which wins over the settings \
                 file and which Workroom does not change: to offer {id} or not, change that variable and start \
                 Workroom again"
            ),
        ));
    }
    Ok(())
}

impl Engine {
    /// Starts an account's program signing in, updating, or (for a kind's own login whose program is not on this
    /// machine) installing, in a terminal of Workroom's own (`program_runs.rs`), and gives the run. A run of the same
    /// account and work that is running already is given instead of a second. Only the kind's fixed words run.
    pub fn start_program_run(self: &Arc<Self>, id: &str, body: &Value) -> R<Value> {
        use super::program_runs::{self as runs, What};
        let what = body["what"]
            .as_str()
            .and_then(What::parse)
            .ok_or_else(|| no(400, "say what to run: what is sign_in, update or install"))?;
        let now = self.agents();
        let home = now.every.user_home.clone().or_else(user_home);
        let row = self
            .account_rows(&now, home.as_deref())
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(|| no(404, format!("there is no account {id}")))?;
        if let Some(run) = runs::running(&row.id, what) {
            return Ok(run.view());
        }
        let kind = row.kind;
        let refuse = |why: String| no(409, why);
        let (program, args, command): (PathBuf, Vec<String>, String) = match what {
            What::SignIn | What::Update => {
                if row.server.is_some() {
                    return Err(refuse(format!(
                        "{} runs on a model server of yours: it has no sign-in and no program of its own to update",
                        row.label
                    )));
                }
                let words = match what {
                    What::SignIn => kind.sign_in_args(),
                    _ => kind.update_args(),
                }
                .ok_or_else(|| {
                    refuse(format!(
                        "{} has no command for this that Workroom knows",
                        kind.name()
                    ))
                })?;
                let program = row.program.clone().ok_or_else(|| {
                    refuse(format!("{} is not installed on this machine", kind.name()))
                })?;
                let shown = row
                    .env
                    .iter()
                    .map(|(k, v)| format!("{k}={} ", from_home(Path::new(v), home.as_deref())))
                    .chain(std::iter::once(
                        kind.program().unwrap_or("program").to_string(),
                    ))
                    .chain(words.iter().map(|w| format!(" {w}")))
                    .collect::<String>();
                (
                    program,
                    words.iter().map(|w| w.to_string()).collect(),
                    shown,
                )
            }
            What::Install => {
                if !row.default {
                    return Err(refuse(format!(
                        "an account runs the program of its kind: install {} from its own login's row",
                        kind.name()
                    )));
                }
                if row.program.is_some() {
                    return Err(refuse(format!(
                        "{} is installed already: update it instead",
                        kind.name()
                    )));
                }
                let line = kind.install_line().ok_or_else(|| {
                    refuse(format!(
                        "{} has no one-line installer: install it from {}",
                        kind.name(),
                        kind.docs_url().unwrap_or("its maker's page")
                    ))
                })?;
                (
                    PathBuf::from("/bin/sh"),
                    vec!["-c".into(), line.into()],
                    line.into(),
                )
            }
        };
        self.rec(
            "person",
            "account.program_run",
            keys_cli::SUBJECT,
            json!({"account": row.id, "what": what.word(), "command": command}),
        )
        .map_err(|e| no(500, e))?;
        let me = Arc::clone(self);
        let run = runs::start(runs::Start {
            program,
            args,
            env: row
                .env
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
            command,
            account: row.id.clone(),
            kind: kind.word().into(),
            what,
            on_end: Box::new(move |run, code| {
                // What the program says of itself may have changed: every kept answer is asked again.
                super::said::forget();
                let detail =
                    json!({"account": run.account, "what": run.what.word(), "exit_code": code});
                if let Err(e) = me.rec(
                    "workroom",
                    "account.program_run_end",
                    keys_cli::SUBJECT,
                    detail,
                ) {
                    eprintln!("workroom: NOT RECORDED (account.program_run_end): {e}");
                }
            }),
        })
        .map_err(|e| no(500, e))?;
        Ok(run.view())
    }

    /// The program runs kept (`program_runs.rs`), newest first.
    pub fn program_runs_view(&self) -> R<Value> {
        let runs: Vec<Value> = super::program_runs::all()
            .iter()
            .map(|r| r.view())
            .collect();
        Ok(json!({"runs": runs}))
    }

    pub fn program_run_view(&self, id: u64) -> R<Value> {
        super::program_runs::get(id)
            .map(|r| r.view())
            .ok_or_else(|| {
                no(
                    404,
                    "that run is not kept: it ended over an hour ago, or Workroom started since",
                )
            })
    }

    /// Types a line into a run's terminal: the answer to the program's question, or a code to paste.
    pub fn program_run_input(&self, id: u64, body: &Value) -> R<Value> {
        let run = super::program_runs::get(id).ok_or_else(|| no(404, "that run is not kept"))?;
        let text = body["text"].as_str().unwrap_or("");
        run.type_line(text).map_err(|e| no(409, e))?;
        Ok(run.view())
    }

    pub fn program_run_stop(&self, id: u64) -> R<Value> {
        let run = super::program_runs::get(id).ok_or_else(|| no(404, "that run is not kept"))?;
        run.stop("stopped on the page");
        Ok(run.view())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_keeps_what_the_body_leaves_out_and_an_empty_value_takes_a_key_out() {
        let was = AccountText {
            kind: "claude".into(),
            label: "Work".into(),
            login_dir: "~/.claude-work".into(),
            program: String::new(),
            ..AccountText::default()
        };
        let renamed = text_of(&json!({"label": " Work plan "}), Some(&was));
        assert_eq!(renamed.label, "Work plan");
        assert_eq!(
            (renamed.kind.as_str(), renamed.login_dir.as_str()),
            ("claude", "~/.claude-work")
        );
        let cleared = text_of(&json!({"login_dir": ""}), Some(&was));
        assert_eq!(cleared.login_dir, "");
        let new = text_of(&json!({"kind": "copilot", "login_dir": 7}), None);
        assert_eq!(
            new,
            AccountText {
                kind: "copilot".into(),
                ..AccountText::default()
            }
        );
    }

    #[test]
    fn offering_puts_the_id_in_agent_kinds_once_and_taking_it_back_leaves_the_rest() {
        assert_eq!(kinds_with(None, "local", true), Some(Some("local".into())));
        assert_eq!(
            kinds_with(Some("copilot, local".into()), "local", true),
            None
        );
        assert_eq!(
            kinds_with(Some("copilot,local".into()), "local", false),
            Some(Some("copilot".into()))
        );
        assert_eq!(kinds_with(Some("local".into()), "local", false), Some(None));
        assert_eq!(kinds_with(Some("copilot".into()), "local", false), None);
        // A name that only starts like another is another name.
        assert_eq!(
            kinds_with(Some("local-2".into()), "local", true),
            Some(Some("local-2,local".into()))
        );
    }

    #[test]
    fn a_database_that_cannot_be_read_is_an_error_not_an_empty_list() {
        let c = Connection::open_in_memory().unwrap();
        assert!(project_paths(&c).is_err());
        assert!(items_using(&c, "b").is_err());
        c.execute_batch(crate::db::SCHEMA).unwrap();
        crate::db::migrate(&c).unwrap();
        assert_eq!(project_paths(&c).unwrap(), Vec::<PathBuf>::new());
        assert_eq!(items_using(&c, "b").unwrap(), Vec::<i64>::new());
    }

    #[test]
    fn what_a_program_said_of_its_sign_in_is_yes_no_or_unknown() {
        assert_eq!(signed_in(&json!({"known": true, "signed_in": true})), "yes");
        assert_eq!(signed_in(&json!({"known": true, "signed_in": false})), "no");
        assert_eq!(signed_in(&json!({"known": false})), "unknown");
        assert_eq!(
            signed_in(&json!({"known": false, "signed_in": true})),
            "unknown"
        );
    }
}
