//! Who works on a task: the accounts the settings name, their sign-ins and model servers, the agents a project's
//! task may choose, and what each runs with.

use super::*;

/// `agent.default` names what every project runs, or one that `agent.kinds` offers: a word that is neither is
/// refused, not skipped, since a task would quietly run as something else.
pub fn default_ok(
    every: &dyn Fn(&str) -> Option<String>,
    accounts: &[Account],
) -> Result<(), String> {
    let Some(word) = every("WORKROOM_AGENT_DEFAULT").filter(|w| !w.trim().is_empty()) else {
        return Ok(());
    };
    let word = word.trim();
    let own = AgentKind::parse(every("WORKROOM_AGENT_KIND").as_deref())?;
    let offered: Vec<String> = std::iter::once(own.word().to_string())
        .chain(chosen(every, accounts)?.into_iter().map(|c| match c {
            Chosen::Kind(k) => k.word().to_string(),
            Chosen::Account(a) => a.id.clone(),
        }))
        .collect();
    if offered.iter().any(|w| w == word) {
        return Ok(());
    }
    Err(format!(
        "{AGENT_DEFAULT} is one of what tasks are offered ({}), not {word:?}: offer it first (agent.kinds)",
        offered.join(", ")
    ))
}

/// The accounts of the file, each checked: its kind is one Workroom knows, its login folder is one an account may
/// have (`agent::accounts::login_dir`), an open ACP agent names its program, and no two accounts of a kind share a
/// login. `projects` are more project folders a login folder must not meet, besides those with settings of their own
/// in the file: a running Workroom gives the projects it knows.
pub fn accounts_of(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
    projects: &[PathBuf],
) -> Result<Vec<Account>, String> {
    let mut all: Vec<PathBuf> = settings
        .project_dirs()
        .into_iter()
        .map(PathBuf::from)
        .collect();
    all.extend(projects.iter().cloned());
    let mut out: Vec<Account> = Vec::new();
    for id in settings.account_ids() {
        let at = |why: String| format!("[{ACCOUNTS}.{id}]: {why}");
        agent::accounts::id_ok(&id).map_err(at)?;
        let text = settings.account_text(&id).unwrap_or_default();
        if text.kind.is_empty() {
            return Err(at(
                "an account needs its kind: claude, copilot, antigravity, hermes or acp".into(),
            ));
        }
        let kind = AgentKind::parse(Some(&text.kind))
            .map_err(|why| at(why.replacen("agent.kind", "kind", 1)))?;
        for (key, v) in text.pairs() {
            let max = if key == "label" {
                agent::accounts::MAX_LABEL
            } else {
                1024
            };
            if v.chars().count() > max || v.chars().any(char::is_control) {
                return Err(at(format!(
                    "{key} is one line of plain text, of at most {max} characters"
                )));
            }
        }
        let login_dir = match text.login_dir.as_str() {
            "" => None,
            dir => Some(agent::accounts::login_dir(kind, dir, user_home, data, &all).map_err(at)?),
        };
        let program = Some(text.program.clone()).filter(|p| !p.is_empty());
        if kind == AgentKind::Acp && program.is_none() {
            return Err(at(
                "an account of an open ACP agent needs its program".into()
            ));
        }
        let acp = acp_own(kind, &text, user_home, data, &all).map_err(at)?;
        let server = account_server(kind, &text).map_err(at)?;
        if kind.needs_model_server() && server.is_none() {
            return Err(at(format!(
                "an account of {} needs base_url and model: it runs on a model server of your own",
                kind.name()
            )));
        }
        // An account is a program and the place of one login: a second name for the same login is a mistake. Two
        // key accounts of one place are not: each has a key of its own.
        let keyed = server.as_ref().is_some_and(|s| s.key.is_some());
        // The same server and model under two context sizes is the same login too.
        let place = |s: &Option<agent::server::ModelServer>| {
            s.clone().map(|s| agent::server::ModelServer {
                context_tokens: None,
                ..s
            })
        };
        if let Some(twin) = out.iter().filter(|_| !keyed).find(|a| {
            a.kind == kind
                && a.login_dir == login_dir
                && a.program == program
                && a.acp == acp
                && place(&a.server) == place(&server)
        }) {
            return Err(at(format!(
                "is the same login as the account {}: the same program and login folder",
                twin.id
            )));
        }
        out.push(Account {
            id,
            kind,
            label: text.label,
            login_dir,
            program,
            server,
            acp,
        });
    }
    Ok(out)
}

