//! The agent programs Workroom knows by name, and what each needs: how it is spoken to, where it is found, the places
//! on the network it needs, and where its own sign-in is kept.
//!
//! Claude Code is driven through its own command-line stream. Every other agent is driven through the
//! [Agent Client Protocol](https://agentclientprotocol.com), version 1, which the agent program speaks itself: Workroom
//! starts the unmodified program in its ACP mode and talks to it over its standard input and output. A program that is
//! not named here can still be used as `acp`, with its program and arguments given.
//!
//! What is written here was read from each program's own documentation and help, and from its answer to an ACP
//! `initialize`. No turn of a real model has run through Workroom with any of them but Claude Code: see
//! `docs/agents.md`.

/// How Workroom speaks to an agent program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    /// Claude Code's own stream: `claude -p --input-format stream-json --output-format stream-json`.
    ClaudeStream,
    /// The Agent Client Protocol, version 1: JSON-RPC 2.0, one message per line, over standard input and output.
    Acp,
}

/// An agent program Workroom knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentKind {
    /// Anthropic's Claude Code.
    Claude,
    /// Google's Antigravity CLI, `agy`, in its ACP mode (`agy acp`). It runs Gemini models among others.
    Antigravity,
    /// GitHub's Copilot CLI, in its ACP mode (`copilot --acp --stdio`).
    Copilot,
    /// Nous Research's Hermes Agent, version 1.0 or later, in its ACP mode (`hermes acp`). Workroom runs it on a model
    /// server of the person's own (a local-model account), and starts its install's own Python as Hermes' documented
    /// sandbox launch does (`hermes.rs`).
    Hermes,
    /// Any other program that speaks ACP itself. Its program and arguments are given in the settings.
    Acp,
}

impl AgentKind {
    pub const ALL: [AgentKind; 5] = [
        AgentKind::Claude,
        AgentKind::Antigravity,
        AgentKind::Copilot,
        AgentKind::Hermes,
        AgentKind::Acp,
    ];

    /// The kind whose word `id` is, when that word names an agent of its own with no account: the program's own
    /// default login (Claude Code, Antigravity CLI, Copilot CLI) or the settings' `agent.kind` (`acp`). Such a word
    /// is no account's id. A kind that runs only on a model server of the person's own (Hermes Agent) has no such
    /// agent, so its word is free for an account, as it was before Workroom knew the kind.
    pub fn of_default_login(id: &str) -> Option<AgentKind> {
        AgentKind::ALL
            .into_iter()
            .find(|k| k.word() == id && !k.needs_model_server())
    }

