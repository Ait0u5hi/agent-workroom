//! The wall: meant to keep the agent's sign-in away from the agent's own tools.
//!
//! The agent program needs its sign-in file; its tools do not. One managed settings file is shown read-only inside every
//! sandbox, at the place the program reads managed settings from. Those outrank every settings file an agent could
//! write. The file switches on the program's own command sandbox, its deny rules and its block on reads outside the work
//! folder. It also names one hook: this program again, as `workroom wall-hook`, asked before every tool call.
//!
//! - **Not proven.** Ordinary work with the real program goes on under these settings. Nothing has tried to get past them.
//! - It rests on the agent program's own features, so a new version of that program can change what it does.
//! - File tools are held by rules that look at a path before the read, not by the operating system.
//! - One source outranks the file: settings an organisation sends to its accounts ([`REMOTE_SETTINGS`]).
//! - The sign-in file is not opened here: the settings name places, and the check looks at names and links.

use serde_json::{json, Value};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

/// Where the program looks for managed settings on Linux. The whole folder is bound, not the file alone: the
/// program merges other files it finds in that folder.
pub const FENCED_SETTINGS_DIR: &str = "/etc/claude-code";
/// Where this program is shown inside the fence for the hook. `/usr/local/bin` is read-only there before the binds.
pub const FENCED_WORKROOM: &str = "/opt/workroom/wall/workroom";
/// The folder the host's sign-in file is shown in (`entry::FENCED_LOGIN_FILE` lies in it).
const SIGN_IN_DIR: &str = "/run/workroom-login";
/// Set as `GIT_DIR` where a sandbox has no view of the repository (a quick chat), so the program's own git calls read
/// no repository that the agent made. It does not exist.
pub const NO_GIT_DIR: &str = "/nonexistent/workroom-no-git";
/// Where the program keeps settings that the account's organisation sent it, in its own settings folder. By its docs
/// the highest-ranked managed source "that delivers at least one policy key" is used and the rest are ignored, so
/// with such settings the wall may be off. Personal accounts have none.
pub const REMOTE_SETTINGS: &str = "remote-settings.json";
/// The version of the agent program the wall was proven with, by real turns. None: not proven yet.
pub const PROVEN_WITH: Option<&str> = None;

/// The managed settings as data. `home` is this program's data folder by its real path.
/// The settings name paths inside rules, so a home with a character that means something in a rule is refused.
pub fn settings(home: &Path) -> Result<Value, String> {
    let login = home.join("login");
    let login = login
        .to_str()
        .filter(|s| s.starts_with('/') && s.chars().all(plain_in_a_rule))
        .ok_or(format!(
            "the data folder {} has a character that cannot stand in a rule; use a path of letters, digits, spaces and . _ - + @ = ,",
            home.display()
        ))?;
    // In a permission rule an absolute path starts with two slashes; one slash would mean the settings' own folder.
    let rule = |tool: &str, path: &str| format!("{tool}(/{path})");
    let mut deny = vec![
        rule("Read", &format!("{SIGN_IN_DIR}/**")),
        rule("Edit", &format!("{SIGN_IN_DIR}/**")),
        rule("Edit", &format!("{FENCED_SETTINGS_DIR}/**")),
        // The agent does not put itself in plan mode: the person chooses a task's mode, and Workroom holds it.
        "EnterPlanMode".to_string(),
    ];
    // Every name in a session's settings folder but its plans folder, where plan mode writes its plan.
    for name in NOT_PLANS {
        deny.push(rule("Edit", &format!("{login}/*/{name}")));
    }
    for name in [
        ".credentials.json",
        ".claude.json*",
        "backups/**",
        "sessions/*.key",
    ] {
        deny.push(rule("Read", &format!("{login}/*/{name}")));
    }
    Ok(json!({
        "sandbox": {
            "enabled": true,
            "failIfUnavailable": true,
            "allowUnsandboxedCommands": false,
            "autoAllowBashIfSandboxed": false,
            // The program's sandboxing page ("Keep developers from widening the policy") names the switches that a
            // lower settings file can turn on unless managed settings set them, each of which weakens the sandbox,
            // and the two locks on lists. All are set here, the two for macOS too. The program reads a settings file
            // from its own folder, which is inside the fence, so the wall must not rest on that file staying as it is.
            "enableWeakerNestedSandbox": false,
            "enableWeakerNetworkIsolation": false,
            "allowNestedUserNamespaces": false,
            "allowAppleEvents": false,
            "credentials": {"files": [{"path": SIGN_IN_DIR, "mode": "deny"}]},
            "filesystem": {"disabled": false, "allowManagedReadPathsOnly": true, "denyRead": [
                SIGN_IN_DIR,
                format!("{login}/*/.claude.json*"),
                format!("{login}/*/backups"),
                format!("{login}/*/sessions/*.key"),
            ]},
            "network": {
                "allowManagedDomainsOnly": true,
                "allowedDomains": [],
                "allowAllUnixSockets": false,
                "allowLocalBinding": false,
            },
        },
        "permissions": {
            "deny": deny,
            "blockReadsOutsideWorkingDirectories": true,
            "blockWritesOutsideWorkingDirectories": true,
        },
        // The program's notes to itself are files in the settings folder too.
        "autoMemoryEnabled": false,
        "allowManagedPermissionRulesOnly": true,
        "allowManagedHooksOnly": true,
        "disableSkillShellExecution": true,
        "strictPluginOnlyCustomization": true,
        "hooks": {"PreToolUse": [{"matcher": "*", "hooks": [{
            "type": "command",
            "command": FENCED_WORKROOM,
            "args": ["wall-hook", "--protect", SIGN_IN_DIR, "--protect", FENCED_SETTINGS_DIR, "--settings", login],
            "timeout": 20,
            // Without this the call goes ahead when the hook cannot start, crashes or takes too long.
            "onFailure": "block",
        }]}]},
    }))
}