/// What an account of an open ACP agent (`acp`) names of its own (`args`, `egress`, `login_file`), each checked as
/// `agent.args`, `agent.egress` and an account's sign-in are: a named profile of a program Workroom does not know.
/// Another kind's program, words and places are Workroom's own, so for it these keys are refused, not ignored.
fn acp_own(
    kind: AgentKind,
    text: &AccountText,
    user_home: Option<&Path>,
    data: &Path,
    projects: &[PathBuf],
) -> Result<agent::accounts::AcpOwn, String> {
    let given = [
        ("args", &text.args),
        ("egress", &text.egress),
        ("login_file", &text.login_file),
    ];
    if kind != AgentKind::Acp {
        if let Some((key, _)) = given.iter().find(|(_, v)| !v.is_empty()) {
            return Err(format!(
                "{key} is for an account of an open ACP agent (kind = \"acp\"), whose program Workroom does not \
                 know; {} is started with its own",
                kind.name()
            ));
        }
        return Ok(agent::accounts::AcpOwn::default());
    }
    let egress = proxy::parse_places(&text.egress).map_err(|why| format!("egress: {why}"))?;
    let sign_in_file = match text.login_file.as_str() {
        "" => None,
        file => Some(agent::accounts::sign_in_file(
            file, user_home, data, projects,
        )?),
    };
    Ok(agent::accounts::AcpOwn {
        args: text.args.split_whitespace().map(str::to_string).collect(),
        egress,
        sign_in_file,
    })
}

/// Refuses an account whose login folder meets one of `projects`, the project folders a running Workroom knows
/// (its database's), besides those of the file that [`accounts_of`] looks at: a login is kept outside every project,
/// where git would take the sign-in into a commit and a task's work copy would show it to the agent. The same holds
/// for every sign-in file of `agents`: each account's, the one set by hand (`agent.login_file`, for every project or
/// one), and each kind's default one in the home folder.
pub fn logins_outside(agents: &Agents, projects: &[PathBuf]) -> Result<(), String> {
    let accounts = &agents.accounts;
    login_dirs_outside(accounts, projects)?;
    sign_in_files_outside(agents, projects)
}

/// No account's login folder meets a project.
fn login_dirs_outside(accounts: &[Account], projects: &[PathBuf]) -> Result<(), String> {
    for account in accounts {
        let Some(login) = &account.login_dir else {
            continue;
        };
        if let Some(project) = projects
            .iter()
            .find(|p| agent::accounts::folders_meet(login, p))
        {
            return Err(format!(
                "[{ACCOUNTS}.{}]: its login folder {} meets the project {}; a login is kept outside every project",
                account.id,
                login.display(),
                project.display()
            ));
        }
    }
    Ok(())
}

/// No sign-in file (an account's, one set by hand, each kind's default one) lies in a project.
fn sign_in_files_outside(agents: &Agents, projects: &[PathBuf]) -> Result<(), String> {
    let accounts = &agents.accounts;
    let mut files: Vec<PathBuf> = accounts.iter().filter_map(Account::login_file).collect();
    files.extend(
        std::iter::once(&agents.every)
            .chain(agents.projects.values())
            .chain(agents.choices.values())
            .filter_map(|a| a.login_file.clone()),
    );
    if let Some(home) = &agents.every.user_home {
        files.extend(
            AgentKind::ALL
                .iter()
                .filter_map(|k| k.sign_in())
                .map(|f| home.join(f)),
        );
    }
    for file in &files {
        if let Some(project) = projects
            .iter()
            .find(|p| agent::accounts::folders_meet(file, p))
        {
            return Err(format!(
                "the sign-in file {} lies in the project {}; a sign-in is kept outside every project, where git \
                 would take it into a commit",
                file.display(),
                project.display()
            ));
        }
    }
    Ok(())
}

