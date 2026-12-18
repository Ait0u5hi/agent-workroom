//! The agent program as it is started: which program it is, the program itself, its sign-in file, its places on the
//! network, and the tool folders the person lets it use. Each is shown read-only in the sandbox. The sign-in file is
//! never opened here.

use std::path::{Path, PathBuf};

use crate::kinds::{AgentKind, Protocol};

/// Where the agent program is shown inside the fence. Not under `/usr/local/bin`: that folder is read-only there.
pub const FENCED_AGENT_DIR: &str = "/opt/workroom/agent";
/// The folder the host's sign-in file is shown in inside the fence, read-only.
pub const FENCED_LOGIN_DIR: &str = "/run/workroom-login";
/// Where the host's sign-in file is shown inside the fence, read-only. The login folder holds a link to it.
pub const FENCED_LOGIN_FILE: &str = "/run/workroom-login/credentials.json";
/// The sign-in file's name in the folder that is shown at [`FENCED_LOGIN_DIR`].
pub const SHOWN_LOGIN_NAME: &str = "credentials.json";
/// The name Claude Code looks for in its own settings folder.
pub const LOGIN_LINK_NAME: &str = ".credentials.json";
/// Where the person's tool folders are shown inside the fence: `/opt/workroom/tools/1` and so on. Not at their own path:
/// the agent program closes people's home folders to its commands, and that is where such tools are installed.
const FENCED_TOOLS_DIR: &str = "/opt/workroom/tools";
/// The folder Claude Code's list of MCP servers is shown in inside the fence, read-only, and the list's file there
/// (`mcp::claude_config`). The folder is one of Workroom's data folder, written before the sandbox is made.
pub const FENCED_MCP_DIR: &str = "/opt/workroom/mcp";
pub const FENCED_MCP_CONFIG: &str = "/opt/workroom/mcp/servers.json";
/// Where the program of an MCP server is shown inside the fence, read-only, when it lies neither in `/usr` nor in a
/// tool folder: `/opt/workroom/mcp-programs/ID/NAME`. The file alone is shown, not its folder.
const FENCED_MCP_PROGRAMS: &str = "/opt/workroom/mcp-programs";
/// Where Debian and its kin keep the links behind `awk`, `cc`, `which` and others: `/usr/bin/cc` leads here, and from
/// here back into `/usr`. Without it those commands are not found in the fence. It holds links only.
pub const SYSTEM_LINKS: &str = "/etc/alternatives";
/// Where systems keep the certificate authorities that programs trust, and OpenSSL's settings file. Claude Code
/// carries its own list; other agent programs (a Go program such as Antigravity CLI, a program built on the system's
/// OpenSSL such as Copilot CLI) read the system's, and without it cannot check any server, even to renew their
/// sign-in. Public data only: `/etc/ssl/private` is never among them.
pub const SYSTEM_CERTS: [&str; 4] = [
    "/etc/ssl/certs",
    "/etc/ssl/openssl.cnf",
    "/etc/pki/tls/certs",
    "/etc/pki/ca-trust/extracted",
];
/// The programs' places inside the fence when there are no tool folders (the fence sets the same).
const FENCED_PATH: &str = "/usr/local/bin:/usr/bin:/bin";
/// The one folder of `/usr` the fence does not show: it puts an empty folder of its own there (`fence::bwrap`). A
/// program of this machine's `/usr/local/bin` is not found in the fence by that path.
const UNSHOWN_SYSTEM_DIR: &str = "/usr/local/bin";
/// Folders of a home folder that hold keys or sign-ins of well-known programs. None is shown to an agent as tools.
const PRIVATE_FOLDERS: [&str; 20] = [
    ".aws",
    ".azure",
    ".cargo",
    ".claude",
    ".codex",
    ".config",
    ".copilot",
    ".docker",
    ".gem",
    ".gemini",
    ".gnupg",
    ".gradle",
    ".hermes",
    ".kube",
    ".local/share/keyrings",
    ".m2",
    ".mozilla",
    ".password-store",
    ".ssh",
    ".terraform.d",
];
/// Folders of downloaded packages inside the private folders above, which hold no keys and which builds read: an
/// `agent.extra_ro` bind may show one (`~/.cargo/registry`), never the private folder around it.
const PACKAGE_CACHES: [&str; 4] = [
    ".cargo/registry",
    ".cargo/git",
    ".gradle/caches",
    ".m2/repository",
];
/// Programs that the fence's way to the network and the agent's command sandbox find by name. A tool folder comes
/// first on PATH, so one with its own copy of any of these would stand in for the system's.
const NEEDED_FROM_THE_SYSTEM: [&str; 5] = ["bash", "bwrap", "sh", "sleep", "socat"];

/// A sign-in shown to an agent other than Claude Code only until its conversation is open.
///
/// Such a program has no wall of its own around its sign-in (`wall.rs` is Claude Code's), so Workroom takes the file
/// away instead. The sandbox shows a folder of Workroom's at [`FENCED_LOGIN_DIR`]. Before each turn the person's
/// sign-in file is given a second name in that folder (a hard link: the file is not opened, read or copied), and as
/// soon as the program has opened its conversation, before the prompt is sent, that name is removed again. The program
/// has read its sign-in by then; no tool call can come before the prompt, so none of the agent's tools or commands
/// finds the file in the sandbox.
///
/// Claude Code is shown its sign-in the same way, but for the whole turn, behind its wall (`wall.rs`). Because a folder
/// is shown and not the file itself, a sign-in that another of the person's Claude sessions renews while the turn runs
/// (a new file in the old one's place) is shown in its place at once ([`SignInShown::refresh`]): the program finds the
/// new one when its old one stops working, instead of losing the turn.
///
/// A hard link needs the sign-in file and the folder on one file system. Where they are not, [`SignInShown::try_new`]
/// says no, and the file is shown for the whole turn as before.
#[derive(Debug, Clone)]
pub struct SignInShown {
    /// The person's sign-in file, by its real path.
    file: PathBuf,
    /// Workroom's folder, shown read-only at [`FENCED_LOGIN_DIR`].
    dir: PathBuf,
}

impl SignInShown {
    /// The folder `dir` (made already, private) can hold a second name of `file`. Tried once, and the name is taken
    /// away again at once. Links are followed first: a link in the folder would lead outside the sandbox.
    pub fn try_new(file: &Path, dir: &Path) -> Result<SignInShown, String> {
        let file = file
            .canonicalize()
            .map_err(|e| format!("the sign-in file cannot be found: {e}"))?;
        if !std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) {
            return Err("the sign-in is not a plain file".into());
        }
        let shown = SignInShown {
            file,
            dir: dir.to_path_buf(),
        };
        shown.show()?;
        shown.take_out()?;
        Ok(shown)
    }

    /// The folder to bind read-only at [`FENCED_LOGIN_DIR`].
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn name(&self) -> PathBuf {
        self.dir.join(SHOWN_LOGIN_NAME)
    }

    /// Before a turn: the sign-in is shown in the folder, under a fresh second name (the program may have replaced
    /// the file since the last turn).
    pub fn show(&self) -> Result<(), String> {
        self.take_out()?;
        std::fs::hard_link(&self.file, self.name()).map_err(|e| {
            format!(
                "the sign-in file cannot be shown to the agent from Workroom's data folder: {e}"
            )
        })
    }

    /// Once the conversation is open, and at the end of every turn: the second name is removed. Nothing there is
    /// fine.
    pub fn take_out(&self) -> Result<(), String> {
        match std::fs::remove_file(self.name()) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!(
                "the sign-in file's second name cannot be removed from Workroom's data folder: {e}"
            )),
        }
    }

    /// While a turn runs: when the person's sign-in file is another file than the one shown (a program of theirs
    /// renewed the sign-in and wrote a new file in its place), the new one is shown instead, in one step: a second
    /// name is made beside it and renamed over the shown one, so the program never finds the name missing. The file
    /// is not opened. Returns whether it was shown anew.
    pub fn refresh(&self) -> Result<bool, String> {
        use std::os::unix::fs::MetadataExt;
        let now = std::fs::symlink_metadata(&self.file)
            .map_err(|e| format!("the sign-in file cannot be found: {e}"))?;
        if !now.is_file() {
            return Err("the sign-in is not a plain file any more".into());
        }
        if let Ok(shown) = std::fs::symlink_metadata(self.name()) {
            if shown.dev() == now.dev() && shown.ino() == now.ino() {
                return Ok(false);
            }
        }
        let next = self.dir.join(format!("{SHOWN_LOGIN_NAME}.next"));
        let _ = std::fs::remove_file(&next);
        std::fs::hard_link(&self.file, &next)
            .and_then(|()| std::fs::rename(&next, self.name()))
            .map_err(|e| {
                let _ = std::fs::remove_file(&next);
                format!("the renewed sign-in cannot be shown to the agent: {e}")
            })?;
        Ok(true)
    }

    /// Is the sign-in shown in the folder now?
    pub fn is_shown(&self) -> bool {
        std::fs::symlink_metadata(self.name()).is_ok()
    }
}

