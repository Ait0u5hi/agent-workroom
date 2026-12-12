//! The agent program as it is started: the program itself, its sign-in file, its places on the network, and the tool
//! folders the person lets it use. Each is shown read-only in the sandbox. The sign-in file is never opened here.

use std::path::{Path, PathBuf};

/// Where the agent program is shown inside the fence. Not under `/usr/local/bin`: that folder is read-only there.
pub const FENCED_AGENT_DIR: &str = "/opt/workroom/agent";
/// Where the host's sign-in file is shown inside the fence, read-only. The login folder holds a link to it.
pub const FENCED_LOGIN_FILE: &str = "/run/workroom-login/credentials.json";
/// The name the agent program looks for in its own settings folder.
pub const LOGIN_LINK_NAME: &str = ".credentials.json";
/// Where the person's tool folders are shown inside the fence: `/opt/workroom/tools/1` and so on. Not at their own path:
/// the agent program closes people's home folders to its commands, and that is where such tools are installed.
const FENCED_TOOLS_DIR: &str = "/opt/workroom/tools";
/// Where Debian and its kin keep the links behind `awk`, `cc`, `which` and others: `/usr/bin/cc` leads here, and from
/// here back into `/usr`. Without it those commands are not found in the fence. It holds links only.
pub const SYSTEM_LINKS: &str = "/etc/alternatives";
/// The programs' places inside the fence when there are no tool folders (the fence sets the same).
const FENCED_PATH: &str = "/usr/local/bin:/usr/bin:/bin";
/// Folders of a home folder that hold keys or sign-ins of well-known programs. None is shown to an agent as tools.
const PRIVATE_FOLDERS: [&str; 18] = [
    ".aws",
    ".azure",
    ".cargo",
    ".claude",
    ".codex",
    ".config",
    ".docker",
    ".gem",
    ".gemini",
    ".gnupg",
    ".gradle",
    ".kube",
    ".local/share/keyrings",
    ".m2",
    ".mozilla",
    ".password-store",
    ".ssh",
    ".terraform.d",
];
/// Programs that the fence's way to the network and the agent's command sandbox find by name. A tool folder comes
/// first on PATH, so one with its own copy of any of these would stand in for the system's.
const NEEDED_FROM_THE_SYSTEM: [&str; 5] = ["bash", "bwrap", "sh", "sleep", "socat"];

/// The one agent started today: the normal `claude` program in its headless stream mode.
#[derive(Debug, Clone)]
pub struct AgentEntry {
    pub id: String,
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
}