/// Takes out of `agents` every account whose login folder meets one of `projects`, and says why, in words for the
/// person; none when no account does. For a Workroom that starts with such an account (a project added before the
/// rule, say): it starts, so the person can move the login or remove the account, and no task runs as that account
/// meanwhile, as none runs as an account that is gone. The file is left as it is.
pub fn without_logins_in(agents: &mut Agents, projects: &[PathBuf]) -> Option<String> {
    let bad: Vec<(String, String)> = agents
        .accounts
        .iter()
        .filter_map(|a| {
            login_dirs_outside(std::slice::from_ref(a), projects)
                .err()
                .map(|why| (a.id.clone(), why))
        })
        .collect();
    if bad.is_empty() {
        return None;
    }
    let ids: Vec<&str> = bad.iter().map(|(id, _)| id.as_str()).collect();
    agents.accounts.retain(|a| !ids.contains(&a.id.as_str()));
    agents
        .choices
        .retain(|(_, id), _| !ids.contains(&id.as_str()));
    Some(format!(
        "An account is not used: {}. Until its login is moved out of the project, or the account is removed, no task \
         runs as {}.",
        bad.iter()
            .map(|(_, why)| why.as_str())
            .collect::<Vec<_>>()
            .join("; "),
        ids.join(", ")
    ))
}

/// A local-model account's server, from `base_url` and `model` of its table: none when neither is written.
///
/// Only an account of Claude Code or Hermes Agent can have one for now. It has no sign-in, so a `login_dir` beside it
/// is refused: a program given both a sign-in and a server of the person's own would send one to the other. `model`
/// is needed with it, and means nothing without it. `context_tokens` is for such an account only: how many tokens its model takes.
pub(super) fn account_server(
    kind: AgentKind,
    text: &AccountText,
) -> Result<Option<agent::server::ModelServer>, String> {
    if !text.api.is_empty() || !text.key_header.is_empty() {
        let server = key_account_server(kind, text)?;
        if !text.context_tokens.is_empty() {
            return Err(
                "context_tokens is for a local-model account (base_url and model, with no key): an account with \
                 an API key is not given one"
                    .into(),
            );
        }
        return Ok(Some(server));
    }
    if text.base_url.is_empty() {
        return if !text.model.is_empty() {
            Err("model is the model of a local-model account, which also needs base_url (the server's address)".into())
        } else if !text.context_tokens.is_empty() {
            Err(
                "context_tokens is how many tokens the model of a local-model account takes, which also needs \
                 base_url (the server's address) and model: an account with a sign-in runs its maker's models, \
                 whose size the program knows"
                    .into(),
            )
        } else {
            Ok(None)
        };
    }
    if !kind.takes("server") {
        let served: Vec<String> = AgentKind::ALL
            .into_iter()
            .filter(|k| k.takes("server"))
            .map(|k| format!("{} (kind = \"{}\")", k.name(), k.word()))
            .collect();
        return Err(format!(
            "base_url is for an account of {}, the programs Workroom points at a model server of your own for now; \
             {} is not",
            served.join(" or "),
            kind.name()
        ));
    }
    if !text.login_dir.is_empty() {
        return Err(
            "an account has login_dir (a sign-in) or base_url (a model server of your own with no sign-in), not \
             both: a sign-in is never sent to another server"
                .into(),
        );
    }
    if text.model.is_empty() {
        return Err(
            "a local-model account needs model: the model's name as its server knows it".into(),
        );
    }
    let mut server = agent::server::ModelServer::parse(&text.base_url, &text.model)?;
    if !text.context_tokens.is_empty() {
        server.context_tokens = Some(agent::server::context_tokens_ok(&text.context_tokens)?);
    }
    Ok(Some(server))
}