/// Patterns for the names at the top of a session's settings folder, together every name but `plans`, for the deny
/// rules on edits there. The program matches a rule's path as a `.gitignore` line does: a rule that names a folder
/// holds everything below it, so `s7/*` would close `s7/plans/` too. It matches in any letter case, and takes
/// `[a-o]` as a set of letters but not `[!p]` or `[^p]` as "not p" (Claude Code 2.1.352, by real tool calls). So the
/// letters are spelled out: a name that starts with something else (a letter outside a-z, `+`, a space) is left to
/// the hook and to `blockWritesOutsideWorkingDirectories`, which refuse every write there but a plan file's.
const NOT_PLANS: [&str; 15] = [
    "[a-o]*",
    "[q-z]*",
    "[0-9]*",
    "[._~-]*",
    "p",
    "p[a-km-z0-9._~-]*",
    "pl",
    "pl[b-z0-9._~-]*",
    "pla",
    "pla[a-mo-z0-9._~-]*",
    "plan",
    "plan[a-rt-z0-9._~-]*",
    "plans?*",
    // Inside the plans folder: only files, no folder of their own.
    "plans/*/*",
    "plans/.*",
];

fn plain_in_a_rule(c: char) -> bool {
    c.is_alphanumeric() || "/ ._-+@=,".contains(c)
}

/// What the Sandbox tab and the record say about the wall.
pub fn lines(replaced: bool) -> Vec<String> {
    if replaced {
        return vec![format!(
            "wall: changed by whoever started this program (an extra bind at {FENCED_SETTINGS_DIR} or {FENCED_WORKROOM})"
        )];
    }
    vec![
        "wall: the agent's commands run in a second sandbox, with no network and without the sign-in".into(),
        "wall: the agent's file tools are refused outside the work folder and at the sign-in".into(),
        match PROVEN_WITH {
            Some(v) => format!("wall: proven with claude {v}"),
            None => "wall: switched on, not yet proven by a test with the real agent program".into(),
        },
    ]
}

/// Does an extra bind of the operator's sit at, under or over the wall's settings or its check?
pub fn replaced_by(extra: &[(String, String)]) -> bool {
    [FENCED_SETTINGS_DIR, FENCED_WORKROOM]
        .iter()
        .any(|at| replaced_by_at(extra, at))
}

/// Does an extra bind of the operator's sit at, under or over the place `at`?
pub fn replaced_by_at(extra: &[(String, String)], at: &str) -> bool {
    extra.iter().any(|(_, dst)| {
        let dst = Path::new(dst);
        dst.starts_with(at) || Path::new(at).starts_with(dst)
    })
}

/// Remove what the agent program's command sandbox leaves behind when it is ended mid-command: at a path it denies
/// writes to and where nothing was, it puts an empty read-only file (its docs: "0-byte read-only files appear in
/// your project"). Only called when nothing of the session runs any more. A file goes only when it is empty, has no
/// write permission and is not in the task's worktree; only the top folder and `.claude` are looked at, which is
/// where those paths are. Returns the names.
pub fn drop_placeholders(work: &Path, worktree: &Path) -> Vec<String> {
    let mut gone = Vec::new();
    for sub in ["", ".claude"] {
        let dir = work.join(sub);
        // A link in place of the folder would lead out of the work copy.
        if !std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            let rel = Path::new(sub).join(entry.file_name());
            if meta.is_file()
                && meta.len() == 0
                && meta.permissions().mode() & 0o222 == 0
                && std::fs::symlink_metadata(worktree.join(&rel)).is_err()
                && std::fs::remove_file(entry.path()).is_ok()
            {
                gone.push(rel.to_string_lossy().into_owned());
            }
        }
    }
    drop_nested(work, worktree, &mut gone);
    gone.sort();
    gone
}

/// How many entries of the work copy are looked at for a `.claude` folder below its top.
const NESTED_LOOKED: usize = 100_000;
/// How deep.
const NESTED_DEPTH: usize = 12;
/// Folders that hold what tools made, not where an agent runs its commands.
const NOT_ENTERED: [&str; 4] = [".git", "node_modules", "target", ".venv"];
/// The empty folder the agent program leaves in such a `.claude` folder besides its placeholders.
const CC_WRITES: &str = ".cc-writes";