/// The agent program as Workroom starts it: Claude Code in its headless stream mode, or another program in its ACP
/// mode (`kinds.rs`).
#[derive(Debug, Clone)]
pub struct AgentEntry {
    pub id: String,
    /// Which program this is, and so how it is spoken to.
    pub kind: AgentKind,
    /// The words after the program that start it in its ACP mode. Empty for Claude Code.
    pub args: Vec<String>,
    /// The program on the host, by its real path. It is bound read-only into the fence.
    pub program: PathBuf,
    /// The program as it was named: the path given, or where it was found on PATH, with links not resolved. A
    /// program that updates itself (claude's own install) keeps this path while its real path changes, so
    /// "Before you start" names this one.
    pub program_named: PathBuf,
    /// The agent's own sign-in file on the host, bound read-only into the fence. This program never opens it.
    pub login_file: Option<PathBuf>,
    /// The only places the fenced agent may reach on the network, each `host:port`. Empty: no network at all.
    pub egress: Vec<(String, u16)>,
    /// More read-only binds (source, destination), for a stand-in agent's helpers.
    pub extra_ro: Vec<(String, String)>,
    /// Folders with tools (node, a Rust toolchain) that the person lets every agent use, by their real paths.
    pub tools: Vec<PathBuf>,
    /// The person's home folder, for the rules on tool folders.
    pub user_home: Option<PathBuf>,
    /// The person's standing rules on what an agent may do without asking.
    pub rules: crate::rules::Rules,
    /// The login folder and sign-in file of every account of the settings (`accounts.rs`), whichever account this
    /// entry runs as. The rules that keep [`AgentEntry::login_file`] out of what an agent is shown hold for each of
    /// them: an agent that runs as one account is shown nothing of another's sign-in.
    pub kept: Vec<PathBuf>,
    /// The person's own model server, when this entry runs as a local-model account (`server.rs`). Then
    /// [`AgentEntry::login_file`] is none and [`AgentEntry::egress`] is that server's own list: the server when it
    /// speaks HTTPS, nothing when it speaks plain HTTP and is reached through the bridge.
    pub server: Option<crate::server::ModelServer>,
    /// The MCP servers this entry's agent is given (`mcp.rs`): those its task's named agent names, each as the
    /// fence shows it. Empty for every entry of the settings themselves; [`AgentEntry::with_mcp`] fills it for one
    /// task.
    pub mcp: Vec<crate::mcp::McpUse>,
    /// Hermes Agent's install, for an entry of that kind (`hermes.rs`): the Python that is started in place of the
    /// launcher found on PATH, and the folders shown for it.
    pub hermes: Option<crate::hermes::Install>,
}

impl AgentEntry {
    /// This entry as the agent of a task that uses these MCP servers. A remote server's place is added to the
    /// network list, of this entry alone, when the agent is Claude Code, which is always given remote servers. An
    /// ACP agent is given them only when it says at `initialize` that it takes them, after its sandbox is made, so
    /// for it the place is held back ([`AgentEntry::held_places`]) and opened on the session's proxy only then. A
    /// program is looked for on this machine: an absolute path by where it
    /// leads, a bare name in the tool folders and then in the system's places, as the fence's PATH would find it.
    /// One that is not there, is no file, or lies where private files are ([`mcp_program_place`]) is refused, and
    /// so is the whole entry: a task is not started with fewer tools than its agent names.
    pub fn with_mcp(
        mut self,
        servers: &[crate::mcp::McpServer],
        data: &Path,
    ) -> Result<AgentEntry, String> {
        use crate::mcp::{McpUse, Transport};
        self.mcp.clear();
        for server in servers {
            let at = |why: String| format!("the tool {} ([mcp.{}]): {why}", server.id, server.id);
            let (command, bind) = match &server.transport {
                Transport::Http { host, port, .. } => {
                    if self.protocol() == Protocol::ClaudeStream
                        && !self.egress.iter().any(|(h, p)| h == host && p == port)
                    {
                        self.egress.push((host.clone(), *port));
                    }
                    (String::new(), None)
                }
                Transport::Stdio { command, .. } if command.starts_with('/') => {
                    mcp_program_place(
                        command,
                        self.user_home.as_deref(),
                        data,
                        self.login_file.as_deref(),
                        &self.kept,
                    )
                    .map_err(at)?;
                    let real = std::fs::canonicalize(command)
                        .ok()
                        .filter(|p| p.is_file() && p.to_str().is_some())
                        .ok_or_else(|| {
                            at(format!(
                                "its program {command} is not a file on this machine"
                            ))
                        })?;
                    if let Some(runner) = unseen_runner(&real, &self.tools) {
                        return Err(at(script_problem(command, &runner)));
                    }
                    let in_tools = self.tool_binds().into_iter().find_map(|(src, dst)| {
                        real.strip_prefix(&src)
                            .ok()
                            .map(|rest| format!("{dst}/{}", rest.to_string_lossy()))
                    });
                    if real.starts_with("/usr") && !real.starts_with(UNSHOWN_SYSTEM_DIR) {
                        (real.to_string_lossy().into_owned(), None)
                    } else if let Some(shown) = in_tools {
                        (shown, None)
                    } else {
                        let name = real
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "server".into());
                        let shown = format!("{FENCED_MCP_PROGRAMS}/{}/{name}", server.id);
                        (
                            shown.clone(),
                            Some((real.to_string_lossy().into_owned(), shown)),
                        )
                    }
                }
                Transport::Stdio { command, .. } => {
                    // As the fence's PATH would find it: each tool folder's programs, then the system's places. A
                    // place's file counts only when the fence finds it there too: a link in /usr/local/bin into a
                    // home folder is there on this machine and not in the sandbox.
                    let places = fenced_places(&self.tools);
                    let found = places
                        .iter()
                        .map(|dir| format!("{dir}/{command}"))
                        .find(|shown| fence_finds(Path::new(shown), &self.tools));
                    let Some(found) = found else {
                        let local = Path::new(UNSHOWN_SYSTEM_DIR).join(command);
                        if local.is_file() {
                            return Err(at(format!(
                                "its program {command} is {}, and the sandbox does not show {UNSHOWN_SYSTEM_DIR} (it \
                                 puts a folder of its own there); name the program by its own path in command, \
                                 and it is shown by its one file, or put its folder in agent.tools",
                                local.display()
                            )));
                        }
                        let here = places
                            .iter()
                            .filter_map(|dir| host_of(&Path::new(dir).join(command), &self.tools))
                            .find(|host| host.is_file());
                        return Err(at(match here {
                            Some(host) => format!(
                                "its program {command} is {}, which leads where the sandbox does not show it (a \
                                 link into a home folder?); name the program by its own path in command, or put \
                                 its folder in agent.tools",
                                host.display()
                            ),
                            None => format!(
                                "no program {command} was found in the agent's tool folders or in {FENCED_PATH}"
                            ),
                        }));
                    };
                    let host = host_of(Path::new(&found), &self.tools)
                        .ok_or_else(|| at(format!("its program {command} cannot be found")))?;
                    if let Some(runner) = unseen_runner(&host, &self.tools) {
                        return Err(at(script_problem(command, &runner)));
                    }
                    (found, None)
                }
            };
            self.mcp.push(McpUse {
                server: server.clone(),
                command,
                bind,
            });
        }
        Ok(self)
    }

    /// The places of this entry's remote tools that are not on its network list: an ACP agent's, which its session's
    /// proxy refuses until the program has said that it takes remote servers. Each once.
    pub fn held_places(&self) -> Vec<(String, u16)> {
        let mut out: Vec<(String, u16)> = Vec::new();
        for place in self.mcp.iter().filter_map(|m| m.server.place()) {
            if !self.egress.contains(&place) && !out.contains(&place) {
                out.push(place);
            }
        }
        out
    }

    /// The read-only binds of the MCP servers' programs that the fence does not show already (source, destination).
    pub fn mcp_binds(&self) -> Vec<(String, String)> {
        self.mcp.iter().filter_map(|m| m.bind.clone()).collect()
    }

    /// This entry as a local-model account's: pointed at the person's server, with no sign-in file and no place on
    /// the network but that server, whatever the settings of its kind say.
    pub fn with_server(mut self, server: crate::server::ModelServer) -> AgentEntry {
        self.login_file = None;
        self.egress = server.tunnels();
        self.server = Some(server);
        self
    }

    /// Every place a fenced program of this entry can reach, each `host:port`: its network list, and its model
    /// server.
    pub fn reaches(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .egress
            .iter()
            .map(|(h, p)| format!("{h}:{p}"))
            .collect();
        if let Some(place) = self.server.as_ref().map(|s| s.place()) {
            if !out.contains(&place) {
                out.push(place);
            }
        }
        out
    }

    pub fn protocol(&self) -> Protocol {
        self.kind.protocol()
    }

    /// Where the link to the sign-in file goes in the agent's own folder (the session's login folder), when the
    /// program keeps its sign-in in one file. Claude Code is given that folder as `CLAUDE_CONFIG_DIR`; every other
    /// program is given it as its home folder, so the link goes where the program looks under its home.
    pub fn login_link(&self) -> Option<&'static str> {
        match self.kind {
            AgentKind::Claude => Some(LOGIN_LINK_NAME),
            other => other.sign_in(),
        }
    }

    /// The rules on tool folders once more, before a turn: each folder is bound by its path every time the program
    /// starts, and may have gone or changed since this program was started. So may Hermes' install folders, which
    /// are looked through again for files that hold keys ([`crate::hermes::Install::problem_now`]).
    pub fn check_tools(&self, data: &Path) -> Result<(), String> {
        if let Some(why) = self.hermes.as_ref().and_then(|h| h.problem_now()) {
            return Err(why);
        }
        for (src, _) in &self.extra_ro {
            bind_place(
                src,
                self.user_home.as_deref(),
                data,
                self.login_file.as_deref(),
                &self.kept,
            )
            .map_err(|e| {
                format!("{e}. Put the folder right, or start the program again with other binds.")
            })?;
        }
        for dir in &self.tools {
            let now = tool_folder(
                &dir.to_string_lossy(),
                self.user_home.as_deref(),
                data,
                self.login_file.as_deref(),
                &self.kept,
            )
            .and_then(|now| {
                if now == *dir {
                    Ok(())
                } else {
                    Err(format!(
                        "WORKROOM_AGENT_TOOLS: {} leads to {} since the program was started",
                        dir.display(),
                        now.display()
                    ))
                }
            });
            now.map_err(|e| {
                format!(
                    "{e}. Put the folder right, or start the program again with another WORKROOM_AGENT_TOOLS."
                )
            })?;
        }
        Ok(())
    }

    /// The program this machine starts for the agent: Hermes' Python for Hermes Agent, else the program itself.
    pub fn run_program(&self) -> &Path {
        match &self.hermes {
            Some(h) => &h.python,
            None => &self.program,
        }
    }

    /// The read-only binds that show the program in the fence (source, destination): the program file at
    /// [`AgentEntry::fenced_program`], or Hermes' install folders at their own paths.
    pub fn program_binds(&self) -> Vec<(String, String)> {
        match &self.hermes {
            Some(h) => h.binds(),
            None => vec![(
                self.program.to_string_lossy().into_owned(),
                self.fenced_program(),
            )],
        }
    }

    /// The path of the program inside the fence.
    pub fn fenced_program(&self) -> String {
        if let Some(h) = &self.hermes {
            // A Python environment works only from where it was made, so it is shown at its own path.
            return h.python.to_string_lossy().into_owned();
        }
        let name = self
            .program
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "agent".into());
        // A version number as a file name (claude's own install names the file so) reads badly in a process list.
        let name = if name.chars().all(|c| c.is_ascii_digit() || c == '.') {
            self.id.clone()
        } else {
            name
        };
        format!("{FENCED_AGENT_DIR}/{name}")
    }

    /// The read-only binds of the tool folders (source, destination).
    pub fn tool_binds(&self) -> Vec<(String, String)> {
        self.tools
            .iter()
            .enumerate()
            .map(|(i, dir)| {
                (
                    dir.to_string_lossy().into_owned(),
                    format!("{FENCED_TOOLS_DIR}/{}", i + 1),
                )
            })
            .collect()
    }

    /// Why the program cannot run in the fence, when it can be told: a script whose interpreter the fence does not
    /// show (an npm install's `#!/usr/bin/env node` launcher, with node in a home folder). The fence shows the program
    /// file alone, the system's /usr and the tool folders.
    pub fn program_problem(&self) -> Option<String> {
        if self.hermes.is_some() {
            // Its Python and the folders it needs are shown with it (`hermes.rs`).
            return None;
        }
        let runner = unseen_runner(&self.program, &self.tools)?;
        let hint = if self.kind == AgentKind::Copilot {
            " An npm install of Copilot CLI keeps it at node_modules/@github/copilot-linux-ARCH/copilot."
        } else {
            ""
        };
        Some(format!(
            "the agent program {} is a script run by `{runner}`, which the sandbox does not show (it shows the \
             system's /usr and your tool folders). Set agent.program to the program's own executable.{hint}",
            self.program.display()
        ))
    }

    /// PATH inside the fence: each tool folder's `bin` (or the folder itself when it has none), then the system's.
    /// None when there are no tool folders.
    pub fn fenced_path(&self) -> Option<String> {
        if self.tools.is_empty() {
            return None;
        }
        let mut path = String::new();
        for (src, dst) in self.tool_binds() {
            path.push_str(&dst);
            if programs_of(Path::new(&src)) != Path::new(&src) {
                path.push_str("/bin");
            }
            path.push(':');
        }
        Some(path + FENCED_PATH)
    }
}