/// The tools (MCP servers) of the file, each checked (`agent::mcp::McpServer::parse`): one of a program and a
/// remote server, nothing in it that looks like a key, and a program given by its path lying where an agent may be
/// shown a file (`agent::entry::mcp_program_place`): not among private files, and not at any account's sign-in
/// (`kept`). Whether the program is there is looked at when a task that uses the tool starts: a tool that is not
/// installed yet does not stop the settings.
pub fn mcp_of(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
    kept: &[PathBuf],
) -> Result<Vec<McpServer>, String> {
    let mut out = Vec::new();
    for id in settings.mcp_ids() {
        let at = |why: String| format!("[{MCP}.{id}]: {why}");
        let text = settings.mcp_text(&id).unwrap_or_default();
        let server =
            McpServer::parse(&id, &text.command, &text.args, &text.env, &text.url).map_err(at)?;
        if text.command.starts_with('/') {
            let login_file = settings
                .var("WORKROOM_AGENT_LOGIN_FILE")
                .filter(|f| !f.is_empty() && f != "none")
                .map(PathBuf::from);
            agent::entry::mcp_program_place(
                &text.command,
                user_home,
                data,
                login_file.as_deref(),
                kept,
            )
            .map_err(at)?;
        }
        out.push(server);
    }
    Ok(out)
}

/// A key account's place, from `api`, or `base_url` with `key_header`, of its table.
///
/// The program that speaks the provider's API runs it: for now every row of the table of providers, and every
/// gateway, is Claude Code's. It has no sign-in beside the key: a program given both would send one where the
/// other belongs.
pub(super) fn key_account_server(
    kind: AgentKind,
    text: &AccountText,
) -> Result<agent::server::ModelServer, String> {
    let server = agent::server::ModelServer::keyed(
        &text.api,
        &text.base_url,
        &text.key_header,
        &text.model,
    )?;
    let wanted = agent::server::APIS
        .iter()
        .find(|a| Some(a.word) == server.key.as_ref().and_then(|k| k.api))
        .map_or(AgentKind::Claude, |a| a.kind);
    if kind != wanted {
        return Err(format!(
            "an account with a key for {} is an account of {} (kind = \"{}\"), the program that speaks its \
             API; {} is not",
            server.place(),
            wanted.name(),
            wanted.word(),
            kind.name()
        ));
    }
    if !text.login_dir.is_empty() {
        return Err(
            "an account has login_dir (a sign-in) or a key (api, or base_url with key_header), not both: a \
             sign-in is never sent beside a key"
                .into(),
        );
    }
    Ok(server)
}

/// What no agent is shown as a tool folder, whichever login it runs with: every account's login folder and sign-in
/// file, and the sign-in file set for every project (`agent.login_file`).
pub fn kept_places(accounts: &[Account], every: &dyn Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = accounts.iter().flat_map(Account::kept).collect();
    if let Some(file) = every("WORKROOM_AGENT_LOGIN_FILE").filter(|f| !f.is_empty() && f != "none")
    {
        out.push(PathBuf::from(file));
    }
    out
}