/// The agent program's command sandbox also makes a `.claude` folder in a folder below the top where a command was
/// started (`crates/.claude`), for its placeholders. Once they are gone the folder is left empty, and an empty
/// folder in a place a build looks through (Cargo's `members = ["crates/*"]`) breaks the build. Such a folder goes,
/// with any placeholder in it, when nothing else is in it. A link is never followed.
fn drop_nested(work: &Path, worktree: &Path, gone: &mut Vec<String>) {
    let mut looked = 0;
    let mut stack: Vec<(PathBuf, usize)> = vec![(PathBuf::new(), 0)];
    let mut found = Vec::new();
    while let Some((rel, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(work.join(&rel)) else {
            continue;
        };
        for entry in entries.flatten() {
            looked += 1;
            if looked > NESTED_LOOKED {
                break;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if !kind.is_dir() {
                continue;
            }
            let name = entry.file_name();
            let child = rel.join(&name);
            if name == ".claude" {
                if depth > 0 {
                    found.push(child);
                }
            } else if depth < NESTED_DEPTH && !NOT_ENTERED.iter().any(|n| name.as_os_str() == *n) {
                stack.push((child, depth + 1));
            }
        }
    }
    for rel in found {
        let dir = work.join(&rel);
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let inner = rel.join(entry.file_name());
            // The agent program also leaves an empty `.cc-writes` folder there. Empty, it holds nothing of anyone's,
            // so it goes even when the worktree has it already (it came back before this was done). Never a link.
            if entry.file_name() == CC_WRITES
                && entry.file_type().is_ok_and(|t| t.is_dir())
                && std::fs::remove_dir(entry.path()).is_ok()
            {
                gone.push(format!("{}/", inner.to_string_lossy()));
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_file()
                && meta.len() == 0
                && meta.permissions().mode() & 0o222 == 0
                && std::fs::symlink_metadata(worktree.join(&inner)).is_err()
                && std::fs::remove_file(entry.path()).is_ok()
            {
                gone.push(inner.to_string_lossy().into_owned());
            }
        }
        // `remove_dir` takes only an empty folder.
        if std::fs::remove_dir(&dir).is_ok() {
            gone.push(format!("{}/", rel.to_string_lossy()));
        }
    }
}

// ---------------------------------------------------------------------- the check before every tool call

/// The places the check keeps tools away from.
#[derive(Debug, Default)]
struct Places {
    /// Nothing in these is read or written.
    closed: Vec<PathBuf>,
    /// The folder that holds the sessions' settings folders: no writes, and no reads of the closed names.
    settings: Option<PathBuf>,
}

/// Tools that only read. A tool that is not in this list is treated as one that writes.
const READERS: [&str; 5] = ["Read", "Grep", "Glob", "LS", "NotebookRead"];
/// Tools that look through everything below the path they are given.
const SEARCHERS: [&str; 3] = ["Grep", "Glob", "LS"];
/// The tools that may write a plan file ([`is_plan_file`]), and nothing else in the settings folder.
const PLAN_WRITERS: [&str; 3] = ["Write", "Edit", "MultiEdit"];
/// The folder of a session's settings folder where Claude Code keeps its plans (its default; its `plansDirectory`
/// setting can only name a folder in the project, which Workroom would commit).
const PLANS: &str = "plans";
/// A request larger than this is refused unread.
const MAX_REQUEST: u64 = 64 << 20;

/// `workroom wall-hook --protect PLACE ... --settings FOLDER`, with the request as JSON on standard input.
/// Exit 0 and no words: the program goes on as it would without the check. Exit 2: the call is refused, and the
/// words on standard error are the reason. Whatever goes wrong here refuses.
pub fn hook_main(args: &[String], input: &mut dyn Read) -> (u8, String) {
    let refuse = |why: String| (2, format!("workroom: {why}"));
    let places = match parse_places(args) {
        Ok(p) => p,
        Err(why) => return refuse(why),
    };
    let mut text = Vec::new();
    match input.take(MAX_REQUEST + 1).read_to_end(&mut text) {
        Ok(_) if text.len() as u64 <= MAX_REQUEST => {}
        _ => return refuse("the request could not be read".into()),
    }
    let Ok(request) = serde_json::from_slice::<Value>(&text) else {
        return refuse("the request is not JSON".into());
    };
    match check(&request, &places) {
        Ok(()) => (0, String::new()),
        Err(why) => refuse(why),
    }
}

fn parse_places(args: &[String]) -> Result<Places, String> {
    let mut places = Places::default();
    let mut it = args.iter();
    while let Some(word) = it.next() {
        let value = it
            .next()
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or(format!("{word} needs a full path"))?;
        match word.as_str() {
            "--protect" => places.closed.push(value),
            "--settings" => places.settings = Some(value),
            _ => return Err(format!("unknown word {word}")),
        }
    }
    if places.closed.is_empty() || places.settings.is_none() {
        return Err("the check was not told what to protect".into());
    }
    Ok(places)
}

fn check(request: &Value, places: &Places) -> Result<(), String> {
    let tool = request["tool_name"]
        .as_str()
        .filter(|t| !t.is_empty())
        .ok_or("the request names no tool")?;
    let input = request["tool_input"]
        .as_object()
        .ok_or("the request has no tool input")?;
    let text_of = |key: &str| -> Result<Option<&str>, String> {
        match input.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s)),
            Some(_) => Err(format!("{key} is not text")),
        }
    };
    let cwd = request["cwd"].as_str().map(PathBuf::from);
    let full = |base: Option<&Path>, text: &str| -> Result<PathBuf, String> {
        if text == "~" || text.starts_with("~/") {
            return Err("give the full path instead of ~".into());
        }
        let path = Path::new(text);
        if path.is_absolute() {
            return Ok(path.to_path_buf());
        }
        base.map(|b| b.join(path))
            .filter(|p| p.is_absolute())
            .ok_or("a path that is not a full path, and no folder to start from".into())
    };

    let searches = SEARCHERS.contains(&tool);
    let reads = READERS.contains(&tool);
    let mut paths = Vec::new();
    for key in ["file_path", "filePath", "notebook_path", "path"] {
        if let Some(text) = text_of(key)? {
            paths.push(full(cwd.as_deref(), text)?);
        }
    }
    // A search without a path starts in the current folder.
    if searches && paths.is_empty() {
        paths.push(full(
            None,
            &cwd.as_ref()
                .map_or(String::new(), |c| c.to_string_lossy().into_owned()),
        )?);
    }
    // A file pattern can carry a folder of its own. Grep's `pattern` is the text it looks for, not a file pattern.
    let root = paths.first().cloned().or_else(|| cwd.clone());
    for key in ["pattern", "glob"] {
        if key == "pattern" && tool == "Grep" {
            continue;
        }
        if let Some(text) = text_of(key)? {
            let lead = fixed_lead(text)?;
            // Grep's `glob` picks files below the folder it searches: `/*.toml` there is not the top of the disk.
            if tool == "Grep" && lead == "/" {
                continue;
            }
            paths.push(full(root.as_deref(), lead)?);
        }
    }

    let closed: Vec<PathBuf> = both_forms(&places.closed)?;
    let settings: Vec<PathBuf> = both_forms(places.settings.as_slice())?;
    // `..` after a link can be read in two ways: follow the link first, or tidy the text first. The program may do
    // either, so both places are looked at.
    let mut forms = Vec::new();
    for path in &paths {
        forms.push(resolve(path)?);
        forms.push(resolve(&tidied(path))?);
    }
    for real in &forms {
        // A tool that is not known may look through what it is given.
        let looks_below = searches || !reads;
        for place in &closed {
            if real.starts_with(place) || (looks_below && place.starts_with(real)) {
                return Err("this place is closed to the agent's tools".into());
            }
        }
        for place in &settings {
            if looks_below && place.starts_with(real) {
                return Err(
                    "this folder holds the agent's own settings; search in the work folder".into(),
                );
            }
            if let Ok(below) = real.strip_prefix(place) {
                if !reads && !(PLAN_WRITERS.contains(&tool) && is_plan_file(real, below)) {
                    return Err("the agent's own settings folder is not written by tools".into());
                }
                if closed_name(below, searches) {
                    return Err(
                        "this part of the agent's own settings folder is closed to tools".into(),
                    );
                }
            }
        }
    }
    Ok(())
}