/// The read-only binds of the system's certificate places that are there (source, destination: the same).
pub fn cert_binds() -> Vec<(String, String)> {
    SYSTEM_CERTS
        .iter()
        .filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() || m.is_file()))
        .map(|p| (p.to_string(), p.to_string()))
        .collect()
}

/// Copilot CLI installed with npm: the program on PATH is `npm-loader.js`, a node script that starts the real,
/// native program from the package for this machine. That program, unmodified, is run instead, so the sandbox needs
/// no node. None when `program` is not that launcher or the native program is not there.
pub fn copilot_native(program: &Path) -> Option<PathBuf> {
    if program.file_name()? != "npm-loader.js" {
        return None;
    }
    let package = program.parent()?;
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    // Node looks in the package's own node_modules first, then beside the package.
    let places = [
        package.join("node_modules/@github"),
        package.parent()?.to_path_buf(),
    ];
    ["linux", "linuxmusl"]
        .iter()
        .flat_map(|os| {
            places
                .iter()
                .map(move |d| d.join(format!("copilot-{os}-{arch}")).join("copilot"))
        })
        .find(|p| p.is_file())
        .and_then(|p| std::fs::canonicalize(p).ok())
}

/// The places of the fence's PATH, as paths inside the fence: each tool folder's programs, then the system's.
fn fenced_places(tools: &[PathBuf]) -> Vec<String> {
    let mut places: Vec<String> = tools
        .iter()
        .enumerate()
        .map(|(i, dir)| {
            if programs_of(dir) == *dir {
                format!("{FENCED_TOOLS_DIR}/{}", i + 1)
            } else {
                format!("{FENCED_TOOLS_DIR}/{}/bin", i + 1)
            }
        })
        .collect();
    places.extend(FENCED_PATH.split(':').map(str::to_string));
    places
}

/// The file on this machine behind a path inside the fence, when the fence shows that place: the system's `/usr`
/// (and `/bin`, `/sbin` and `/lib`, which lead into it) and [`SYSTEM_LINKS`] at their own paths, and the tool
/// folders at `/opt/workroom/tools/N`. A `..` is taken away by its name first.
fn host_of(fenced: &Path, tools: &[PathBuf]) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for part in fenced.components() {
        match part {
            std::path::Component::ParentDir => {
                path.pop();
            }
            std::path::Component::CurDir => {}
            other => path.push(other),
        }
    }
    if let Ok(rest) = path.strip_prefix(FENCED_TOOLS_DIR) {
        let mut parts = rest.components();
        let n: usize = parts.next()?.as_os_str().to_str()?.parse().ok()?;
        return Some(tools.get(n.checked_sub(1)?)?.join(parts.as_path()));
    }
    if path.starts_with(UNSHOWN_SYSTEM_DIR) {
        return None;
    }
    // The links behind `python3` and others, shown when they are a real folder (as the sandbox is made).
    let links = path.starts_with(SYSTEM_LINKS)
        && std::fs::symlink_metadata(SYSTEM_LINKS).is_ok_and(|m| m.is_dir());
    (links
        || ["/usr", "/bin", "/sbin", "/lib", "/lib64"]
            .iter()
            .any(|p| path.starts_with(p)))
    .then_some(path)
}

/// Does a program in the fence find a file at `fenced`, a path inside the fence? Each link of its last part is
/// followed as the fence follows it: one that leads where the fence shows nothing of this machine (a home folder,
/// or a tool folder by its own path rather than where the fence shows it) finds nothing. A folder on the way that
/// is a link is followed on this machine, so this catches the plain cases, not every one.
pub(crate) fn fence_finds(fenced: &Path, tools: &[PathBuf]) -> bool {
    let mut at = fenced.to_path_buf();
    for _ in 0..40 {
        let Some(host) = host_of(&at, tools) else {
            return false;
        };
        match std::fs::symlink_metadata(&host) {
            Ok(m) if m.file_type().is_symlink() => {
                let Ok(to) = std::fs::read_link(&host) else {
                    return false;
                };
                at = match at.parent() {
                    Some(dir) if to.is_relative() => dir.join(to),
                    _ => to,
                };
            }
            Ok(m) => return m.is_file(),
            Err(_) => return false,
        }
    }
    false
}