/// Every agent as the settings say: the one every project has, each project's own, and what each project sets of its
/// own. Workroom reads them when it starts and again whenever the settings file changes, so a change is used from the
/// next turn of an agent without a restart.
#[derive(Debug, Clone)]
pub struct Agents {
    pub every: AgentEntry,
    pub projects: BTreeMap<String, AgentEntry>,
    pub own: BTreeMap<String, Vec<(&'static str, String)>>,
    /// The agents a person may choose for a task in place of the one its project runs (`agent.kinds`): kinds, and
    /// accounts by their id.
    pub choices: TaskAgents,
    /// The accounts of the settings file, whether or not `agent.kinds` offers them for a task.
    pub accounts: Vec<Account>,
    /// What `agent.kinds` names that is left out because its program is not found, in words for the person.
    pub left_out: Vec<String>,
    /// The organization of each project that is not in the built-in one, by the project's folder.
    pub orgs: BTreeMap<String, String>,
    /// The workflow each project names for its new tasks, by the project's folder.
    pub workflows: BTreeMap<String, String>,
    /// The budgets of the settings file (`budgets/`).
    pub budgets: Vec<Budget>,
    /// The word schedules name each project by, by the project's folder.
    pub intakes: BTreeMap<String, String>,
    /// The webhooks, by their id.
    pub hooks: BTreeMap<String, HookText>,
    /// `intake.schedules` is on; `intake.hooks_start` is run.
    pub schedules_on: bool,
    pub hooks_run: bool,
    /// `messages.reach`: `project`, `family` or `off`.
    pub messages_reach: &'static str,
    /// `agent.quiet_minutes`, in seconds: how long a turn may go without a line from its agent; 0 for never.
    pub quiet_secs: u64,
    /// `agent.warm_minutes`, in seconds: how long an agent's program is kept ready after its turn; 0 for not at all.
    pub warm_secs: u64,
    /// `backup.keep`: how many daily backups are kept; 0 makes none.
    pub backup_keep: usize,
    /// The accounts an item moves along when its account reaches its usage limit ([`FALLBACK`]).
    pub fallback: Vec<String>,
    /// The tools (MCP servers) of the settings file, which a named agent names by their ids.
    pub mcp: Vec<McpServer>,
    /// The settings say the agent's sign-in file is none (`agent.login_file`, or WORKROOM_AGENT_LOGIN_FILE): a
    /// person who set it meant it (an agent on a model server of their own, or with an API key, needs none). This
    /// is not the same as no sign-in file being found, which "Before you start" says apart.
    pub sign_in_none: bool,
    /// `agent.default`: what new work runs as when nobody chooses; empty for what each project runs.
    pub default: String,
}

impl Agents {
    pub fn of(
        settings: &Settings,
        user_home: Option<&Path>,
        data: &Path,
    ) -> Result<Agents, String> {
        let accounts = accounts_of(settings, user_home, data, &[])?;
        let kept = kept_places(&accounts, &|name| settings.var(name));
        let every =
            agent::entry::agent_from_lookup(user_home, data, &|name| settings.var(name), &kept)?;
        let projects = project_agents(settings, user_home, data)?;
        let own = settings
            .project_dirs()
            .into_iter()
            .map(|dir| {
                let values = settings.project_values(&dir);
                (dir, values)
            })
            .collect();
        let (choices, left_out) = task_agents(settings, user_home, data)?;
        let orgs = settings.project_orgs();
        let mcp = mcp_of(settings, user_home, data, &kept)?;
        // As `agent::entry` reads it: the word `none`, and an empty word, both leave the agent with no sign-in file.
        let sign_in_none = settings
            .var("WORKROOM_AGENT_LOGIN_FILE")
            .is_some_and(|s| s == "none" || s.is_empty());
        let default = settings.agent_default().unwrap_or_default();
        Ok(Agents {
            default,
            sign_in_none,
            budgets: settings.budgets()?,
            mcp,
            workflows: settings.project_workflows(),
            intakes: settings.project_intakes(),
            hooks: settings.hooks(),
            schedules_on: settings.schedules_on(),
            hooks_run: settings.hooks_run(),
            messages_reach: settings.messages_reach(),
            quiet_secs: settings.quiet_secs(),
            warm_secs: settings.warm_secs(),
            backup_keep: settings.backup_keep(),
            fallback: settings.fallback(),
            orgs,
            every,
            projects,
            own,
            choices,
            accounts,
            left_out,
        })
    }

    /// The agents a person may choose for a task on the project in `dir`: the one the project runs first, then the
    /// others `agent.kinds` names, each built with the project's settings.
    pub fn offered(&self, dir: &str) -> Vec<&AgentEntry> {
        let key = if self.projects.contains_key(dir) {
            dir
        } else {
            ""
        };
        let mut out = vec![self.for_dir(dir)];
        out.extend(
            self.choices
                .iter()
                .filter(|((d, _), _)| d == key)
                .map(|(_, a)| a),
        );
        out
    }

    /// The agent named by a kind's word or by an account's id, as offered for a task on the project in `dir`. The
    /// empty word is the project's own. A name that is not offered gives none: never another login of the same kind.
    pub fn of_kind(&self, dir: &str, kind: &str) -> Option<&AgentEntry> {
        if kind.is_empty() {
            return Some(self.for_dir(dir));
        }
        self.offered(dir).into_iter().find(|a| a.id == kind)
    }

    /// The word a task on the project in `dir` runs as when nobody chooses, for what shows it: [`Agents::default_for`],
    /// with the project's own (the empty word) where that refuses.
    pub fn default_word(&self, dir: &str) -> String {
        self.default_for(dir).unwrap_or_default()
    }