impl AgentEntry {
    /// The rules on tool folders once more, before a turn: each folder is bound by its path every time the program
    /// starts, and may have gone or changed since this program was started.
    pub fn check_tools(&self, data: &Path) -> Result<(), String> {
        for dir in &self.tools {
            let now = tool_folder(
                &dir.to_string_lossy(),
                self.user_home.as_deref(),
                data,
                self.login_file.as_deref(),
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

    /// The path of the program inside the fence.
    pub fn fenced_program(&self) -> String {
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

/// Where a tool folder's programs are: its `bin`, or the folder itself when it has none.
fn programs_of(folder: &Path) -> PathBuf {
    Some(folder.join("bin"))
        .filter(|b| b.is_dir())
        .unwrap_or_else(|| folder.to_path_buf())
}

/// Where a path leads, links resolved, also when its last parts do not exist yet.
fn settled(path: &Path) -> PathBuf {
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
/// it, this program's data folder, the agent's sign-in. This catches the plain mistakes; it does not look through the folder.
fn tool_folder(
    text: &str,
    user_home: Option<&Path>,
    data: &Path,
    login_file: Option<&Path>,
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

/// The agent entry from the environment, with the defaults for the normal `claude` program.
///   WORKROOM_AGENT_PROGRAM     the program (default: `claude` found on PATH)
///   WORKROOM_AGENT_LOGIN_FILE  its sign-in file, or `none` (default: ~/.claude/.credentials.json when it is there)
///   WORKROOM_AGENT_EGRESS      host:port,... (default: api.anthropic.com:443; empty: no network)
///   WORKROOM_AGENT_TOOLS       DIR:DIR... folders with tools every agent may use, shown read-only and put on its PATH
///   WORKROOM_AGENT_EXTRA_RO    SRC=DST,... more read-only binds
///
/// `data` is this program's data folder by its real path.
pub fn agent_from_env(home_dir: Option<&Path>, data: &Path) -> Result<AgentEntry, String> {
    agent_from_lookup(home_dir, data, &|name| std::env::var(name).ok())
}

/// The same as [`agent_from_env`], with each variable read through `var`: the command line uses it to put the
/// settings file behind the environment. `var` gives `Some("")` for a value that is set and empty.
pub fn agent_from_lookup(
    home_dir: Option<&Path>,
    data: &Path,
    var: &dyn Fn(&str) -> Option<String>,
) -> Result<AgentEntry, String> {
    let named = var("WORKROOM_AGENT_PROGRAM").filter(|s| !s.is_empty());
    let program = match &named {
        Some(p) => find_program(p).ok_or(format!("the agent program {p} was not found"))?,
        None => find_program("claude").ok_or(
            "no `claude` program was found on PATH; install Claude Code or set WORKROOM_AGENT_PROGRAM",
        )?,
    };
    let program_named =
        program_as_named(named.as_deref().unwrap_or("claude")).unwrap_or_else(|| program.clone());
    let login_file = match var("WORKROOM_AGENT_LOGIN_FILE") {
        Some(s) if s == "none" || s.is_empty() => None,
        Some(s) => Some(PathBuf::from(s)),
        None => home_dir
            .map(|h| h.join(".claude").join(LOGIN_LINK_NAME))
            .filter(|p| p.exists()),
    };
    let egress = match var("WORKROOM_AGENT_EGRESS") {
        Some(s) => proxy::parse_places(&s)?,
        None => vec![("api.anthropic.com".to_string(), 443)],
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
    let mut tools = Vec::new();
    for item in var("WORKROOM_AGENT_TOOLS")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
    {
        tools.push(tool_folder(item, home_dir, data, login_file.as_deref())?);
    }
    Ok(AgentEntry {
        id: "claude".into(),
        program,
        program_named,
        login_file,
        egress,
        extra_ro,
        tools,
        user_home: home_dir.map(Path::to_path_buf),
        rules: crate::rules::Rules::from_lookup(var)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let ask = |p: &str| tool_folder(p, Some(&me), &data, Some(&sign_in));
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
            tool_folder(me.join(p).to_str().unwrap(), Some(&home), &data, None)
        };
        assert!(by_link("node").is_ok());
        assert!(by_link("").unwrap_err().contains("whole home folder"));
        assert!(by_link(".cargo").unwrap_err().contains("~/.cargo"));
        // A private place that is not there yet, below a folder that is a link.
        std::fs::remove_dir_all(me.join(".local")).unwrap();
        std::fs::create_dir(me.join(".local")).unwrap();
        std::os::unix::fs::symlink(base.join("far/share"), me.join(".local/share")).unwrap();
        assert!(at("../far/share").unwrap_err().contains("keyrings"));
        let no_home = tool_folder(me.join("node").to_str().unwrap(), None, &data, None);
        assert!(no_home.unwrap_err().contains("HOME is not set"));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_tool_folder_is_looked_at_again_before_a_turn() {
        let base = people_home();
        let me = base.join("me");
        let agent = AgentEntry {
            id: "claude".into(),
            program: "/x/claude".into(),
            program_named: "/x/claude".into(),
            login_file: None,
            egress: vec![],
            extra_ro: vec![],
            tools: vec![me.join("node")],
            user_home: Some(me.clone()),
            rules: crate::rules::Rules::default(),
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
    fn tool_folders_come_first_on_the_agents_path() {
        let base = people_home();
        let mut agent = AgentEntry {
            id: "claude".into(),
            program: "/x/claude".into(),
            program_named: "/x/claude".into(),
            login_file: None,
            egress: vec![],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: crate::rules::Rules::default(),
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