/// When `program` on this machine is a script (`#!`), the program that runs it, if the fence does not find that
/// one: an absolute path as [`fence_finds`] says, a name (`#!/usr/bin/env node`) in the places of the fence's PATH.
/// None for a program that is not a script, or cannot be read.
fn unseen_runner(program: &Path, tools: &[PathBuf]) -> Option<String> {
    let mut head = [0u8; 256];
    let n = std::fs::File::open(program)
        .and_then(|mut f| std::io::Read::read(&mut f, &mut head))
        .ok()?;
    let line = std::str::from_utf8(&head[..n]).ok()?.strip_prefix("#!")?;
    let line = line.lines().next().unwrap_or("");
    let mut words = line.split_whitespace();
    let first = words.next()?;
    let runner = if first.ends_with("/env") {
        words.find(|w| !w.starts_with('-'))?
    } else {
        first
    };
    let seen = if runner.starts_with('/') {
        fence_finds(Path::new(runner), tools)
    } else {
        fenced_places(tools)
            .iter()
            .any(|dir| fence_finds(&Path::new(dir).join(runner), tools))
    };
    (!seen).then(|| runner.to_string())
}

/// Why an MCP server's program cannot run in the fence: it is a script whose runner the fence does not show.
fn script_problem(command: &str, runner: &str) -> String {
    format!(
        "its program {command} is a script run by `{runner}`, which the sandbox does not show (it shows the \
         system's /usr and your tool folders): put the runner's folder in agent.tools, or name a program the \
         sandbox can run"
    )
}

/// Where a tool folder's programs are: its `bin`, or the folder itself when it has none.
pub fn programs_of(folder: &Path) -> PathBuf {
    Some(folder.join("bin"))
        .filter(|b| b.is_dir())
        .unwrap_or_else(|| folder.to_path_buf())
}

/// Where a path leads, links resolved, also when its last parts do not exist yet.
pub(crate) fn settled(path: &Path) -> PathBuf {
    for up in path.ancestors() {
        if let Ok(real) = std::fs::canonicalize(up) {
            return match path.strip_prefix(up) {
                Ok(rest) if rest.as_os_str().is_empty() => real,
                Ok(rest) => real.join(rest),
                Err(_) => path.to_path_buf(),
            };
        }
    }
    path.to_path_buf()
}

/// One folder of `WORKROOM_AGENT_TOOLS`, by its real path, or why it is refused. Every agent can read all of it, so a
/// folder that holds, lies in or is a place with private files is refused: the home folder, the well-known places in
/// it, this program's data folder, the agent's sign-in, and the login folder and sign-in file of every account
/// (`kept`). This catches the plain mistakes; it does not look through the folder.
fn tool_folder(
    text: &str,
    user_home: Option<&Path>,
    data: &Path,
    login_file: Option<&Path>,
    kept: &[PathBuf],
) -> Result<PathBuf, String> {
    let bad = |why: &str| Err(format!("WORKROOM_AGENT_TOOLS: {text}: {why}"));
    if !text.starts_with('/') {
        return bad("give each folder as an absolute path, with a colon between two");
    }
    let real = match std::fs::canonicalize(text) {
        Ok(p) if p.is_dir() => p,
        Ok(_) => return bad("is not a folder"),
        Err(e) => return bad(&e.to_string()),
    };
    if real.to_str().is_none() {
        return bad("its name is not plain text");
    }
    // A place may itself be a link, so both its name and where it leads count.
    let meets = |place: &Path| {
        [place, &settled(place)]
            .iter()
            .any(|p| p.starts_with(&real) || real.starts_with(p))
    };
    let Some(home) = user_home.map(settled) else {
        return bad("HOME is not set, so the private folders are not known");
    };
    if home.starts_with(&real) {
        return bad("holds your whole home folder; give the tool's own folder");
    }
    if let Some(name) = PRIVATE_FOLDERS.iter().find(|n| meets(&home.join(n))) {
        return bad(&format!(
            "holds or lies in ~/{name}, and agents are shown nothing of that: it can hold keys or sign-ins. Name a \
             tool's own folder elsewhere (for Rust: ~/.rustup/toolchains/NAME), or install the tool elsewhere"
        ));
    }
    if meets(data) {
        return bad("meets the data folder of this program; give the tool's own folder");
    }
    if login_file.is_some_and(meets) {
        return bad("holds the agent's sign-in file; give the tool's own folder");
    }
    if let Some(place) = kept.iter().find(|p| meets(p)) {
        return bad(&format!(
            "meets the sign-in of one of your accounts ({}), and agents are shown no account's sign-in; give the \
             tool's own folder",
            place.display()
        ));
    }
    let programs = programs_of(&real);
    if let Some(name) = NEEDED_FROM_THE_SYSTEM
        .iter()
        .find(|n| programs.join(n).symlink_metadata().is_ok())
    {
        return bad(&format!(
            "has a {name} of its own, which the sandbox needs from the system; give a folder with the one tool"
        ));
    }
    Ok(real)
}

/// May the source of a read-only bind (`WORKROOM_AGENT_EXTRA_RO`) be shown? As for a tool folder, by its name and by
/// where it leads: no bind is, holds or lies in a sign-in, the agent's own or any account's (`kept`), the default
/// sign-in of any kind (whichever kind this agent is: a Copilot agent is shown nothing of Claude Code's), a well-known
/// folder of the home folder that can hold keys, or this program's data folder. Asked when the program starts and
/// again before each turn ([`AgentEntry::check_tools`]): a bind is made by its path, and a link on it can be pointed
/// elsewhere later.
fn bind_place(
    src: &str,
    user_home: Option<&Path>,
    data: &Path,
    login_file: Option<&Path>,
    kept: &[PathBuf],
) -> Result<(), String> {
    use crate::accounts::folders_meet;
    let bad = |why: String| Err(format!("WORKROOM_AGENT_EXTRA_RO: {src} {why}"));
    let named = Path::new(src);
    if let Some(place) = login_file
        .into_iter()
        .chain(kept.iter().map(PathBuf::as_path))
        .find(|place| folders_meet(named, place))
    {
        return bad(format!(
            "holds or lies in {}, the sign-in of one of your accounts; an agent is shown nothing of a sign-in",
            place.display()
        ));
    }
    let Some(home) = user_home else {
        return bad(
            "cannot be checked: HOME is not set, so the private folders are not known".into(),
        );
    };
    if let Some(file) = AgentKind::ALL
        .iter()
        .filter_map(|k| k.sign_in())
        .find(|f| folders_meet(named, &home.join(f)))
    {
        return bad(format!(
            "holds or lies in ~/{file}, a sign-in of an agent program; an agent is shown nothing of a sign-in"
        ));
    }
    // A folder of downloaded packages in one of them, and what is in it, holds no keys: it is not private. By its
    // real place too, so a link in it to a private place is not let through.
    let in_cache = PACKAGE_CACHES.iter().any(|c| {
        let cache = home.join(c);
        named.starts_with(&cache) && settled(named).starts_with(settled(&cache))
    });
    if let Some(name) = PRIVATE_FOLDERS
        .iter()
        .find(|n| !in_cache && folders_meet(named, &home.join(n)))
    {
        return bad(format!(
            "holds or lies in ~/{name}, and agents are shown nothing of that: it can hold keys or sign-ins"
        ));
    }
    if folders_meet(named, data) {
        return bad("meets the data folder of this program".into());
    }
    Ok(())
}

/// May the program of an MCP server lie here? It is shown to the agent that uses it, so the rules on a tool folder
/// hold for the one file: not in a place with private files (the well-known folders of the home folder, this
/// program's data folder), and not the sign-in file or in the login folder of any account (`kept`). It goes by the
/// path as written and by where it leads; the file need not be there yet.
pub fn mcp_program_place(
    text: &str,
    user_home: Option<&Path>,
    data: &Path,
    login_file: Option<&Path>,
    kept: &[PathBuf],
) -> Result<(), String> {
    let bad = |why: &str| Err(format!("its program {text}: {why}"));
    let named = Path::new(text);
    let real = settled(named);
    // A place may itself be a link, so both its name and where it leads count.
    let inside = |place: &Path| {
        [place, &settled(place)]
            .iter()
            .any(|p| real.starts_with(p) || named.starts_with(p))
    };
    let Some(home) = user_home.map(settled) else {
        return bad("HOME is not set, so the private folders are not known");
    };
    if let Some(name) = PRIVATE_FOLDERS.iter().find(|n| inside(&home.join(n))) {
        return bad(&format!(
            "lies in ~/{name}, and agents are shown nothing of that: it can hold keys or sign-ins"
        ));
    }
    if inside(data) {
        return bad("lies in the data folder of this program");
    }
    if login_file.is_some_and(inside) {
        return bad("is the agent's sign-in file");
    }
    if let Some(place) = kept.iter().find(|p| inside(p)) {
        return bad(&format!(
            "meets the sign-in of one of your accounts ({}), and agents are shown no account's sign-in",
            place.display()
        ));
    }
    Ok(())
}

/// Find a program by name on PATH and give its real path (links resolved).
pub fn find_program(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        return std::fs::canonicalize(name).ok();
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
        .and_then(|p| std::fs::canonicalize(p).ok())
}