    /// The kind's word in the settings (`agent.kind`).
    pub fn word(self) -> &'static str {
        match self {
            AgentKind::Claude => "claude",
            AgentKind::Antigravity => "antigravity",
            AgentKind::Copilot => "copilot",
            AgentKind::Hermes => "hermes",
            AgentKind::Acp => "acp",
        }
    }

    /// The kind from its word. Unset or empty is Claude Code, as before there were kinds.
    pub fn parse(text: Option<&str>) -> Result<AgentKind, String> {
        let text = text.map(str::trim).unwrap_or("");
        if text.is_empty() {
            return Ok(AgentKind::Claude);
        }
        AgentKind::ALL
            .into_iter()
            .find(|k| k.word() == text)
            .ok_or_else(|| {
                let words: Vec<&str> = AgentKind::ALL.iter().map(|k| k.word()).collect();
                format!("agent.kind is one of {} (got {text:?})", words.join(", "))
            })
    }

    /// The program's name, for a person.
    pub fn name(self) -> &'static str {
        match self {
            AgentKind::Claude => "Claude Code",
            AgentKind::Antigravity => "Antigravity CLI",
            AgentKind::Copilot => "GitHub Copilot CLI",
            AgentKind::Hermes => "Hermes Agent",
            AgentKind::Acp => "an ACP agent",
        }
    }

    pub fn protocol(self) -> Protocol {
        match self {
            AgentKind::Claude => Protocol::ClaudeStream,
            _ => Protocol::Acp,
        }
    }

    /// The program's usual name on PATH. `acp` has none: its program must be given.
    pub fn program(self) -> Option<&'static str> {
        match self {
            AgentKind::Claude => Some("claude"),
            AgentKind::Antigravity => Some("agy"),
            AgentKind::Copilot => Some("copilot"),
            AgentKind::Hermes => Some("hermes"),
            AgentKind::Acp => None,
        }
    }

    /// Does the program run only as an account with a model server of the person's own (`base_url` and `model`)?
    /// Hermes Agent does: the sign-ins and keys it keeps for its providers (in `~/.hermes`) are never shown to it in
    /// the sandbox, so without a server of the person's own it would have no model.
    pub fn needs_model_server(self) -> bool {
        self == AgentKind::Hermes
    }

    /// How an account of this kind reaches its model, in the words the API and the page use: `signin`, a login the
    /// program keeps itself; `key`, an API key Workroom keeps ([`crate::server::APIS`], or a gateway of the person's
    /// own); `server`, a model server of the person's own (`base_url`). A kind's default login is a `signin`.
    pub fn ways(self) -> &'static [&'static str] {
        match self {
            AgentKind::Claude => &["signin", "key", "server"],
            AgentKind::Antigravity | AgentKind::Copilot | AgentKind::Acp => &["signin"],
            AgentKind::Hermes => &["server"],
        }
    }

    /// Can an account of it reach its model this way (one of [`AgentKind::ways`])?
    pub fn takes(self, way: &str) -> bool {
        self.ways().contains(&way)
    }

    /// Can a second login of it be kept in a folder of its own (`login_dir`)? Only where the program has a variable
    /// that moves its folder ([`AgentKind::login_dir_var`]).
    pub fn movable_login(self) -> bool {
        self.login_dir_var().is_some()
    }

    /// The words that start the program in its ACP mode, after the program itself. `agent.args` replaces them.
    pub fn acp_args(self) -> &'static [&'static str] {
        match self {
            AgentKind::Claude | AgentKind::Acp => &[],
            // One agent per program, with Workroom's sandbox around it: the program's own sandbox would need
            // namespaces the fence does not give it.
            AgentKind::Antigravity => &["acp", "--disable-telemetry"],
            AgentKind::Copilot => &["--acp", "--stdio", "--no-auto-update"],
            // What the person would type. Workroom does not run the launcher in the sandbox: it starts the install's
            // Python with Hermes' own start-up and these words after it (`hermes::Install::args`).
            AgentKind::Hermes => &["acp"],
        }
    }

    /// The places the program needs on the network, when `agent.egress` is not set. Each is `host:port`; the proxy
    /// matches whole host names only. A place that is missing shows in the page's count of refused places.
    pub fn egress(self) -> &'static [(&'static str, u16)] {
        match self {
            AgentKind::Claude => &[("api.anthropic.com", 443)],
            // The model service (the program's default `--cloud_code_endpoint`), a second service it calls, and the
            // renewal of its Google sign-in. Seen in the program's own logs (1.5.20); its telemetry host is left out.
            AgentKind::Antigravity => &[
                ("daily-cloudcode-pa.googleapis.com", 443),
                ("aicode.googleapis.com", 443),
                ("oauth2.googleapis.com", 443),
            ],
            // GitHub's API for the account, and the Copilot API of an individual plan. A business or enterprise plan
            // adds its own (api.business.githubcopilot.com, api.enterprise.githubcopilot.com).
            AgentKind::Copilot => &[
                ("api.github.com", 443),
                ("api.githubcopilot.com", 443),
                ("api.individual.githubcopilot.com", 443),
            ],
            // None: its model is the account's own server, which is the whole of its network.
            AgentKind::Hermes => &[],
            AgentKind::Acp => &[],
        }
    }

    /// Where the program keeps its sign-in, relative to the person's home folder, when it is one file. The file is
    /// bound read-only into the sandbox, and a link to it is put at the same place in the agent's own home folder
    /// there. Workroom does not open it, but for Copilot CLI's, whose shape alone says whether it is signed in
    /// (`workroom/src/engine/copilot_login.rs`).
    pub fn sign_in(self) -> Option<&'static str> {
        match self {
            AgentKind::Claude => Some(".claude/.credentials.json"),
            // Where the program keeps its Google sign-in when the machine has no keyring (1.5.20).
            AgentKind::Antigravity => Some(".gemini/antigravity-cli/antigravity-oauth-token"),
            // `copilot login` keeps the token in this file when the machine has no keyring. The file also holds state
            // the program writes; the link to the read-only file is put back before every turn.
            AgentKind::Copilot => Some(".copilot/config.json"),
            // Its provider sign-ins and keys (`~/.hermes/auth.json`, `~/.hermes/.env`) are never shown to it.
            AgentKind::Hermes | AgentKind::Acp => None,
        }
    }

    /// The variable that moves the program's own folder, and its sign-in with it, for a program that has one. A
    /// second login of the same program on one machine is a second such folder (`accounts.rs`). Claude Code reads
    /// `CLAUDE_CONFIG_DIR`; Copilot CLI reads `COPILOT_HOME`. Antigravity CLI has no such setting, so it has the one
    /// login of its default place.
    pub fn login_dir_var(self) -> Option<&'static str> {
        match self {
            AgentKind::Claude => Some("CLAUDE_CONFIG_DIR"),
            AgentKind::Copilot => Some("COPILOT_HOME"),
            AgentKind::Antigravity | AgentKind::Hermes | AgentKind::Acp => None,
        }
    }

    /// The sign-in file's name in the program's own folder, and that folder's usual place in the person's home
    /// folder: the two parts of [`AgentKind::sign_in`], for a program whose folder can be moved.
    pub fn login_dir_file(self) -> Option<(&'static str, &'static str)> {
        match self {
            AgentKind::Claude => Some((".claude", ".credentials.json")),
            // The token is in this file only when the machine has no keyring for it.
            AgentKind::Copilot => Some((".copilot", "config.json")),
            AgentKind::Antigravity | AgentKind::Hermes | AgentKind::Acp => None,
        }
    }

    /// Settings files in the agent's own home folder that can widen what it does without asking. Workroom puts none
    /// there, so one that is there before a turn was written from inside the sandbox: it is removed, and nothing it
    /// says is used.
    pub fn own_settings(self) -> &'static [&'static str] {
        match self {
            AgentKind::Claude => &["settings.json", "settings.local.json"],
            AgentKind::Antigravity => &[
                ".gemini/antigravity-cli/settings.json",
                ".gemini/config/hooks.json",
                // Its own list of MCP servers for every project: the servers a task is given come from Workroom.
                ".gemini/config/mcp_config.json",
            ],
            AgentKind::Copilot => &[".copilot/settings.json", ".copilot/mcp-config.json"],
            // Its own folder there (`HERMES_HOME`). What Workroom sets for it (model, approvals) is in its managed
            // settings, which the sandbox cannot write and which win over these (`hermes.rs`).
            AgentKind::Hermes => &[".hermes/config.yaml", ".hermes/.env", ".hermes/auth.json"],
            AgentKind::Acp => &[],
        }
    }

    /// Settings files a project can hold that this program reads from its working folder. One the agent wrote shows
    /// in the diff, and the person is told: their own run of the program in that repository would load it.
    pub fn project_settings(self) -> &'static [&'static str] {
        match self {
            AgentKind::Claude => &[".claude/settings"],
            AgentKind::Antigravity => &[".agents/", ".gemini/"],
            AgentKind::Copilot => &[".github/copilot/", ".claude/settings"],
            // Instructions it reads from the nearest of these up to the repository's root.
            AgentKind::Hermes => &[".hermes.md", "HERMES.md", ".hermes/"],
            AgentKind::Acp => &[],
        }
    }

    /// Variables the program is started with, besides what the fence sets: each turns off something that would
    /// reach for the network or change the program by itself.
    pub fn env(self) -> &'static [(&'static str, &'static str)] {
        match self {
            AgentKind::Claude => &[
                ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
                ("DISABLE_TELEMETRY", "1"),
                ("DISABLE_ERROR_REPORTING", "1"),
                ("DISABLE_AUTOUPDATER", "1"),
            ],
            AgentKind::Antigravity => &[],
            AgentKind::Copilot => &[
                ("COPILOT_AUTO_UPDATE", "false"),
                // The program would run `bash -l` once to read a login shell's variables; there is no such profile
                // in the sandbox, and nothing of the person's should be read.
                ("COPILOT_DISABLE_LOGIN_SHELL_ENV", "1"),
            ],
            // Its install is read-only in the sandbox: no compiled files are written beside its code.
            AgentKind::Hermes => &[("PYTHONDONTWRITEBYTECODE", "1")],
            AgentKind::Acp => &[],
        }
    }

    /// Is the whole reply of a turn an error the program sent as its words? Copilot CLI sends a failed request to its
    /// model service (a used-up quota, a refused request) as an ordinary reply, one line led by `Error: `, and ends
    /// the prompt as if it had answered (seen with 1.0.117: "Error: You have exceeded your monthly quota (Request ID:
    /// ...)" and stop reason `end_turn`). Only a reply of that one line, in a turn that called no tool, counts: an
    /// answer that merely starts with the word does not.
    pub fn reply_is_error(self, reply: &str, called_tools: bool) -> bool {
        let reply = reply.trim();
        match self {
            AgentKind::Copilot => {
                !called_tools
                    && !reply.contains('\n')
                    && reply
                        .strip_prefix("Error: ")
                        .is_some_and(|rest| !rest.trim().is_empty())
            }
            _ => false,
        }
    }

    /// Whose terms and account the work counts against, for "Before you start".
    pub fn account(self) -> &'static str {
        match self {
            AgentKind::Claude => "your Claude plan or API account, under Anthropic's terms",
            AgentKind::Antigravity => {
                "your Google account's Antigravity plan, under Google's terms"
            }
            AgentKind::Copilot => "your GitHub Copilot plan, under GitHub's terms",
            AgentKind::Hermes => {
                "the model server its account names; Hermes Agent itself is open source (MIT)"
            }
            AgentKind::Acp => "the account it is signed in to, under its provider's terms",
        }
    }

    /// How a person installs the program, as lines to show: a command or a page. Taken from each maker's own install
    /// page (read 2026-12-14).
    pub fn install_steps(self) -> &'static [&'static str] {
        match self {
            AgentKind::Claude => &["curl -fsSL https://claude.ai/install.sh | bash"],
            AgentKind::Antigravity => {
                &["Install it from https://antigravity.google/docs/cli/install"]
            }
            AgentKind::Copilot => &[
                "npm install -g @github/copilot",
                "or: curl -fsSL https://gh.io/copilot-install | bash",
            ],
            AgentKind::Hermes => {
                &["curl -fsSL https://hermes-agent.nousresearch.com/install.sh | bash"]
            }
            AgentKind::Acp => {
                &["Install the program, then set agent.program and agent.args in Settings."]
            }
        }
    }

    /// The program's own command that signs a person in, run by the person in a terminal on this machine. Each one
    /// keeps the sign-in where the program keeps it; Workroom never sees it.
    pub fn sign_in_command(self) -> Option<&'static str> {
        match self {
            AgentKind::Claude => Some("claude auth login"),
            // Over SSH, or with no browser on this machine, it prints a link and asks for the code the browser shows.
            AgentKind::Antigravity => Some("agy login --no-browser"),
            // On a machine with no display it uses GitHub's device code: a link and a code to type there.
            AgentKind::Copilot => Some("copilot login"),
            // Nothing to sign in to: it runs on the account's own model server.
            AgentKind::Hermes | AgentKind::Acp => None,
        }
    }

    /// The words after the program that sign a person in from Workroom's page: the program's own sign-in, in the
    /// form that prints a link (and a code) for a browser on another computer instead of opening one here.
    pub fn sign_in_args(self) -> Option<&'static [&'static str]> {
        match self {
            // Prints a link; the browser shows a code to paste back (2.1.352).
            AgentKind::Claude => Some(&["auth", "login"]),
            // "Print the sign-in URL and paste the authorization code instead of opening a browser" (1.6.0).
            AgentKind::Antigravity => Some(&["login", "--no-browser"]),
            // GitHub's device code: a link and a code to type there. With no keyring it asks before keeping the
            // token in its own config file, a question answered on the page (1.0.128).
            AgentKind::Copilot => Some(&["login", "--device-code"]),
            AgentKind::Hermes | AgentKind::Acp => None,
        }
    }

    /// The words after the program that update it, with its own updater: each checks for a newer release itself and
    /// says when there is none.
    pub fn update_args(self) -> Option<&'static [&'static str]> {
        match self {
            // "Check for updates and install if available; package-manager installs update through the package
            // manager" (2.1.352).
            AgentKind::Claude => Some(&["update"]),
            AgentKind::Antigravity => Some(&["update"]),
            // Downloads the newest stable release to its own cache; it runs from the next start (1.0.128).
            AgentKind::Copilot => Some(&["update"]),
            AgentKind::Hermes | AgentKind::Acp => None,
        }
    }

    /// The maker's one-line installer, run by `/bin/sh -c` from Workroom's page when the program is not on this
    /// machine. None where the maker gives no such line: the page links to the maker's page instead.
    pub fn install_line(self) -> Option<&'static str> {
        match self {
            AgentKind::Claude => Some("curl -fsSL https://claude.ai/install.sh | bash"),
            AgentKind::Copilot => Some("curl -fsSL https://gh.io/copilot-install | bash"),
            AgentKind::Hermes => {
                Some("curl -fsSL https://hermes-agent.nousresearch.com/install.sh | bash")
            }
            AgentKind::Antigravity | AgentKind::Acp => None,
        }
    }

    /// The program's own question "am I signed in?", when it has one: the words after the program. Its answer is
    /// read from its exit status (and, for Claude Code, from the JSON it prints). Workroom asks the program; it does
    /// not open the sign-in itself. Copilot CLI (1.0.128) has no such command: the shape of its state file is read
    /// instead (`workroom/src/engine/copilot_login.rs`).
    pub fn sign_in_status_args(self) -> Option<&'static [&'static str]> {
        match self {
            // Prints JSON with `loggedIn`, and ends with 1 when not signed in (2.1.347).
            AgentKind::Claude => Some(&["auth", "status"]),
            // "exits 0 if you're signed in, 1 otherwise" (the maker's install page).
            AgentKind::Antigravity => Some(&["login", "--status"]),
            AgentKind::Copilot | AgentKind::Hermes | AgentKind::Acp => None,
        }
    }

    /// Does Workroom open a conversation with the program when it asks, at its start, what the program offers
    /// (`probe.rs`)? Not with Hermes Agent: that starts its own background service and looks for models on the
    /// network, outside any sandbox, so only its `initialize` is asked.
    pub fn probe_opens_session(self) -> bool {
        self != AgentKind::Hermes
    }

    /// The maker's page about the program, for a person who wants more.
    pub fn docs_url(self) -> Option<&'static str> {
        match self {
            AgentKind::Claude => Some("https://code.claude.com/docs/en/authentication"),
            AgentKind::Antigravity => Some("https://antigravity.google/docs/cli/install"),
            AgentKind::Copilot => Some(
                "https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli",
            ),
            AgentKind::Hermes => Some("https://hermes-agent.nousresearch.com/docs"),
            AgentKind::Acp => Some("https://agentclientprotocol.com"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_read_from_its_word_and_unset_is_claude() {
        assert_eq!(AgentKind::parse(None), Ok(AgentKind::Claude));
        assert_eq!(AgentKind::parse(Some(" ")), Ok(AgentKind::Claude));
        for kind in AgentKind::ALL {
            assert_eq!(AgentKind::parse(Some(kind.word())), Ok(kind));
        }
        let said = AgentKind::parse(Some("gemini")).unwrap_err();
        assert!(
            said.contains("claude, antigravity, copilot, hermes, acp"),
            "{said}"
        );
    }

    #[test]
    fn copilots_error_sent_as_its_reply_is_told_from_an_answer() {
        let quota = "Error: You have exceeded your monthly quota (Request ID: 0000-test)";
        assert!(AgentKind::Copilot.reply_is_error(quota, false));
        assert!(AgentKind::Copilot.reply_is_error(&format!("{quota}\n"), false));
        // Work was done in the turn, so the words are the agent's own.
        assert!(!AgentKind::Copilot.reply_is_error(quota, true));
        for answer in [
            "Error: handling is now in one place.\nThe tests pass.",
            "Errors are now logged.",
            "The build printed Error: missing semicolon",
            "Error: ",
            "",
        ] {
            assert!(
                !AgentKind::Copilot.reply_is_error(answer, false),
                "{answer:?}"
            );
        }
        for kind in [
            AgentKind::Claude,
            AgentKind::Antigravity,
            AgentKind::Hermes,
            AgentKind::Acp,
        ] {
            assert!(!kind.reply_is_error(quota, false), "{kind:?}");
        }
    }

    #[test]
    fn a_kind_whose_folder_can_be_moved_keeps_its_sign_in_in_that_folder() {
        for kind in AgentKind::ALL {
            assert_eq!(
                kind.login_dir_var().is_some(),
                kind.login_dir_file().is_some()
            );
            if let Some((dir, file)) = kind.login_dir_file() {
                assert_eq!(kind.sign_in(), Some(format!("{dir}/{file}").as_str()));
            }
        }
        assert_eq!(AgentKind::Antigravity.login_dir_var(), None);
    }

    #[test]
    fn the_ways_to_a_model_follow_what_each_program_needs() {
        for kind in AgentKind::ALL {
            // A kind with a login of its own is one that does not need a model server of the person's own.
            assert_eq!(kind.takes("signin"), !kind.needs_model_server(), "{kind:?}");
            if kind.needs_model_server() {
                assert!(kind.takes("server"), "{kind:?}");
            }
            // A key is for the program that speaks a provider's API, or Claude Code before a gateway of one's own.
            let speaks_an_api = crate::server::APIS.iter().any(|a| a.kind == kind);
            assert_eq!(
                kind.takes("key"),
                speaks_an_api || kind == AgentKind::Claude,
                "{kind:?}"
            );
            assert!(kind
                .ways()
                .iter()
                .all(|w| ["signin", "key", "server"].contains(w)));
            assert_eq!(kind.movable_login(), kind.login_dir_file().is_some());
        }
    }

    /// The tables of docs/agents.md say which kinds take a login folder and a model server: they are this file's.
    #[test]
    fn the_docs_name_the_kinds_this_file_names() {
        let docs =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/agents.md"))
                .unwrap();
        let row = |key: &str| {
            docs.lines()
                .find(|l| l.starts_with(&format!("| `{key}` |")))
                .unwrap_or_else(|| panic!("docs/agents.md has no row for {key}"))
                .to_string()
        };
        // Each row names its kinds by their words, and no other kind's word.
        let names_only = |key: &str, pick: &dyn Fn(AgentKind) -> bool| {
            let line = row(key);
            for k in AgentKind::ALL {
                assert_eq!(
                    line.contains(&format!("`{}`", k.word())),
                    pick(k),
                    "{line}: {}",
                    k.word()
                );
            }
        };
        names_only("login_dir", &|k| k.movable_login());
        names_only("base_url", &|k| k.takes("server"));
        let kind = row("kind");
        for k in AgentKind::ALL {
            assert!(
                kind.contains(&format!("`{}`", k.word())),
                "{kind} should name {}",
                k.word()
            );
        }
    }

    #[test]
    fn only_claude_is_driven_by_its_own_stream() {
        for kind in AgentKind::ALL {
            assert_eq!(
                kind.protocol() == Protocol::ClaudeStream,
                kind == AgentKind::Claude
            );
            // Every kind but the open one names its program; the open one has nothing to start without settings.
            assert_eq!(kind.program().is_none(), kind == AgentKind::Acp);
        }
    }
}
