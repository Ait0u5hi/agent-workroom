//! Where a program and its tool folders are found on the host and shown inside the sandbox, and the folders
//! that are never shown.

use super::*;

/// The places of the fence's PATH, as paths inside the fence: each tool folder's programs, then the system's.
pub(super) fn fenced_places(tools: &[PathBuf]) -> Vec<String> {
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
pub(super) fn host_of(fenced: &Path, tools: &[PathBuf]) -> Option<PathBuf> {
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
pub(super) fn unseen_runner(program: &Path, tools: &[PathBuf]) -> Option<String> {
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
pub(super) fn script_problem(command: &str, runner: &str) -> String {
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
pub(super) fn tool_folder(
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
pub(super) fn bind_place(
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