    /// The word a task on the project in `dir` runs as when nobody chooses: the empty word, the project's own, when
    /// `agent.default` is empty, names what the project runs, or the project sets its own `agent.kind` (a project's
    /// own setting wins over the one of every project, as everywhere else); else `agent.default`, where it is offered
    /// there. Where it is not (its program is not found now, or the project's own `agent.kinds` leaves it out), why,
    /// in words for the person: the work is not given the project's own login instead, which may be a paid sign-in
    /// the person kept from work nobody pointed at it.
    pub fn default_for(&self, dir: &str) -> Result<String, String> {
        if self.default.is_empty() {
            return Ok(String::new());
        }
        let own_kind = self.own.get(dir).is_some_and(|values| {
            values
                .iter()
                .any(|(k, v)| *k == "agent.kind" && !v.is_empty())
        });
        if own_kind {
            return Ok(String::new());
        }
        let offered = self.offered(dir);
        if offered.first().is_some_and(|a| a.id == self.default) {
            return Ok(String::new());
        }
        if offered.iter().any(|a| a.id == self.default) {
            return Ok(self.default.clone());
        }
        Err(format!(
            "new work runs as {} (agent.default), which is not offered {} now (its program is not found, or \
             agent.kinds leaves it out), so it is not started as another: choose who runs it, or set agent.default to \
             one that is offered",
            self.default,
            if self.projects.contains_key(dir) {
                "for this project"
            } else {
                "here"
            },
        ))
    }