/// Where a program is, as named: the path given, made absolute, or the first match on PATH. Links are not
/// resolved.
pub fn program_as_named(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        return std::path::absolute(name).ok();
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

/// The agent entry from the environment, with the defaults of its kind.
///   WORKROOM_AGENT_KIND        claude, antigravity, copilot or acp (default: claude)
///   WORKROOM_AGENT_PROGRAM     the program (default: the kind's program found on PATH, `claude` for Claude Code)
///   WORKROOM_AGENT_ARGS        the words that start an ACP agent's ACP mode, split at spaces (default: the kind's)
///   WORKROOM_AGENT_LOGIN_FILE  its sign-in file, or `none` (default: the kind's, such as ~/.claude/.credentials.json,
///                              when it is there)
///   WORKROOM_AGENT_EGRESS      host:port,... (default: the kind's, api.anthropic.com:443 for Claude Code; empty: no
///                              network)
///   WORKROOM_AGENT_TOOLS       DIR:DIR... folders with tools every agent may use, shown read-only and put on its PATH
///   WORKROOM_AGENT_EXTRA_RO    SRC=DST,... more read-only binds
///
/// `data` is this program's data folder by its real path.
pub fn agent_from_env(home_dir: Option<&Path>, data: &Path) -> Result<AgentEntry, String> {
    agent_from_lookup(home_dir, data, &|name| std::env::var(name).ok(), &[])
}

/// The same as [`agent_from_env`], with each variable read through `var`: the command line uses it to put the
/// settings file behind the environment. `var` gives `Some("")` for a value that is set and empty. `kept` is the
/// login folder and sign-in file of every account of the settings ([`AgentEntry::kept`]).
pub fn agent_from_lookup(
    home_dir: Option<&Path>,
    data: &Path,
    var: &dyn Fn(&str) -> Option<String>,
    kept: &[PathBuf],
) -> Result<AgentEntry, String> {
    let kind = AgentKind::parse(var("WORKROOM_AGENT_KIND").as_deref())?;
    let named = var("WORKROOM_AGENT_PROGRAM").filter(|s| !s.is_empty());
    let usual = kind.program();
    let program = match (&named, usual) {
        (Some(p), _) => find_program(p).ok_or(format!("the agent program {p} was not found"))?,
        (None, Some(name)) => find_program(name).ok_or(format!(
            "no `{name}` program was found on PATH; install {} or set WORKROOM_AGENT_PROGRAM",
            kind.name()
        ))?,
        (None, None) => {
            return Err(
                "agent.kind acp needs the program: set agent.program (WORKROOM_AGENT_PROGRAM)"
                    .into(),
            )
        }
    };
    let program = match kind {
        AgentKind::Copilot => copilot_native(&program).unwrap_or(program),
        _ => program,
    };
    let program_named = program_as_named(named.as_deref().or(usual).unwrap_or_default())
        .unwrap_or_else(|| program.clone());
    let args =
        match var("WORKROOM_AGENT_ARGS") {
            Some(s) if kind == AgentKind::Claude && !s.trim().is_empty() => return Err(
                "agent.args is for an ACP agent; Claude Code is started by Workroom's own words"
                    .into(),
            ),
            Some(s) if kind == AgentKind::Hermes && !s.trim().is_empty() => return Err(
                "agent.args is not for Hermes Agent: Workroom starts it in its ACP mode by Hermes' own start-up".into(),
            ),
            Some(s) => s.split_whitespace().map(str::to_string).collect(),
            None => kind.acp_args().iter().map(|s| s.to_string()).collect(),
        };
    let login_file = match var("WORKROOM_AGENT_LOGIN_FILE") {
        Some(s) if s == "none" || s.is_empty() => None,
        Some(s) => Some(PathBuf::from(s)),
        None => home_dir
            .zip(kind.sign_in())
            .map(|(h, file)| h.join(file))
            .filter(|p| p.exists()),
    };
    let egress = match var("WORKROOM_AGENT_EGRESS") {
        Some(s) => proxy::parse_places(&s)?,
        None => kind
            .egress()
            .iter()
            .map(|(h, p)| (h.to_string(), *p))
            .collect(),
    };
    let mut extra_ro = Vec::new();
    for item in var("WORKROOM_AGENT_EXTRA_RO")
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.is_empty())
    {
        let (src, dst) = item.split_once('=').ok_or(format!(
            "WORKROOM_AGENT_EXTRA_RO items are SRC=DST (got {item:?})"
        ))?;
        extra_ro.push((src.to_string(), dst.to_string()));
    }
    for (src, _) in &extra_ro {
        bind_place(src, home_dir, data, login_file.as_deref(), kept)?;
    }
    let hermes = if kind == AgentKind::Hermes {
        if var(MODEL_SERVER_VAR).is_none() {
            return Err(format!(
                "{} runs in Workroom on a model server of your own: add an account with kind = \"hermes\", \
                 base_url and model, and name that account in agent.kinds",
                kind.name()
            ));
        }
        let home =
            home_dir.ok_or("HOME is not set, so Hermes Agent's install cannot be checked")?;
        let home = settled(home);
        let mut private: Vec<PathBuf> = PRIVATE_FOLDERS
            .iter()
            .filter(|n| **n != ".hermes")
            .map(|n| home.join(n))
            .collect();
        private.push(data.to_path_buf());
        private.extend(login_file.iter().cloned());
        private.extend(kept.iter().cloned());
        Some(
            crate::hermes::find(&program, &home, &private)
                .map_err(|why| format!("{HERMES_INSTALL_PROBLEM}{why}"))?,
        )
    } else {
        None
    };
    let args = match &hermes {
        Some(h) => h.args(),
        None => args,
    };
    let mut tools = Vec::new();
    for item in var("WORKROOM_AGENT_TOOLS")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
    {
        tools.push(tool_folder(
            item,
            home_dir,
            data,
            login_file.as_deref(),
            kept,
        )?);
    }
    Ok(AgentEntry {
        id: kind.word().into(),
        kind,
        args,
        program,
        program_named,
        login_file,
        egress,
        extra_ro,
        tools,
        user_home: home_dir.map(Path::to_path_buf),
        rules: crate::rules::Rules::from_lookup(var)?,
        kept: kept.to_vec(),
        server: None,
        mcp: vec![],
        hermes,
    })
}

/// How [`agent_from_lookup`]'s refusal begins when it is Hermes Agent's install that cannot be used (`hermes::find`):
/// an install on this machine, not the settings, so the settings leave that agent out with the words and go on.
pub const HERMES_INSTALL_PROBLEM: &str = "Hermes Agent's install cannot be used: ";