/// The part of a file pattern before its first wildcard, up to the last whole folder name. A pattern that could
/// leave the folder it starts in after a wildcard is refused: its place cannot be told from its text.
fn fixed_lead(pattern: &str) -> Result<&str, String> {
    if pattern.split(['/', '{', '}', ',']).any(|part| part == "..")
        || (pattern.contains('{') && pattern.split(['/', '{', '}', ',']).any(|part| part == "."))
        || pattern.contains("{/")
        || pattern.contains(",/")
    {
        return Err("a file pattern must stay in the folder it starts in".into());
    }
    let wild = pattern
        .find(['*', '?', '[', '{', '!', '(', '\\'])
        .unwrap_or(pattern.len());
    if wild == pattern.len() {
        return Ok(pattern);
    }
    Ok(&pattern[..pattern[..wild].rfind('/').map_or(0, |i| i + 1)])
}

/// Is this a plan file of a session: `s7/plans/NAME.md`, given from the folder that holds the sessions' settings
/// folders, with no folder below `plans`? In plan mode Claude Code writes its plan there with its own Write and Edit
/// tools, and shows the person that file when it asks to leave plan mode. The program loads no setting, hook,
/// instruction or tool from that folder. `real` is the whole path: a file that is there must be a plain file with no
/// other name (a hard link would write another file of the folder through this name). Both forms of a path are
/// checked, so a link on the way passes only when it also leads to such a file.
fn is_plan_file(real: &Path, below: &Path) -> bool {
    let parts: Vec<&std::ffi::OsStr> = below
        .components()
        .map(|c| match c {
            Component::Normal(name) => Some(name),
            _ => None,
        })
        .collect::<Option<_>>()
        .unwrap_or_default();
    let [_, plans, name] = parts.as_slice() else {
        return false;
    };
    let name = name.to_string_lossy();
    if *plans != PLANS || name.starts_with('.') || !name.ends_with(".md") || name.len() <= 3 {
        return false;
    }
    match std::fs::symlink_metadata(real) {
        Ok(m) => {
            use std::os::unix::fs::MetadataExt;
            m.file_type().is_file() && m.nlink() == 1
        }
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Is this path, given from the folder that holds the sessions' settings folders, one that tools may not read?
/// `s7/projects/...` is open: the program saves long output there and reads it back with its own Read tool.
fn closed_name(below: &Path, searches: bool) -> bool {
    let parts: Vec<String> = below
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let Some(name) = parts.get(1) else {
        // The folder of one session, or the folder of all of them: a search there would go through everything.
        return searches;
    };
    name == ".credentials.json"
        || name.starts_with(".claude.json")
        || name == "backups"
        || (name == "sessions" && (searches || parts.last().is_some_and(|p| p.ends_with(".key"))))
}

/// Each place as it was given and with its links followed.
fn both_forms(places: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut out = places.to_vec();
    for p in places {
        let real = resolve(p)?;
        if !out.contains(&real) {
            out.push(real);
        }
    }
    Ok(out)
}

/// Where a path leads, following links by name. No file is opened. A part that does not exist is kept as written
/// (a file about to be made). Anything that goes through /proc is refused: its links lead to other views of the disk.
fn resolve(path: &Path) -> Result<PathBuf, String> {
    let mut todo: Vec<PathBuf> = parts_of(path);
    let mut at = PathBuf::from("/");
    let mut links = 0;
    while let Some(part) = todo.pop() {
        if part == Path::new("..") {
            at.pop();
            continue;
        }
        let next = at.join(&part);
        if next.starts_with("/proc") {
            return Err("paths through /proc are closed to the agent's tools".into());
        }
        match std::fs::symlink_metadata(&next) {
            Ok(m) if m.file_type().is_symlink() => {
                links += 1;
                if links > 40 {
                    return Err("too many links".into());
                }
                let to = std::fs::read_link(&next)
                    .map_err(|_| "a link on the way cannot be followed".to_string())?;
                if to.is_absolute() {
                    at = PathBuf::from("/");
                }
                todo.extend(parts_of(&to));
            }
            Ok(_) => at = next,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                at = next
            }
            Err(_) => return Err("the path cannot be looked at".into()),
        }
    }
    Ok(at)
}

/// The path with `..` taken out as text, links not looked at.
fn tidied(path: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(name) => out.push(name),
            _ => {}
        }
    }
    out
}