    /// The account an agent runs as, when it is one of the file's.
    pub fn account(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    /// An offered agent's name for a person: the account's, or the program's.
    pub fn name_of(&self, agent: &AgentEntry) -> String {
        self.account(&agent.id)
            .map(Account::name)
            .unwrap_or_else(|| agent.kind.name().to_string())
    }

    /// The organization the project in `dir` belongs to.
    pub fn org_of(&self, dir: &str) -> &str {
        self.orgs
            .get(dir)
            .map_or(crate::orgs::DEFAULT, String::as_str)
    }

    /// The agent for work on the project in `dir`: with the project's own settings, when it has some.
    pub fn for_dir(&self, dir: &str) -> &AgentEntry {
        self.projects.get(dir).unwrap_or(&self.every)
    }
}

/// The agent for each project that has settings of its own, as `start` runs it: the project's values in place of the
/// ones every other project gets.
pub fn project_agents(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
) -> Result<BTreeMap<String, AgentEntry>, String> {
    let accounts = accounts_of(settings, user_home, data, &[])?;
    let kept = kept_places(&accounts, &|name| settings.var(name));
    let mut out = BTreeMap::new();
    for dir in settings.project_dirs() {
        let agent = agent::entry::agent_from_lookup(
            user_home,
            data,
            &|name| settings.project_var(&dir, name),
            &kept,
        )
        .map_err(|why| format!("in the settings of the project {dir}: {why}"))?;
        out.insert(dir, agent);
    }
    Ok(out)
}

/// One name of `agent.kinds`: a kind, which is that kind's own default login, or an account of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chosen {
    Kind(AgentKind),
    Account(Box<Account>),
}

/// What a person may choose for a task besides the agent its project runs (`agent.kinds`), each once: kinds by their
/// word and accounts by their id. `acp` is not one: it needs a program of its own, which is set for `agent.kind` or
/// in an account. A word that is neither is refused, not skipped: a task must not quietly lose an agent to a typo.
pub fn chosen(
    every: &dyn Fn(&str) -> Option<String>,
    accounts: &[Account],
) -> Result<Vec<Chosen>, String> {
    let mut out = Vec::new();
    for word in every("WORKROOM_AGENT_KINDS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|w| !w.is_empty())
    {
        let one = match accounts.iter().find(|a| a.id == word) {
            Some(account) => Chosen::Account(Box::new(account.clone())),
            None => {
                let kind = AgentKind::parse(Some(word)).map_err(|why| {
                    format!(
                        "agent.kinds: {}, or the id of an account in [{ACCOUNTS}]",
                        why.trim_start_matches("agent.kind ")
                    )
                })?;
                if kind == AgentKind::Acp {
                    return Err(
                        "agent.kinds: acp needs a program of its own, so it can only be agent.kind or an account"
                            .into(),
                    );
                }
                if kind.needs_model_server() {
                    return Err(format!(
                        "agent.kinds: {} runs on a model server of your own, so it is named by an account \
                         (kind = \"{}\", with base_url and model)",
                        kind.name(),
                        kind.word()
                    ));
                }
                Chosen::Kind(kind)
            }
        };
        if !out.contains(&one) {
            out.push(one);
        }
    }
    Ok(out)
}

/// The value of a setting for an agent that runs as `account`, chosen for a task: the account's own program and
/// sign-in file where it names them, and for the rest what an agent of its kind gets ([`value_for_kind`]): the
/// kind's network list and words, and the project's tool folders, folders shown and rules. An account of an open ACP
/// agent (`acp`) is another program than the one `agent.kind = "acp"` sets these for, and gets no sign-in file, no
/// words and no network list. An account with a login
/// folder is given that folder's sign-in file and no other, whether or not the file is there.
pub fn value_for_account(
    account: &Account,
    name: &str,
    base: &dyn Fn(&str) -> Option<String>,
    every: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    match name {
        // A local-model account has no sign-in and its own network list, whatever is set for its kind
        // (`AgentEntry::with_server` holds the same for the entry that is built).
        "WORKROOM_AGENT_LOGIN_FILE" if account.server.is_some() => Some("none".into()),
        agent::entry::MODEL_SERVER_VAR
            if account.server.as_ref().is_some_and(|s| s.key.is_none()) =>
        {
            Some("1".into())
        }
        "WORKROOM_AGENT_EGRESS" if account.server.is_some() => Some(
            account
                .server
                .iter()
                .flat_map(|s| s.tunnels())
                .map(|(h, p)| format!("{h}:{p}"))
                .collect::<Vec<_>>()
                .join(","),
        ),
        // An open ACP agent's account is a program of its own, a named profile. The words, sign-in file and network
        // list set for `agent.kind = "acp"` are another program's, so it is given none of them: only what the account
        // names itself (`args`, `egress`, `login_file`), and nothing where it names nothing.
        "WORKROOM_AGENT_LOGIN_FILE" if account.kind == AgentKind::Acp => Some(
            account
                .acp
                .sign_in_file
                .as_ref()
                .map_or("none".into(), |f| f.to_string_lossy().into_owned()),
        ),
        "WORKROOM_AGENT_ARGS" if account.kind == AgentKind::Acp => Some(account.acp.args.join(" ")),
        "WORKROOM_AGENT_EGRESS" if account.kind == AgentKind::Acp => Some(
            account
                .acp
                .egress
                .iter()
                .map(|(h, p)| format!("{h}:{p}"))
                .collect::<Vec<_>>()
                .join(","),
        ),
        "WORKROOM_AGENT_PROGRAM" if account.program.is_some() => account.program.clone(),
        "WORKROOM_AGENT_LOGIN_FILE" if account.login_dir.is_some() => account
            .login_file()
            .map(|f| f.to_string_lossy().into_owned()),
        _ => value_for_kind(account.kind, name, base, every),
    }
}

/// The value of a setting for an agent of `kind` chosen for a task, where `base` gives the values of the agent its
/// project runs and `every` those of every project. The program, its words, its sign-in and its network list are set
/// for one kind of agent: another kind takes none of them, so it gets that kind's own, unless the settings of every
/// project are for that kind. The rest (tool folders, folders shown, rules) are the project's, whichever kind runs.
pub fn value_for_kind(
    kind: AgentKind,
    name: &str,
    base: &dyn Fn(&str) -> Option<String>,
    every: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    if name == "WORKROOM_AGENT_KIND" {
        return Some(kind.word().into());
    }
    if FOLLOW_THE_KIND.contains(&name) {
        let of = |var: &dyn Fn(&str) -> Option<String>| {
            AgentKind::parse(var("WORKROOM_AGENT_KIND").as_deref()).ok()
        };
        return if of(base) == Some(kind) {
            base(name)
        } else if of(every) == Some(kind) {
            every(name)
        } else {
            None
        };
    }
    base(name)
}

/// The agents a person may choose for a task in place of the one its project runs: by the project's folder (`""` for
/// the projects with no settings of their own), then the kind's word or the account's id, which is the entry's `id`.
/// A kind the project runs anyway is not in it.
pub type TaskAgents = BTreeMap<(String, String), AgentEntry>;

/// The agents a person may choose for a task, and what `agent.kinds` names that is left out: a kind whose program is not
/// found (`found` says whether one is), with words for the person. A missing program does not stop the start: its kind
/// is simply not offered, nor named in "Before you start", until it is installed and Workroom starts again. Any other
/// fault in the settings of a kind still does.
pub(super) fn agents_to_choose(
    user_home: Option<&Path>,
    data: &Path,
    every: &dyn Fn(&str) -> Option<String>,
    settings: &Settings,
    accounts: &[Account],
    found: &dyn Fn(&str) -> bool,
) -> Result<(TaskAgents, Vec<String>), String> {
    let kinds = chosen(every, accounts)?;
    let kept = kept_places(accounts, every);
    let mut out = BTreeMap::new();
    let mut left_out: Vec<String> = Vec::new();
    if kinds.is_empty() {
        return Ok((out, left_out));
    }
    let mut dirs = vec![String::new()];
    dirs.extend(settings.project_dirs());
    for dir in dirs {
        let base = |name: &str| {
            if dir.is_empty() {
                every(name)
            } else {
                settings.project_var_with(&dir, name, every)
            }
        };
        let own = AgentKind::parse(base("WORKROOM_AGENT_KIND").as_deref())?;
        for one in &kinds {
            let (kind, id, name) = match one {
                // The project's own kind is its own agent already.
                Chosen::Kind(kind) if *kind == own => continue,
                Chosen::Kind(kind) => (*kind, kind.word().to_string(), kind.name().to_string()),
                Chosen::Account(a) => (a.kind, a.id.clone(), a.name()),
            };
            let lookup = |name: &str| match one {
                Chosen::Kind(kind) => value_for_kind(*kind, name, &base, every),
                Chosen::Account(a) => value_for_account(a, name, &base, every),
            };
            let program = lookup("WORKROOM_AGENT_PROGRAM")
                .filter(|p| !p.is_empty())
                .or_else(|| kind.program().map(str::to_string))
                .unwrap_or_default();
            if !found(&program) {
                let why = format!(
                    "agent.kinds names {id}, but its program `{program}` was not found: tasks are not offered {name} \
                     until it is installed and Workroom starts again"
                );
                if !left_out.contains(&why) {
                    left_out.push(why);
                }
                continue;
            }
            let found = agent::entry::agent_from_lookup(user_home, data, &lookup, &kept);
            // An install of Hermes Agent that cannot be used (gone, half updated, or with a key file among what would
            // be shown) is left out with why, as a program that is not found is: it is not the settings' fault, and
            // it does not stop every other agent.
            if let Err(why) = &found {
                if let Some(problem) = why.strip_prefix(agent::entry::HERMES_INSTALL_PROBLEM) {
                    let why = format!(
                        "agent.kinds names {id}, but Hermes Agent's install cannot be used: {problem}. Tasks are not \
                         offered {name} until it is put right and Workroom starts again or its settings change"
                    );
                    if !left_out.contains(&why) {
                        left_out.push(why);
                    }
                    continue;
                }
            }
            let mut agent = found.map_err(|why| {
                let place = if dir.is_empty() {
                    String::new()
                } else {
                    format!(" in the settings of the project {dir}")
                };
                format!("agent.kinds names {id}{place}: {why}")
            })?;
            // An account's agent is named by the account: its sessions, its record entries and its task.
            agent.id = id.clone();
            if let Chosen::Account(a) = one {
                if let Some(server) = &a.server {
                    agent = agent.with_server(server.clone());
                }
            }
            out.insert((dir.clone(), id), agent);
        }
    }
    Ok((out, left_out))
}

/// The agents a person may choose for a task, as `start` runs them, and the words for each kind left out because its
/// program is not found.
pub fn task_agents(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
) -> Result<(TaskAgents, Vec<String>), String> {
    let accounts = accounts_of(settings, user_home, data, &[])?;
    agents_to_choose(
        user_home,
        data,
        &|name| settings.var(name),
        settings,
        &accounts,
        &|program| agent::entry::find_program(program).is_some(),
    )
}