/// Set, by the settings, for an agent that runs as a local-model account: Hermes Agent runs only as one
/// ([`AgentKind::needs_model_server`]). Never read from the environment of the program itself.
pub const MODEL_SERVER_VAR: &str = "WORKROOM_AGENT_MODEL_SERVER";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_in_is_shown_by_a_second_name_and_taken_out_without_being_touched() {
        let base = std::env::temp_dir().join(format!("workroom-shown-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("shown")).unwrap();
        let file = base.join("token");
        std::fs::write(&file, "secret").unwrap();
        // A link to the sign-in is followed first: the folder gets the file itself, never a link out of the sandbox.
        std::os::unix::fs::symlink(&file, base.join("via-link")).unwrap();
        let shown = SignInShown::try_new(&base.join("via-link"), &base.join("shown")).unwrap();
        assert!(!shown.is_shown(), "the trial name is taken away at once");
        shown.show().unwrap();
        let name = base.join("shown").join(SHOWN_LOGIN_NAME);
        let meta = std::fs::symlink_metadata(&name).unwrap();
        assert!(meta.is_file() && !meta.file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&name).unwrap(), "secret");
        shown.show().unwrap();
        shown.take_out().unwrap();
        shown.take_out().unwrap();
        assert!(!shown.is_shown());
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "secret",
            "the person's file stays as it was"
        );
        assert!(SignInShown::try_new(&base.join("none"), &base.join("shown")).is_err());
        assert!(
            SignInShown::try_new(&base, &base.join("shown")).is_err(),
            "a folder is not a sign-in"
        );
        assert!(Path::new(FENCED_LOGIN_FILE) == Path::new(FENCED_LOGIN_DIR).join(SHOWN_LOGIN_NAME));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_sign_in_renewed_while_shown_is_shown_in_its_place() {
        let base = std::env::temp_dir().join(format!("workroom-renewed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("shown")).unwrap();
        let file = base.join("token");
        std::fs::write(&file, "old").unwrap();
        let shown = SignInShown::try_new(&file, &base.join("shown")).unwrap();
        shown.show().unwrap();
        let name = base.join("shown").join(SHOWN_LOGIN_NAME);
        assert!(!shown.refresh().unwrap(), "the same file is left as it is");
        // Renewed the way programs write it: a new file renamed over the old one.
        std::fs::write(base.join("token.tmp"), "new").unwrap();
        std::fs::rename(base.join("token.tmp"), &file).unwrap();
        assert_eq!(
            std::fs::read_to_string(&name).unwrap(),
            "old",
            "a second name keeps the old file"
        );
        assert!(shown.refresh().unwrap());
        assert_eq!(std::fs::read_to_string(&name).unwrap(), "new");
        assert!(!shown.refresh().unwrap());
        let names: Vec<_> = std::fs::read_dir(base.join("shown"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(
            names,
            [std::ffi::OsString::from(SHOWN_LOGIN_NAME)],
            "no other name is left in the folder"
        );
        shown.take_out().unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A home folder with the places the rules know, a tool with `bin`, a tool without, and links.
    fn people_home() -> PathBuf {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let base = std::env::temp_dir().join(format!("workroom-tools-{}-{n}", std::process::id()));
        for d in [
            "me/node/bin",
            "me/plain",
            "me/.cargo/bin",
            "me/.ssh",
            "me/.local/share/workroom",
            "me/.local/bin",
            "me/signs",
            "me/brew/bin",
            "far/keys",
            "far/share",
        ] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        std::fs::write(base.join("me/signs/in.json"), "{}").unwrap();
        std::fs::write(base.join("me/brew/bin/socat"), "").unwrap();
        for (to, at) in [
            ("me/.ssh", "me/link-to-keys"),
            ("far/keys", "me/.gnupg"),
            ("me", "home-link"),
        ] {
            std::os::unix::fs::symlink(base.join(to), base.join(at)).unwrap();
        }
        std::fs::canonicalize(base).unwrap()
    }

    #[test]
    fn a_tool_folder_is_taken_unless_it_meets_private_files() {
        let base = people_home();
        let me = base.join("me");
        let data = me.join(".local/share/workroom");
        let sign_in = me.join("signs/in.json");
        let ask = |p: &str| tool_folder(p, Some(&me), &data, Some(&sign_in), &[]);
        let at = |p: &str| ask(me.join(p).to_str().unwrap());
        assert_eq!(at("node").unwrap(), me.join("node"));
        assert_eq!(at("plain").unwrap(), me.join("plain"));
        std::fs::create_dir(me.join(".m2")).unwrap();
        for (folder, why) in [
            ("", "whole home folder"),
            ("..", "whole home folder"),
            (".cargo", "~/.cargo"),
            (".cargo/bin", "~/.cargo"),
            ("link-to-keys", "~/.ssh"),
            (".local", "~/.local/share/keyrings"),
            (".local/share/workroom", "the data folder"),
            ("signs", "sign-in file"),
            ("signs/in.json", "not a folder"),
            (".m2", "~/.m2"),
            // ~/.gnupg is itself a link: the folder it leads to is refused by its own name too.
            ("../far/keys", "~/.gnupg"),
            ("../far", "~/.gnupg"),
            ("brew", "has a socat of its own"),
            ("gone", "No such file"),
        ] {
            let said = at(folder).unwrap_err();
            assert!(said.contains(why), "{folder}: {said}");
        }
        assert!(ask("/").unwrap_err().contains("whole home folder"));
        assert!(ask("node").unwrap_err().contains("absolute path"));
        // The home folder by the name of a link to it.
        let by_link = |p: &str| {
            let home = base.join("home-link");
            tool_folder(me.join(p).to_str().unwrap(), Some(&home), &data, None, &[])
        };
        assert!(by_link("node").is_ok());
        assert!(by_link("").unwrap_err().contains("whole home folder"));
        assert!(by_link(".cargo").unwrap_err().contains("~/.cargo"));
        // A private place that is not there yet, below a folder that is a link.
        std::fs::remove_dir_all(me.join(".local")).unwrap();
        std::fs::create_dir(me.join(".local")).unwrap();
        std::os::unix::fs::symlink(base.join("far/share"), me.join(".local/share")).unwrap();
        assert!(at("../far/share").unwrap_err().contains("keyrings"));
        let no_home = tool_folder(me.join("node").to_str().unwrap(), None, &data, None, &[]);
        assert!(no_home.unwrap_err().contains("HOME is not set"));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_tool_folder_that_meets_a_second_accounts_sign_in_is_refused() {
        let base = people_home();
        let me = base.join("me");
        let data = me.join(".local/share/workroom");
        // A second account's login folder, with a tool beside its sign-in and one inside it.
        for d in ["accounts/work/tools/bin", "accounts/tools/bin"] {
            std::fs::create_dir_all(me.join(d)).unwrap();
        }
        std::fs::write(me.join("accounts/work/.credentials.json"), "{}").unwrap();
        let default_sign_in = me.join("signs/in.json");
        let kept = vec![
            me.join("accounts/work"),
            me.join("accounts/work/.credentials.json"),
        ];
        let ask = |p: &str, kept: &[PathBuf]| {
            tool_folder(
                me.join(p).to_str().unwrap(),
                Some(&me),
                &data,
                Some(&default_sign_in),
                kept,
            )
        };
        // Without the accounts' places the rule knows the default sign-in only, and takes these folders.
        for folder in ["accounts", "accounts/work", "accounts/work/tools"] {
            assert!(ask(folder, &[]).is_ok(), "{folder}");
        }
        for folder in ["accounts", "accounts/work", "accounts/work/tools"] {
            let said = ask(folder, &kept).unwrap_err();
            assert!(
                said.contains("the sign-in of one of your accounts"),
                "{folder}: {said}"
            );
        }
        assert_eq!(
            ask("accounts/tools", &kept).unwrap(),
            me.join("accounts/tools")
        );
        // By the name of a link to the account's folder, too.
        std::os::unix::fs::symlink(me.join("accounts/work"), me.join("handy")).unwrap();
        assert!(ask("handy", &kept).is_err());
        // An agent that runs as the default login is held to the second account's places, at its start and before
        // each turn.
        let program = me.join("node/bin/agent");
        std::fs::write(&program, "").unwrap();
        let look = |tools: &Path, kept: &[PathBuf]| {
            let pairs = [
                (
                    "WORKROOM_AGENT_PROGRAM".to_string(),
                    program.to_string_lossy().into_owned(),
                ),
                (
                    "WORKROOM_AGENT_TOOLS".to_string(),
                    tools.to_string_lossy().into_owned(),
                ),
            ];
            agent_from_lookup(
                Some(&me),
                &data,
                &move |name| {
                    pairs
                        .iter()
                        .find(|(k, _)| k == name)
                        .map(|(_, v)| v.clone())
                },
                kept,
            )
        };
        let refused = look(&me.join("accounts"), &kept).unwrap_err();
        assert!(refused.contains("one of your accounts"), "{refused}");
        let mut agent = look(&me.join("accounts"), &[]).unwrap();
        assert_eq!(agent.check_tools(&data), Ok(()));
        agent.kept = kept;
        let later = agent.check_tools(&data).unwrap_err();
        assert!(later.contains("one of your accounts"), "{later}");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn usr_local_bin_is_not_shown_so_a_program_there_is_bound_by_its_file_or_refused() {
        use crate::mcp::McpServer;
        // The fence puts a folder of its own over /usr/local/bin (`fence::bwrap`); the rest of /usr is shown.
        assert_eq!(host_of(Path::new("/usr/local/bin/x"), &[]), None);
        assert_eq!(host_of(Path::new("/usr/local/bin"), &[]), None);
        assert!(host_of(Path::new("/usr/local/lib/x"), &[]).is_some());
        assert!(host_of(Path::new("/usr/bin/x"), &[]).is_some());
        // A program of this machine's /usr/local/bin that is not a script, and not in /usr/bin as well.
        let Some(found) = std::fs::read_dir("/usr/local/bin")
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                let name = p.file_name().unwrap();
                std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file())
                    && unseen_runner(p, &[]).is_none()
                    && !Path::new("/usr/bin").join(name).exists()
                    && p.to_str().is_some()
            })
        else {
            return;
        };
        let base = people_home();
        let me = base.join("me");
        let data = me.join(".local/share/workroom");
        let agent = AgentEntry {
            id: "claude".into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/x/claude".into(),
            program_named: "/x/claude".into(),
            login_file: None,
            egress: vec![],
            extra_ro: vec![],
            tools: vec![],
            user_home: Some(me.clone()),
            rules: crate::rules::Rules::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
        };
        let name = found.file_name().unwrap().to_str().unwrap();
        let by_name = McpServer::parse("local", name, &[], &[], "").unwrap();
        let err = agent.clone().with_mcp(&[by_name], &data).unwrap_err();
        assert!(
            err.contains("/usr/local/bin") && err.contains("does not show"),
            "{err}"
        );
        let by_path = McpServer::parse("local", found.to_str().unwrap(), &[], &[], "").unwrap();
        let with = agent.with_mcp(&[by_path], &data).unwrap();
        assert_eq!(
            with.mcp[0].command,
            format!("/opt/workroom/mcp-programs/local/{name}"),
            "shown by its one file, as the fence does not show it at its own path"
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_tasks_tools_are_resolved_as_the_fence_shows_them_and_a_remote_one_widens_that_entry_alone()
    {
        use crate::mcp::McpServer;
        let base = people_home();
        let me = base.join("me");
        let data = me.join(".local/share/workroom");
        for file in [
            "plain/docs-server",
            "node/bin/node-server",
            ".ssh/key-server",
            "signs/server",
        ] {
            std::fs::write(me.join(file), "#!/bin/sh\n").unwrap();
        }
        std::os::unix::fs::symlink(me.join(".ssh/key-server"), me.join("plain/innocent")).unwrap();
        let agent = AgentEntry {
            id: "claude".into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/x/claude".into(),
            program_named: "/x/claude".into(),
            login_file: Some(me.join("signs/in.json")),
            egress: vec![("api.anthropic.com".into(), 443)],
            extra_ro: vec![],
            tools: vec![me.join("node")],
            user_home: Some(me.clone()),
            rules: crate::rules::Rules::default(),
            kept: vec![me.join("signs")],
            server: None,
            mcp: vec![],
            hermes: None,
        };
        let program =
            |id: &str, command: &str| McpServer::parse(id, command, &[], &[], "").unwrap();
        let remote =
            McpServer::parse("search", "", &[], &[], "https://mcp.example.com/mcp").unwrap();
        let own = me.join("plain/docs-server");
        let with = agent
            .clone()
            .with_mcp(
                &[
                    program("docs", own.to_str().unwrap()),
                    program(
                        "in-tools",
                        me.join("node/bin/node-server").to_str().unwrap(),
                    ),
                    program("by-name", "node-server"),
                    program("system", "sh"),
                    remote.clone(),
                    remote.clone(),
                ],
                &data,
            )
            .unwrap();
        let shown: Vec<&str> = with.mcp.iter().map(|m| m.command.as_str()).collect();
        assert_eq!(
            shown[..3],
            [
                "/opt/workroom/mcp-programs/docs/docs-server",
                "/opt/workroom/tools/1/bin/node-server",
                "/opt/workroom/tools/1/bin/node-server"
            ]
        );
        assert!(
            shown[3].ends_with("/sh") && !shown[3].starts_with("/opt/"),
            "{shown:?}"
        );
        assert_eq!(
            with.mcp_binds(),
            vec![(
                own.to_string_lossy().into_owned(),
                "/opt/workroom/mcp-programs/docs/docs-server".to_string()
            )],
            "only a program the fence does not show already is bound, and as its one file"
        );
        assert_eq!(
            with.egress,
            vec![
                ("api.anthropic.com".to_string(), 443),
                ("mcp.example.com".to_string(), 443)
            ],
            "the remote server's place is added once"
        );
        assert_eq!(agent.egress.len(), 1, "and to no other entry");
        assert!(
            with.held_places().is_empty(),
            "Claude Code's are on its list"
        );
        // An ACP agent may not take remote servers: the place is held back until it says it does, and is not on
        // its list before.
        let acp = AgentEntry {
            kind: AgentKind::Acp,
            ..agent.clone()
        }
        .with_mcp(&[remote.clone(), remote.clone()], &data)
        .unwrap();
        assert_eq!(acp.egress, agent.egress);
        assert_eq!(
            acp.held_places(),
            vec![("mcp.example.com".to_string(), 443)]
        );
        let none = agent.clone().with_mcp(&[], &data).unwrap();
        assert_eq!(
            format!("{none:?}"),
            format!("{agent:?}"),
            "no tools changes nothing"
        );
        for (command, why) in [
            (me.join(".ssh/key-server"), "~/.ssh"),
            (me.join("plain/innocent"), "~/.ssh"),
            (me.join("signs/server"), "one of your accounts"),
            (me.join("signs/in.json"), "sign-in"),
            (data.join("x"), "data folder"),
            (me.join("plain/not-there"), "is not a file"),
            (me.join("plain"), "is not a file"),
        ] {
            let err = agent
                .clone()
                .with_mcp(&[program("bad", command.to_str().unwrap())], &data)
                .unwrap_err();
            assert!(
                err.contains(why) && err.contains("[mcp.bad]"),
                "{command:?}: {err}"
            );
        }
        let err = agent
            .clone()
            .with_mcp(&[program("bad", "no-such-program-here")], &data)
            .unwrap_err();
        assert!(
            err.contains("no program no-such-program-here was found"),
            "{err}"
        );
        // What the fence can run, not only what is a file here. A name on PATH that is a link into a home folder
        // finds nothing in the fence; a link within its tool folder does.
        let tool_bin = me.join("node/bin");
        std::os::unix::fs::symlink(&own, tool_bin.join("away")).unwrap();
        std::fs::create_dir_all(me.join("node/lib")).unwrap();
        std::fs::write(me.join("node/lib/near.js"), "#!/usr/bin/env node2\n").unwrap();
        std::os::unix::fs::symlink("../lib/near.js", tool_bin.join("near")).unwrap();
        // A script whose runner the fence finds (in the tool folder, by name), one whose runner it does not (by
        // name, or by a path in a home folder), and the same by an absolute command.
        std::fs::write(tool_bin.join("node2"), "\x7fELF").unwrap();
        std::fs::write(
            me.join("plain/lost.js"),
            "#!/usr/bin/env -S nodexyz-not-there --flag\n",
        )
        .unwrap();
        std::fs::write(
            me.join("plain/home-runner"),
            format!("#!{}\n", tool_bin.join("node2").display()),
        )
        .unwrap();
        std::fs::write(
            tool_bin.join("lost-by-name"),
            "#!/usr/bin/env nodexyz-not-there\n",
        )
        .unwrap();
        let fine = agent
            .clone()
            .with_mcp(&[program("near", "near")], &data)
            .unwrap();
        assert_eq!(fine.mcp[0].command, "/opt/workroom/tools/1/bin/near");
        // The system's own runners, also where /usr/bin/python3 leads through /etc/alternatives.
        if Path::new("/usr/bin/python3").exists() {
            for runner in ["#!/usr/bin/python3\n", "#!/usr/bin/env python3\n"] {
                std::fs::write(me.join("plain/py-server"), runner).unwrap();
                let py = me.join("plain/py-server");
                assert!(
                    agent
                        .clone()
                        .with_mcp(&[program("py", py.to_str().unwrap())], &data)
                        .is_ok(),
                    "{runner}"
                );
            }
        }
        for (command, why) in [
            (
                "away".to_string(),
                "leads where the sandbox does not show it",
            ),
            ("lost-by-name".to_string(), "run by `nodexyz-not-there`"),
            (
                me.join("plain/lost.js").to_string_lossy().into_owned(),
                "run by `nodexyz-not-there`",
            ),
            (
                me.join("plain/home-runner").to_string_lossy().into_owned(),
                "which the sandbox does not show",
            ),
        ] {
            let err = agent
                .clone()
                .with_mcp(&[program("bad", &command)], &data)
                .unwrap_err();
            assert!(
                err.contains(why) && err.contains("[mcp.bad]"),
                "{command}: {err}"
            );
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_bind_never_shows_a_sign_in() {
        let base = people_home();
        let me = base.join("me");
        let data = me.join(".local/share/workroom");
        let kept = [me.join("signs"), me.join("plain/other.json")];
        let with = |binds: &str| {
            let binds = binds.to_string();
            agent_from_lookup(
                Some(&me),
                &data,
                &move |name| match name {
                    "WORKROOM_AGENT_PROGRAM" => Some("/bin/sh".into()),
                    "WORKROOM_AGENT_LOGIN_FILE" => Some("none".into()),
                    "WORKROOM_AGENT_EXTRA_RO" => Some(binds.clone()),
                    _ => None,
                },
                &kept,
            )
        };
        assert!(with(&format!("{}=/opt/x", me.join("node").display())).is_ok());
        for src in [
            me.clone(),
            me.join("signs"),
            me.join("signs/in.json"),
            me.join("plain"),
        ] {
            let err = with(&format!("{}=/opt/x", src.display())).unwrap_err();
            assert!(
                err.contains("sign-in of one of your accounts"),
                "{src:?}: {err}"
            );
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_bind_never_shows_another_kinds_sign_in_or_a_private_folder() {
        let base = people_home();
        let me = base.join("me");
        let data = me.join(".local/share/workroom");
        for d in [".claude", ".copilot", ".gemini/antigravity-cli"] {
            std::fs::create_dir_all(me.join(d)).unwrap();
        }
        std::fs::write(me.join(".claude/.credentials.json"), "{}").unwrap();
        std::os::unix::fs::symlink(me.join("plain"), me.join("handy")).unwrap();
        let with = |kind: &str, binds: &str| {
            let (kind, binds) = (kind.to_string(), binds.to_string());
            agent_from_lookup(
                Some(&me),
                &data,
                &move |name| match name {
                    "WORKROOM_AGENT_KIND" => Some(kind.clone()),
                    "WORKROOM_AGENT_PROGRAM" => Some("/bin/sh".into()),
                    "WORKROOM_AGENT_LOGIN_FILE" => Some("none".into()),
                    "WORKROOM_AGENT_EXTRA_RO" => Some(binds.clone()),
                    _ => None,
                },
                &[],
            )
        };
        let bind = |p: &str| format!("{}=/opt/x", me.join(p).display());
        assert!(with("copilot", &bind("node")).is_ok());
        // A Copilot agent is shown nothing of Claude Code's sign-in, nor of any folder that holds keys.
        for (src, why) in [
            (".claude", "~/.claude"),
            (".claude/.credentials.json", "~/.claude"),
            (".gemini/antigravity-cli", "~/.gemini"),
            (".ssh", "~/.ssh"),
            ("link-to-keys", "~/.ssh"),
            (".local/share/workroom", "data folder"),
            ("", "~/."),
        ] {
            let err = with("copilot", &bind(src)).unwrap_err();
            assert!(err.contains(why), "{src}: {err}");
        }
        assert!(with("claude", &bind(".copilot")).is_err());
        // A folder of downloaded packages inside one of those holds no keys, and builds read it: it may be shown. Not
        // the folder above it, nor a link from there to a private place.
        for d in [".cargo/registry", ".cargo/git", ".m2/repository"] {
            std::fs::create_dir_all(me.join(d)).unwrap();
            assert!(with("copilot", &bind(d)).is_ok(), "{d}");
        }
        std::fs::create_dir_all(me.join(".cargo/registry/cache")).unwrap();
        assert!(with("copilot", &bind(".cargo/registry/cache")).is_ok());
        std::os::unix::fs::symlink(me.join(".ssh"), me.join(".cargo/registry/keys")).unwrap();
        for src in [".cargo", ".cargo/registry/keys", ".cargo/credentials.toml"] {
            assert!(with("copilot", &bind(src)).is_err(), "{src}");
        }
        // Before each turn the binds are looked at again: a link pointed elsewhere since is refused.
        let mut agent = with("copilot", &bind("handy")).unwrap();
        agent.kind = AgentKind::Copilot;
        assert_eq!(agent.check_tools(&data), Ok(()));
        std::fs::remove_file(me.join("handy")).unwrap();
        std::os::unix::fs::symlink(me.join(".claude"), me.join("handy")).unwrap();
        let later = agent.check_tools(&data).unwrap_err();
        assert!(later.contains("~/.claude"), "{later}");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_tool_folder_is_looked_at_again_before_a_turn() {
        let base = people_home();
        let me = base.join("me");
        let agent = AgentEntry {
            id: "claude".into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/x/claude".into(),
            program_named: "/x/claude".into(),
            login_file: None,
            egress: vec![],
            extra_ro: vec![],
            tools: vec![me.join("node")],
            user_home: Some(me.clone()),
            rules: crate::rules::Rules::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
        };
        let data = me.join(".local/share/workroom");
        assert_eq!(agent.check_tools(&data), Ok(()));
        std::fs::rename(me.join("node"), me.join("node-old")).unwrap();
        let gone = agent.check_tools(&data).unwrap_err();
        assert!(gone.contains("No such file") && gone.contains("start the program again"));
        std::os::unix::fs::symlink(me.join(".ssh"), me.join("node")).unwrap();
        assert!(agent.check_tools(&data).unwrap_err().contains("~/.ssh"));
        std::fs::remove_file(me.join("node")).unwrap();
        std::os::unix::fs::symlink(me.join("plain"), me.join("node")).unwrap();
        let moved = agent.check_tools(&data).unwrap_err();
        assert!(moved.contains("since the program was started"), "{moved}");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn each_kind_brings_its_own_program_words_places_and_sign_in() {
        let base = people_home();
        let me = base.join("me");
        let data = me.join(".local/share/workroom");
        let program = base.join("me/node/bin/agent");
        std::fs::write(&program, "").unwrap();
        let program = program.to_string_lossy().into_owned();
        let look = |pairs: &[(&str, &str)]| {
            let pairs: Vec<(String, String)> = pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            agent_from_lookup(
                Some(&me),
                &data,
                &move |name| {
                    pairs
                        .iter()
                        .find(|(k, _)| k == name)
                        .map(|(_, v)| v.clone())
                },
                &[],
            )
        };
        let copilot = look(&[
            ("WORKROOM_AGENT_KIND", "copilot"),
            ("WORKROOM_AGENT_PROGRAM", &program),
        ])
        .unwrap();
        assert_eq!(copilot.id, "copilot");
        assert_eq!(copilot.protocol(), Protocol::Acp);
        assert_eq!(copilot.args, ["--acp", "--stdio", "--no-auto-update"]);
        assert!(copilot
            .egress
            .contains(&("api.githubcopilot.com".to_string(), 443)));
        assert_eq!(copilot.login_file, None, "no sign-in file is there");
        assert_eq!(copilot.login_link(), Some(".copilot/config.json"));
        // The program's own sign-in file is used when it is there.
        std::fs::create_dir_all(me.join(".gemini/antigravity-cli")).unwrap();
        std::fs::write(
            me.join(".gemini/antigravity-cli/antigravity-oauth-token"),
            "",
        )
        .unwrap();
        let agy = look(&[
            ("WORKROOM_AGENT_KIND", "antigravity"),
            ("WORKROOM_AGENT_PROGRAM", &program),
            ("WORKROOM_AGENT_ARGS", "acp --sandbox"),
        ])
        .unwrap();
        assert_eq!(agy.args, ["acp", "--sandbox"]);
        assert_eq!(
            agy.login_file,
            Some(me.join(".gemini/antigravity-cli/antigravity-oauth-token"))
        );
        assert!(agy
            .egress
            .iter()
            .all(|(h, _)| h.ends_with(".googleapis.com")));
        let none = look(&[("WORKROOM_AGENT_KIND", "acp")]).unwrap_err();
        assert!(none.contains("needs the program"), "{none}");
        let args = look(&[
            ("WORKROOM_AGENT_PROGRAM", &program),
            ("WORKROOM_AGENT_ARGS", "--yolo"),
        ])
        .unwrap_err();
        assert!(args.contains("for an ACP agent"), "{args}");
        let claude = look(&[("WORKROOM_AGENT_PROGRAM", &program)]).unwrap();
        assert_eq!(
            (claude.kind, claude.egress),
            (
                AgentKind::Claude,
                vec![("api.anthropic.com".to_string(), 443)]
            )
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn copilots_npm_launcher_gives_way_to_its_native_program_and_a_script_without_its_runner_is_named(
    ) {
        let base = people_home();
        let me = base.join("me");
        let data = me.join(".local/share/workroom");
        let modules = me.join("lib/node_modules/@github");
        let loader = modules.join("copilot/npm-loader.js");
        std::fs::create_dir_all(loader.parent().unwrap()).unwrap();
        std::fs::write(&loader, "#!/usr/bin/env -S nodexyz-not-there --flag\n").unwrap();
        let look = |kind: &str, program: &Path| {
            let pairs = [
                ("WORKROOM_AGENT_KIND".to_string(), kind.to_string()),
                (
                    "WORKROOM_AGENT_PROGRAM".to_string(),
                    program.to_string_lossy().into_owned(),
                ),
            ];
            agent_from_lookup(
                Some(&me),
                &data,
                &move |name| {
                    pairs
                        .iter()
                        .find(|(k, _)| k == name)
                        .map(|(_, v)| v.clone())
                },
                &[],
            )
            .unwrap()
        };
        // Without the native program the launcher stays, and the reason it cannot run is told before a turn.
        let alone = look("copilot", &loader);
        assert_eq!(alone.program, std::fs::canonicalize(&loader).unwrap());
        let why = alone.program_problem().expect("node is not in the fence");
        assert!(
            why.contains("`nodexyz-not-there`") && why.contains("copilot-linux-ARCH"),
            "{why}"
        );
        // With it, beside the package as npm puts it, the native program is run.
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            other => other,
        };
        let native = modules.join(format!("copilot-linux-{arch}/copilot"));
        std::fs::create_dir_all(native.parent().unwrap()).unwrap();
        std::fs::write(&native, "\x7fELF").unwrap();
        let found = look("copilot", &loader);
        assert_eq!(found.program, std::fs::canonicalize(&native).unwrap());
        assert_eq!(found.program_problem(), None);
        // Another kind keeps the program it is given.
        assert_eq!(look("acp", &loader).program, alone.program);
        // A script whose runner is in /usr, or a program that is not a script, has no problem to tell.
        let script = me.join("agent.py");
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        assert_eq!(look("acp", &script).program_problem(), None);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn tool_folders_come_first_on_the_agents_path() {
        let base = people_home();
        let mut agent = AgentEntry {
            id: "claude".into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/x/claude".into(),
            program_named: "/x/claude".into(),
            login_file: None,
            egress: vec![],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: crate::rules::Rules::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
        };
        assert_eq!(agent.fenced_path(), None);
        agent.tools = vec![base.join("me/node"), base.join("me/plain")];
        assert_eq!(
            agent.fenced_path().unwrap(),
            "/opt/workroom/tools/1/bin:/opt/workroom/tools/2:/usr/local/bin:/usr/bin:/bin"
        );
        assert_eq!(
            agent.tool_binds()[1],
            (
                base.join("me/plain").to_string_lossy().into_owned(),
                "/opt/workroom/tools/2".to_string()
            )
        );
        std::fs::remove_dir_all(base).unwrap();
    }
}