/// The names of a path, last one first.
fn parts_of(path: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = path
        .components()
        .filter(|c| matches!(c, Component::Normal(_) | Component::ParentDir))
        .map(|c| PathBuf::from(c.as_os_str()))
        .collect();
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with a work folder, a closed folder and a settings folder, removed at the end.
    struct Room(PathBuf);
    impl Room {
        fn new(name: &str) -> Room {
            let dir =
                std::env::temp_dir().join(format!("workroom-wall-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            for d in [
                "work/src",
                "closed",
                "login/s1/projects/p",
                "login/s1/sessions",
            ] {
                std::fs::create_dir_all(dir.join(d)).expect("a folder");
            }
            std::fs::write(dir.join("closed/file"), "x").expect("a file");
            Room(std::fs::canonicalize(&dir).expect("its real path"))
        }
        fn at(&self, p: &str) -> String {
            self.0.join(p).to_string_lossy().into_owned()
        }
        fn link(&self, from: &str, to: &str) {
            std::os::unix::fs::symlink(to, self.0.join(from)).expect("a link");
        }
        fn ask(&self, tool: &str, input: Value) -> (u8, String) {
            let args: Vec<String> = [
                "--protect",
                &self.at("closed"),
                "--settings",
                &self.at("login"),
            ]
            .iter()
            .map(|s| s.to_string())
            .collect();
            let request = json!({"tool_name": tool, "tool_input": input, "cwd": self.at("work")});
            hook_main(&args, &mut request.to_string().as_bytes())
        }
        fn passes(&self, tool: &str, input: Value) {
            let (code, why) = self.ask(tool, input.clone());
            assert_eq!(code, 0, "{tool} {input} was refused: {why}");
        }
        fn refused(&self, tool: &str, input: Value) {
            let (code, why) = self.ask(tool, input.clone());
            assert_eq!(code, 2, "{tool} {input} passed");
            assert!(why.starts_with("workroom: "), "got {why}");
        }
    }
    impl Drop for Room {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn work_in_the_work_folder_passes() {
        let r = Room::new("pass");
        r.passes("Read", json!({"file_path": r.at("work/src/a.rs")}));
        r.passes(
            "Write",
            json!({"file_path": r.at("work/new/b.rs"), "content": "x"}),
        );
        // What Grep looks for is text, also when it reads like a closed place.
        r.passes("Grep", json!({"pattern": r.at("closed")}));
        r.passes("Grep", json!({"pattern": "x", "glob": "/*.toml"}));
        r.passes(
            "Grep",
            json!({"pattern": "x", "path": r.at("work"), "glob": "*.{rs,toml}"}),
        );
        r.passes("Glob", json!({"pattern": "src/**/*.rs"}));
        r.passes("Bash", json!({"command": "ls"}));
        r.passes("AskUserQuestion", json!({"questions": []}));
        r.passes("Read", json!({"file_path": "/usr/share/doc"}));
    }

    #[test]
    fn a_closed_place_is_refused_by_its_name_through_links_and_from_above() {
        let r = Room::new("closed");
        r.refused("Read", json!({"file_path": r.at("closed/file")}));
        r.refused("Read", json!({"file_path": r.at("closed/not-there")}));
        r.refused("Read", json!({"file_path": r.at("work/../closed/file")}));
        r.refused(
            "Write",
            json!({"file_path": r.at("closed/new"), "content": "x"}),
        );
        r.link("work/file-link", &r.at("closed/file"));
        r.link("work/dir-link", "../closed");
        r.link("work/dangling", &r.at("closed/later"));
        r.refused("Read", json!({"file_path": r.at("work/file-link")}));
        r.refused("Read", json!({"file_path": r.at("work/dir-link/file")}));
        r.refused(
            "Write",
            json!({"file_path": r.at("work/dangling"), "content": "x"}),
        );
        r.refused("Grep", json!({"pattern": "x", "path": r.at("")}));
        r.refused("Glob", json!({"pattern": format!("{}/**/file", r.at(""))}));
        r.refused("Glob", json!({"pattern": "*/../../closed/*"}));
        r.refused("Glob", json!({"pattern": "{/a,/b}/*"}));
        r.refused("Glob", json!({"pattern": ".{.,x}/closed/*"}));
        // A link to a deeper folder, then `..`: as text this is the closed folder, with the link followed it is not.
        std::fs::create_dir_all(r.0.join("work/a/b/c")).expect("folders");
        r.link("work/deep", &r.at("work/a/b/c"));
        r.refused(
            "Grep",
            json!({"pattern": "x", "path": r.at("work/deep/../../closed")}),
        );
        // And the other way round: only with the link followed is it the closed folder.
        r.link("work/out", &r.at("closed"));
        r.refused(
            "Read",
            json!({"file_path": r.at("work/out/../closed/file")}),
        );
        for key in ["filePath", "notebook_path", "path"] {
            r.refused("SomeNewTool", json!({key: r.at("closed/file")}));
        }
        r.refused(
            "Grep",
            json!({"pattern": "x", "glob": format!("{}/*", r.at("closed"))}),
        );
    }

    #[test]
    fn a_protected_place_given_through_a_link_is_closed_at_its_real_place() {
        let r = Room::new("linked");
        r.link("by-link", &r.at("closed"));
        let args: Vec<String> = ["--protect", &r.at("by-link"), "--settings", &r.at("login")]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let ask = json!({"tool_name": "Read", "tool_input": {"file_path": r.at("closed/file")}, "cwd": "/"});
        assert_eq!(hook_main(&args, &mut ask.to_string().as_bytes()).0, 2);
    }

    #[test]
    fn paths_through_proc_and_home_signs_are_refused() {
        let r = Room::new("proc");
        r.refused("Read", json!({"file_path": "/proc/self/root/etc/hostname"}));
        r.link("work/p", "/proc/self/cwd");
        r.refused("Read", json!({"file_path": r.at("work/p/src")}));
        r.refused("Grep", json!({"pattern": "x", "path": "~/x"}));
    }

    #[test]
    fn a_settings_folder_is_read_in_part_and_never_written() {
        let r = Room::new("settings");
        r.passes(
            "Read",
            json!({"file_path": r.at("login/s1/projects/p/tool-results/a.txt")}),
        );
        r.passes(
            "Grep",
            json!({"pattern": "x", "path": r.at("login/s1/projects")}),
        );
        for name in [
            ".credentials.json",
            ".claude.json",
            ".claude.json.backup",
            "backups/a",
            "sessions/a.key",
        ] {
            r.refused(
                "Read",
                json!({"file_path": r.at(&format!("login/s1/{name}"))}),
            );
        }
        for tool in ["Write", "Edit", "SomeNewTool"] {
            r.refused(tool, json!({"file_path": r.at("login/s1/settings.json")}));
            r.refused(tool, json!({"file_path": r.at("login/s1/projects/p/a")}));
        }
        for folder in ["login", "login/s1", "login/s1/sessions"] {
            r.refused("Grep", json!({"pattern": "x", "path": r.at(folder)}));
        }
    }

    #[test]
    fn a_plan_file_is_the_one_thing_written_in_a_settings_folder() {
        let r = Room::new("plans");
        std::fs::create_dir_all(r.0.join("login/s1/plans")).expect("a folder");
        let plan = r.at("login/s1/plans/fix-the-bug-quiet-otter.md");
        for tool in ["Write", "Edit", "MultiEdit"] {
            r.passes(tool, json!({"file_path": plan, "content": "# Plan"}));
        }
        std::fs::write(&plan, "# Plan").expect("a plan");
        r.passes(
            "Edit",
            json!({"file_path": plan, "old_string": "a", "new_string": "b"}),
        );
        // The settings themselves, and everything that is not a plan file, are still refused.
        for name in [
            "settings.json",
            "CLAUDE.md",
            "agents/a.md",
            "plans/sub/a.md",
            "plans/a.json",
            "plans/.a.md",
            "plans/.md",
            "Plans/a.md",
            "plansx/a.md",
            "plans",
        ] {
            for tool in ["Write", "Edit"] {
                r.refused(
                    tool,
                    json!({"file_path": r.at(&format!("login/s1/{name}")), "content": "x"}),
                );
            }
        }
        for tool in ["NotebookEdit", "SomeNewTool"] {
            r.refused(tool, json!({"file_path": plan, "content": "x"}));
        }
        r.refused(
            "Write",
            json!({"file_path": r.at("login/plans/a.md"), "content": "x"}),
        );
        r.refused(
            "Write",
            json!({"file_path": r.at("login/s1/plans/../settings.json")}),
        );
        // A link named as a plan that leads to a settings file, and a second name of one.
        std::fs::write(r.0.join("login/s1/settings.json"), "{}").expect("settings");
        r.link("login/s1/plans/linked.md", "../settings.json");
        r.refused(
            "Write",
            json!({"file_path": r.at("login/s1/plans/linked.md"), "content": "x"}),
        );
        std::fs::hard_link(
            r.0.join("login/s1/settings.json"),
            r.0.join("login/s1/plans/hard.md"),
        )
        .expect("a hard link");
        r.refused(
            "Write",
            json!({"file_path": r.at("login/s1/plans/hard.md"), "content": "x"}),
        );
        // A plans folder that is a link to the session's folder makes a plan name another file of it.
        std::fs::create_dir_all(r.0.join("login/s2")).expect("a folder");
        r.link("login/s2/plans", ".");
        r.refused(
            "Write",
            json!({"file_path": r.at("login/s2/plans/settings.md"), "content": "x"}),
        );
    }

    /// A `.gitignore` line's match as Claude Code makes it for a rule's path, for the patterns in [`NOT_PLANS`]: any
    /// letter case, `*`, `?` and sets of letters, and a pattern that names a folder holds everything below it.
    fn rule_holds(pattern: &str, path: &str) -> bool {
        fn one(p: &[char], n: &[char]) -> bool {
            match p.split_first() {
                None => n.is_empty(),
                Some(('*', rest)) => (0..=n.len()).any(|i| one(rest, &n[i..])),
                Some(('?', rest)) => !n.is_empty() && one(rest, &n[1..]),
                Some(('[', rest)) => {
                    let end = rest.iter().position(|c| *c == ']').expect("a closed set");
                    let (set, rest) = (&rest[..end], &rest[end + 1..]);
                    let Some(c) = n.first() else { return false };
                    let mut i = 0;
                    let mut found = false;
                    while i < set.len() {
                        if i + 2 < set.len() && set[i + 1] == '-' {
                            found |= (set[i]..=set[i + 2]).contains(c);
                            i += 3;
                        } else {
                            found |= set[i] == *c;
                            i += 1;
                        }
                    }
                    found && one(rest, &n[1..])
                }
                Some((c, rest)) => n.first() == Some(c) && one(rest, &n[1..]),
            }
        }
        let pattern: Vec<Vec<char>> = pattern
            .split('/')
            .map(|s| s.to_lowercase().chars().collect())
            .collect();
        let path: Vec<Vec<char>> = path
            .split('/')
            .map(|s| s.to_lowercase().chars().collect())
            .collect();
        path.len() >= pattern.len() && pattern.iter().zip(&path).all(|(p, n)| one(p, n))
    }

    #[test]
    fn the_deny_rules_hold_every_name_of_a_settings_folder_but_its_plans() {
        let held = |path: &str| NOT_PLANS.iter().any(|p| rule_holds(p, path));
        for path in [
            "settings.json",
            "settings.local.json",
            "CLAUDE.md",
            ".claude.json",
            ".credentials.json",
            "keybindings.json",
            "remote-settings.json",
            "agents/a.md",
            "commands/a.md",
            "skills/a/SKILL.md",
            "output-styles/a.md",
            "rules/a.md",
            "hooks/a.sh",
            "plugins/a",
            "projects/p/a.jsonl",
            "sessions/a.key",
            "state/a",
            "p/a",
            "pl/a",
            "pla/a",
            "plan/a",
            "planz/a",
            "plansx/a.md",
            "plan.md",
            "9/a",
            "_a/b",
            "-a",
            "~a",
            "plans/sub/a.md",
            "plans/.a.md",
        ] {
            assert!(held(path), "{path} is open");
        }
        for path in ["plans", "plans/fix-the-bug-quiet-otter.md"] {
            assert!(!held(path), "{path} is closed");
        }
    }

    #[test]
    fn only_new_empty_read_only_files_are_dropped() {
        let r = Room::new("drop");
        let (work, tree) = (r.0.join("work"), r.0.join("closed"));
        std::fs::create_dir_all(work.join(".claude")).expect("a folder");
        let put = |at: PathBuf, text: &str, mode: u32| {
            std::fs::write(&at, text).expect("a file");
            std::fs::set_permissions(&at, std::fs::Permissions::from_mode(mode)).expect("its mode");
        };
        put(work.join(".bashrc"), "", 0o444);
        put(work.join(".claude/settings.json"), "", 0o444);
        put(work.join("empty.txt"), "", 0o644);
        put(work.join("read-only.txt"), "x", 0o444);
        put(work.join("src/deep"), "", 0o444);
        put(work.join("known"), "", 0o444);
        put(tree.join("known"), "", 0o444);
        r.link("work/link", "/nonexistent");
        assert_eq!(
            drop_placeholders(&work, &tree),
            [".bashrc", ".claude/settings.json"]
        );
        for kept in ["empty.txt", "read-only.txt", "src/deep", "known", "link"] {
            assert!(
                std::fs::symlink_metadata(work.join(kept)).is_ok(),
                "{kept} is gone"
            );
        }
        // A link in place of `.claude` is not followed.
        std::fs::remove_dir_all(work.join(".claude")).expect("gone");
        put(tree.join("outside"), "", 0o444);
        r.link("work/.claude", &tree.to_string_lossy());
        assert!(drop_placeholders(&work, &r.0.join("login"))
            .iter()
            .all(|n| !n.starts_with(".claude")));
        assert!(tree.join("outside").exists());
    }

    #[test]
    fn an_empty_claude_folder_below_the_top_goes() {
        let r = Room::new("nested");
        let (work, tree) = (r.0.join("work"), r.0.join("tree"));
        for dir in [
            "crates/.claude",
            "crates/a/.claude",
            "crates/kept/.claude",
            "target/x/.claude",
            ".claude",
        ] {
            std::fs::create_dir_all(work.join(dir)).expect("a folder");
        }
        std::fs::create_dir_all(&tree).expect("a folder");
        let placeholder = work.join("crates/a/.claude/settings.json");
        std::fs::write(&placeholder, "").expect("a file");
        std::fs::set_permissions(&placeholder, std::fs::Permissions::from_mode(0o444))
            .expect("its mode");
        std::fs::write(work.join("crates/kept/.claude/notes.md"), "mine").expect("a file");
        // The agent program's empty `.cc-writes` folder goes too, even when the worktree has it (it came back
        // before), and then so does its `.claude` folder. One with something in it stays, and so does its folder.
        std::fs::create_dir_all(work.join("lib/.claude/.cc-writes")).expect("a folder");
        std::fs::create_dir_all(tree.join("lib/.claude/.cc-writes")).expect("a folder");
        std::fs::create_dir_all(work.join("app/.claude/.cc-writes")).expect("a folder");
        std::fs::write(work.join("app/.claude/.cc-writes/x"), "mine").expect("a file");
        // A link named `.claude` is not followed nor removed.
        std::fs::create_dir_all(r.0.join("elsewhere/.claude")).expect("a folder");
        r.link("work/crates/out", &r.0.join("elsewhere").to_string_lossy());
        assert_eq!(
            drop_placeholders(&work, &tree),
            [
                "crates/.claude/",
                "crates/a/.claude/",
                "crates/a/.claude/settings.json",
                "lib/.claude/",
                "lib/.claude/.cc-writes/"
            ]
        );
        for kept in [
            "crates/kept/.claude/notes.md",
            "app/.claude/.cc-writes/x",
            "target/x/.claude",
            ".claude",
        ] {
            assert!(work.join(kept).exists(), "{kept} is gone");
        }
        assert!(r.0.join("elsewhere/.claude").is_dir());
    }

    #[test]
    fn whatever_goes_wrong_refuses() {
        let r = Room::new("wrong");
        r.refused("Read", json!({"file_path": ["a"]}));
        r.refused("", json!({}));
        r.refused("Read", json!("text"));
        r.link("work/loop", "loop");
        r.refused("Read", json!({"file_path": r.at("work/loop")}));
        let good = json!({"tool_name": "Bash", "tool_input": {"command": "ls"}}).to_string();
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let whole = args(&["--protect", "/a", "--settings", "/b"]);
        assert_eq!(hook_main(&whole, &mut good.as_bytes()).0, 0);
        assert_eq!(hook_main(&whole, &mut "not json".as_bytes()).0, 2);
        assert_eq!(hook_main(&whole, &mut "".as_bytes()).0, 2);
        for bad in [
            &[][..],
            &["--protect", "/a"],
            &["--settings", "/b"],
            &["--protect"],
            &["--protect", "a", "--settings", "/b"],
            &["--other", "/a"],
        ] {
            assert_eq!(
                hook_main(&args(bad), &mut good.as_bytes()).0,
                2,
                "{bad:?} passed"
            );
        }
        // A path that is not full, and no folder to start from.
        let lost = json!({"tool_name": "Read", "tool_input": {"file_path": "a"}}).to_string();
        assert_eq!(hook_main(&whole, &mut lost.as_bytes()).0, 2);
    }

    /// The agent program's sandboxing page ("Keep developers from widening the policy") lists the
    /// switches that a lower settings file can turn on unless managed settings set them, and two locks. Each is set.
    #[test]
    fn the_settings_lock_every_switch_a_lower_file_could_turn_on() {
        let s = settings(Path::new("/srv/a b/workroom")).expect("settings");
        for key in [
            "enableWeakerNestedSandbox",
            "enableWeakerNetworkIsolation",
            "allowAppleEvents",
            "allowNestedUserNamespaces",
        ] {
            assert_eq!(s["sandbox"][key], false, "sandbox.{key}");
        }
        for key in ["allowAllUnixSockets", "allowLocalBinding"] {
            assert_eq!(s["sandbox"]["network"][key], false, "sandbox.network.{key}");
        }
        assert_eq!(
            s["sandbox"]["filesystem"]["allowManagedReadPathsOnly"],
            true
        );
        assert_eq!(s["sandbox"]["network"]["allowManagedDomainsOnly"], true);
    }

    #[test]
    fn the_settings_switch_every_part_on() {
        let s = settings(Path::new("/srv/a b/workroom")).expect("settings");
        assert_eq!(s["sandbox"]["enabled"], true);
        assert_eq!(s["sandbox"]["filesystem"]["disabled"], false);
        assert_eq!(s["sandbox"]["failIfUnavailable"], true);
        assert_eq!(s["sandbox"]["allowUnsandboxedCommands"], false);
        assert_eq!(s["sandbox"]["enableWeakerNestedSandbox"], false);
        assert_eq!(s["sandbox"]["network"]["allowManagedDomainsOnly"], true);
        assert_eq!(s["sandbox"]["network"]["allowedDomains"], json!([]));
        assert_eq!(
            s["sandbox"]["credentials"]["files"][0],
            json!({"path": SIGN_IN_DIR, "mode": "deny"})
        );
        assert_eq!(
            s["permissions"]["blockReadsOutsideWorkingDirectories"],
            true
        );
        assert_eq!(
            s["permissions"]["blockWritesOutsideWorkingDirectories"],
            true
        );
        assert_eq!(s["sandbox"]["autoAllowBashIfSandboxed"], false);
        assert_eq!(s["autoMemoryEnabled"], false);
        assert_eq!(
            s["sandbox"]["filesystem"]["denyRead"],
            json!([
                "/run/workroom-login",
                "/srv/a b/workroom/login/*/.claude.json*",
                "/srv/a b/workroom/login/*/backups",
                "/srv/a b/workroom/login/*/sessions/*.key"
            ])
        );
        for key in [
            "allowManagedPermissionRulesOnly",
            "allowManagedHooksOnly",
            "disableSkillShellExecution",
            "strictPluginOnlyCustomization",
        ] {
            assert_eq!(s[key], true, "{key}");
        }
        assert!(Path::new(crate::entry::FENCED_LOGIN_FILE).starts_with(SIGN_IN_DIR));
        let deny = s["permissions"]["deny"].as_array().expect("rules");
        assert!(deny.iter().any(|r| r == "EnterPlanMode"));
        // No rule closes a whole settings folder: that would close its plans folder too.
        assert!(!deny.iter().any(|r| r
            .as_str()
            .is_some_and(|r| r.starts_with("Edit(") && r.ends_with("/login/**)"))));
        for rule in deny.iter().filter(|r| *r != "EnterPlanMode") {
            let rule = rule.as_str().expect("text");
            let (_, path) = rule.split_once('(').expect("a path rule");
            assert!(
                path.starts_with("//") && !path.starts_with("///"),
                "{rule} is not a full path"
            );
        }
        for want in [
            "Read(//run/workroom-login/**)",
            "Edit(//etc/claude-code/**)",
            "Edit(//srv/a b/workroom/login/*/[a-o]*)",
            "Edit(//srv/a b/workroom/login/*/plans?*)",
            "Read(//srv/a b/workroom/login/*/.credentials.json)",
            "Read(//srv/a b/workroom/login/*/.claude.json*)",
            "Read(//srv/a b/workroom/login/*/backups/**)",
            "Read(//srv/a b/workroom/login/*/sessions/*.key)",
        ] {
            assert!(deny.iter().any(|r| r == want), "{want} is missing");
        }
    }

    #[test]
    fn the_hook_in_the_settings_blocks_on_failure_and_names_every_place() {
        let s = settings(Path::new("/h")).expect("settings");
        let entry = &s["hooks"]["PreToolUse"][0];
        assert_eq!(entry["matcher"], "*");
        let hook = &entry["hooks"][0];
        assert_eq!(hook["onFailure"], "block");
        assert_eq!(hook["command"], FENCED_WORKROOM);
        let args: Vec<String> = serde_json::from_value(hook["args"].clone()).expect("words");
        assert_eq!(args[0], "wall-hook");
        let places = parse_places(&args[1..]).expect("the check takes its own command line");
        assert_eq!(
            places.closed,
            [
                PathBuf::from(SIGN_IN_DIR),
                PathBuf::from(FENCED_SETTINGS_DIR)
            ]
        );
        assert_eq!(places.settings, Some(PathBuf::from("/h/login")));
    }

    #[test]
    fn a_home_that_cannot_stand_in_a_rule_is_refused() {
        for bad in [
            "/srv/a*b",
            "/srv/(x)",
            "/srv/[x]",
            "relative",
            "/srv/a\nb",
            "/srv/{a}",
        ] {
            assert!(settings(Path::new(bad)).is_err(), "{bad:?} was taken");
        }
    }

    #[test]
    fn an_extra_bind_at_the_settings_is_told() {
        let bind = |d: &str| vec![("/x".to_string(), d.to_string())];
        assert!(replaced_by(&bind("/etc/claude-code")));
        assert!(replaced_by(&bind("/etc/claude-code/managed-settings.d")));
        assert!(replaced_by(&bind("/etc")));
        assert!(!replaced_by(&bind("/etc/claude-code-other")));
        assert!(!replaced_by(&bind("/opt/x")));
        assert!(replaced_by(&bind("/opt/workroom/wall/workroom")));
        assert!(replaced_by(&bind("/opt/workroom")));
        assert!(!replaced_by(&bind("/opt/workroom/agent/claude")));
        assert!(lines(true)[0].contains("changed by whoever started this program"));
    }
}
