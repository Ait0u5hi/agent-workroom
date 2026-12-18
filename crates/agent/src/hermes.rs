//! Hermes Agent (Nous Research, MIT), version 1.0 or later: how its install is found, and how it is started in the
//! sandbox.
//!
//! An install of Hermes is three things, none of them one file: its code (a checkout, `~/.hermes/hermes-agent` by
//! default), the Python environment its package manager built for that code (`~/.hermes/installs/KEY/environments/
//! ID/venv`, named in `installs/KEY/facts.json`), and the Python that environment was made from. The command on
//! `PATH` (`~/.local/bin/hermes`) is a small shell launcher that starts that Python with the code's start-up.
//!
//! Workroom reads the launcher and the one record that names the environment, opens nothing else, and shows the
//! three folders read-only in the sandbox at their own paths (a Python environment works only where it was made).
//! It then starts the environment's Python as Hermes documents for a sandbox launcher: with
//! `HERMES_INSTALL_STATE_DIR` naming a writable folder of the sandbox's own, Hermes runs on the interpreter it was
//! given, and repairs, updates and builds nothing.
//!
//! Hermes keeps its provider sign-ins and keys beside its own settings, in `~/.hermes` (`.env`, `auth.json`). None of
//! that folder is shown but the install's own folders, and no folder that holds a `.env` or an `auth.json`, at any depth
//! ([`private_file_in`]), is shown at all. Its home folder in the sandbox (`HERMES_HOME`) is the session's own. What Workroom sets for it (its model
//! server, and that it asks before an edit and before a command it finds dangerous) is written as Hermes' managed
//! settings: a folder of Workroom's shown read-only at [`FENCED_MANAGED_DIR`], whose values win over every setting
//! the agent could write for itself.

use std::path::{Path, PathBuf};

/// Where Hermes reads an administrator's settings, which win over the user's own (its "managed scope"). The sandbox
/// shows Workroom's folder for the session there, read-only.
pub const FENCED_MANAGED_DIR: &str = "/etc/hermes";

/// The longest launcher that is read. Hermes' own is about 8 KB.
const MAX_LAUNCHER: u64 = 256 * 1024;

/// The longest record of the environment that is read.
const MAX_FACTS: u64 = 1024 * 1024;

/// The folders of `~/.hermes` that hold an install and nothing of the person's: its code, the environments its
/// package manager builds, and the Pythons it downloads. A folder elsewhere in `~/.hermes` (its settings, sessions,
/// memories, profiles, keys) is never shown.
const INSTALL_PLACES: [&str; 3] = ["hermes-agent", "installs", "tools"];

/// Files that hold Hermes' keys and sign-ins. No folder that holds one of them, by that name, anywhere in it, is
/// shown.
const PRIVATE_FILES: [&str; 2] = [".env", "auth.json"];

/// How deep, and through how many entries, a folder that would be shown is looked through for [`PRIVATE_FILES`]. A
/// folder deeper or larger than that is refused: what was not looked at is not shown. A real install (its code, its
/// environment and its Python) is a few tens of thousands of entries.
pub const MAX_LOOK_DEPTH: usize = 40;
pub const MAX_LOOK_ENTRIES: usize = 300_000;

/// A Hermes install, as found from its launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    /// The code: the checkout the launcher puts first on Python's path, by its real path.
    pub root: PathBuf,
    /// The environment's Python, by the path the environment names it (`<environment>/bin/python`). It is not
    /// resolved: Python finds its environment from where it was started.
    pub python: PathBuf,
    /// The folders shown read-only in the sandbox, each at its own path: the code, the environment, and the Python
    /// it was made from (by the name the environment gives it, and by its real path when that differs).
    pub folders: Vec<PathBuf>,
    /// The home folder and the places kept out that it was found with, to check its folders again with
    /// ([`Install::problem_now`]).
    pub home: PathBuf,
    pub private: Vec<PathBuf>,
}

impl Install {
    /// The words after [`Install::python`] that start Hermes' ACP mode. They do what the launcher does, on the
    /// environment's Python in place of the bare one: Hermes' own start-up (`hermes_bootstrap`), then its command line
    /// with `acp`. `-I` keeps the person's Python settings and folders out.
    pub fn args(&self) -> Vec<String> {
        let root = python_str(&self.root.to_string_lossy());
        vec![
            "-I".into(),
            "-c".into(),
            format!(
                "import os, sys, runpy; os.environ.pop('PYTHONHOME', None); os.environ.pop('PYTHONPATH', None); \
                 os.environ.pop('VIRTUAL_ENV', None); sys.path.insert(0, {root}); import hermes_bootstrap; \
                 runpy.run_module('hermes_cli.main', run_name='__main__', alter_sys=True)"
            ),
            "acp".into(),
        ]
    }

    /// Why the install may not be shown now, or `None`: asked before every turn (`AgentEntry::check_tools`), since
    /// the install is found once, when the settings are read, and its folders are bound by their paths each time.
    /// What was put in them since (a `.env` written by a `hermes update` or by hand, say) is looked for again, and
    /// its Python must be there still.
    pub fn problem_now(&self) -> Option<String> {
        let unusable = |why: String| {
            format!(
                "Hermes' install cannot be shown to the agent now: {why}. Put it right, or start the item on another account"
            )
        };
        if !self.python.exists() {
            return Some(unusable(format!(
                "its Python {} is not there any more; run `hermes pm repair`",
                self.python.display()
            )));
        }
        let data = self.home.join(".hermes");
        for f in &self.folders {
            if !f.is_dir() {
                return Some(unusable(format!("{} is not a folder", f.display())));
            }
            if let Some(why) = folder_problem(f, &self.home, &data, &self.private) {
                return Some(unusable(why));
            }
        }
        None
    }

    /// The read-only binds of the install's folders (source, destination: the same).
    pub fn binds(&self) -> Vec<(String, String)> {
        self.folders
            .iter()
            .map(|f| {
                let s = f.to_string_lossy().into_owned();
                (s.clone(), s)
            })
            .collect()
    }
}

/// A path as a Python string: only plain paths are taken (checked by [`plain`]), so single quotes need no escapes.
fn python_str(path: &str) -> String {
    format!("'{path}'")
}

/// A path Workroom writes into a Python string or a settings file as it is: absolute, and no quote, backslash,
/// control character or newline in it.
fn plain(path: &str) -> bool {
    path.starts_with('/')
        && !path
            .chars()
            .any(|c| c == '\'' || c == '"' || c == '\\' || c.is_control())
}

/// The words of a POSIX shell script, as `sh` splits them: blanks between words, single quotes, double quotes with
/// their backslashes, a backslash outside quotes, and `#` at the start of a word to the end of its line. Enough for
/// a launcher Hermes writes (`shlex.join`); `None` for anything it cannot read.
fn shell_words(text: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' | ';' => {
                if let Some(w) = word.take() {
                    words.push(w);
                }
                if c == '\n' || c == ';' {
                    words.push("\n".into());
                }
            }
            '#' if word.is_none() => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        words.push("\n".into());
                        break;
                    }
                }
            }
            '\'' => {
                let w = word.get_or_insert_with(String::new);
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => w.push(c),
                    }
                }
            }
            '"' => {
                let w = word.get_or_insert_with(String::new);
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            c @ ('"' | '\\' | '$' | '`') => w.push(c),
                            '\n' => {}
                            c => {
                                w.push('\\');
                                w.push(c);
                            }
                        },
                        c => w.push(c),
                    }
                }
            }
            '\\' => match chars.next()? {
                '\n' => {}
                c => word.get_or_insert_with(String::new).push(c),
            },
            c => word.get_or_insert_with(String::new).push(c),
        }
    }
    if let Some(w) = word {
        words.push(w);
    }
    Some(words)
}

/// The code folder a Hermes launcher starts: the path in `sys.path.insert(0, '...')` of the Python it runs with
/// `-c`. `None` when the text is not such a launcher.
pub fn launcher_root(text: &str) -> Option<String> {
    let words = shell_words(text)?;
    let at = words.iter().position(|w| w == "exec")?;
    let line: Vec<&String> = words[at + 1..].iter().take_while(|w| *w != "\n").collect();
    let code = line.windows(2).find(|w| w[0] == "-c").map(|w| w[1])?;
    const MARK: &str = "sys.path.insert(0, ";
    let rest = &code[code.find(MARK)? + MARK.len()..];
    let quote = rest.chars().next().filter(|q| *q == '\'' || *q == '"')?;
    let rest = &rest[1..];
    let root = &rest[..rest.find(quote)?];
    plain(root).then(|| root.to_string())
}

/// The launcher a convenience launcher hands on to: since Hermes 1.0.4 the `hermes` its installer puts on `PATH`
/// (`_launchers._publish_conveniences`) is `exec <code>/.hermes/bin/hermes "$@"`, and that second launcher is the one
/// that names the code. `None` when the text is not such a forwarder.
pub fn forwarded_launcher(text: &str) -> Option<String> {
    let words = shell_words(text)?;
    let at = words.iter().position(|w| w == "exec")?;
    let line: Vec<&String> = words[at + 1..].iter().take_while(|w| *w != "\n").collect();
    match line.as_slice() {
        [to, all] if all.as_str() == "$@" && plain(to) && to.ends_with("/.hermes/bin/hermes") => {
            Some(to.to_string())
        }
        _ => None,
    }
}

/// Hermes' key for the state of the install whose code is at `root` (its real path): the first 16 hexadecimal
/// characters of the SHA-256 of that path, as Hermes' package manager names `installs/KEY`.
pub fn install_key(root: &Path) -> String {
    use sha2::Digest;
    let sum = sha2::Sha256::digest(root.to_string_lossy().as_bytes());
    sum.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn read_small(path: &Path, most: u64) -> Result<String, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut text = String::new();
    file.take(most + 1)
        .read_to_string(&mut text)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if text.len() as u64 > most {
        return Err(format!("{} is longer than expected", path.display()));
    }
    Ok(text)
}

/// The environment Hermes' package manager chose for the code at `root`: `packages.venv.environment` of
/// `<hermes data>/installs/KEY/facts.json`.
fn environment(data: &Path, root: &Path) -> Result<PathBuf, String> {
    let facts = data
        .join("installs")
        .join(install_key(root))
        .join("facts.json");
    let text = read_small(&facts, MAX_FACTS).map_err(|e| {
        format!(
            "no Python environment of Hermes was found for {} ({e}). Finish its install with `hermes pm install`, \
             or run `hermes` once",
            root.display()
        )
    })?;
    let v: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} cannot be read: {e}", facts.display()))?;
    let env = v["packages"]["venv"]["environment"]
        .as_str()
        .ok_or_else(|| {
            format!(
                "{} names no Python environment; run `hermes pm install`",
                facts.display()
            )
        })?;
    if !plain(env) {
        return Err(format!(
            "{} names an environment Workroom does not take: {env:?}",
            facts.display()
        ));
    }
    Ok(PathBuf::from(env))
}

/// The folder of the Python an environment was made from, as `pyvenv.cfg` names it (`home = <prefix>/bin`): the
/// prefix.
fn base_prefix(env: &Path) -> Result<PathBuf, String> {
    let cfg = env.join("pyvenv.cfg");
    let text = read_small(&cfg, 64 * 1024)?;
    let home = text
        .lines()
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == "home")
        .map(|(_, v)| v.trim().to_string())
        .ok_or_else(|| format!("{} says no `home`", cfg.display()))?;
    let home = PathBuf::from(&home);
    if !plain(&home.to_string_lossy()) {
        return Err(format!(
            "{} names a Python Workroom does not take",
            cfg.display()
        ));
    }
    let prefix = if home.file_name().is_some_and(|n| n == "bin") {
        home.parent().map(Path::to_path_buf).unwrap_or(home)
    } else {
        home
    };
    Ok(prefix)
}

/// Why `folder` may not be shown to the agent, or `None`. `hermes_data` is Hermes' own folder (`~/.hermes`): a
/// folder in it is shown only in its install places ([`INSTALL_PLACES`]), and never that folder itself or one that
/// holds it. `private` is every other place the rules on tool folders keep out (`entry.rs`): the home folder, the
/// well-known private folders in it, Workroom's data folder, and every sign-in. A folder that holds a `.env` or an
/// `auth.json`, at any depth, is refused too ([`private_file_in`]).
pub fn folder_problem(
    folder: &Path,
    home: &Path,
    hermes_data: &Path,
    private: &[PathBuf],
) -> Option<String> {
    let named = folder.to_path_buf();
    let real = crate::entry::settled(folder);
    let mut both = vec![named];
    if !both.contains(&real) {
        both.push(real);
    }
    let home_real = crate::entry::settled(home);
    let data_real = crate::entry::settled(hermes_data);
    for f in &both {
        if [home, &home_real].iter().any(|h| h.starts_with(f)) {
            return Some(format!("{} holds your whole home folder", folder.display()));
        }
        for data in [hermes_data, &data_real] {
            if data.starts_with(f) {
                return Some(format!(
                    "{} is or holds Hermes' own folder {}, where its keys and sign-ins are",
                    folder.display(),
                    hermes_data.display()
                ));
            }
            if let Ok(rest) = f.strip_prefix(data) {
                let first = rest.components().next().map(|c| c.as_os_str().to_owned());
                if !first.is_some_and(|n| INSTALL_PLACES.iter().any(|p| n == *p)) {
                    return Some(format!(
                        "{} lies in Hermes' own folder outside its install ({}), where its settings and keys are",
                        folder.display(),
                        INSTALL_PLACES.join(", ")
                    ));
                }
            }
        }
        for p in private {
            let p_real = crate::entry::settled(p);
            if [p, &p_real]
                .iter()
                .any(|p| p.starts_with(f) || f.starts_with(p))
            {
                return Some(format!(
                    "{} meets {}, which an agent is shown nothing of",
                    folder.display(),
                    p.display()
                ));
            }
        }
    }
    match private_file_in(folder) {
        Ok(None) => None,
        Ok(Some(file)) => Some(format!(
            "{} holds a file named {}, which can hold keys ({})",
            folder.display(),
            file.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            file.display()
        )),
        Err(why) => Some(why),
    }
}

/// The first file named as one of [`PRIVATE_FILES`] anywhere in `folder` (whatever it is: a file, a link, a folder),
/// looked for without following links, down to [`MAX_LOOK_DEPTH`] and through at most [`MAX_LOOK_ENTRIES`]
/// entries; a folder past either, or one that cannot be read, is an error. The whole folder is shown, so the whole
/// folder is looked through. A folder in the system's `/usr`, which the sandbox shows anyway, is not.
pub fn private_file_in(folder: &Path) -> Result<Option<PathBuf>, String> {
    if folder.starts_with("/usr") {
        return Ok(None);
    }
    let mut seen = 0usize;
    let mut todo = vec![(folder.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = todo.pop() {
        let entries = std::fs::read_dir(&dir).map_err(|e| {
            format!(
                "{} cannot be looked through for files that hold keys: {e}",
                dir.display()
            )
        })?;
        for entry in entries {
            let entry = entry.map_err(|e| {
                format!(
                    "{} cannot be looked through for files that hold keys: {e}",
                    dir.display()
                )
            })?;
            seen += 1;
            if seen > MAX_LOOK_ENTRIES {
                return Err(format!(
                    "{} holds more than {MAX_LOOK_ENTRIES} entries, more than Workroom looks through for files that \
                     hold keys",
                    folder.display()
                ));
            }
            let path = entry.path();
            if PRIVATE_FILES.iter().any(|n| entry.file_name() == *n) {
                return Ok(Some(path));
            }
            // A link is not followed: the sandbox shows the link, not what it leads to outside the folder.
            if is_folder(entry.file_type(), &path)? {
                if depth + 1 > MAX_LOOK_DEPTH {
                    return Err(format!(
                        "{} is more than {MAX_LOOK_DEPTH} folders deep, deeper than Workroom looks for files that \
                         hold keys",
                        folder.display()
                    ));
                }
                todo.push((path, depth + 1));
            }
        }
    }
    Ok(None)
}

/// Is an entry a folder to look through? One whose kind cannot be told is refused, not passed over: it may be a
/// folder, and the whole of what is shown is looked through.
fn is_folder(kind: std::io::Result<std::fs::FileType>, path: &Path) -> Result<bool, String> {
    kind.map(|t| t.is_dir()).map_err(|e| {
        format!(
            "{} cannot be looked through for files that hold keys: what it is cannot be told ({e})",
            path.display()
        )
    })
}

/// The install the launcher at `launcher` starts. `home` is the person's home folder; `private` the places
/// [`folder_problem`] keeps out besides Hermes' own folder. Only the launcher, the environment's record and its
/// `pyvenv.cfg` are read.
pub fn find(launcher: &Path, home: &Path, private: &[PathBuf]) -> Result<Install, String> {
    let mut text = read_small(launcher, MAX_LAUNCHER)?;
    // One hand-on at most, from the launcher on `PATH` to the one in Hermes' code folder.
    if launcher_root(&text).is_none() {
        if let Some(next) = forwarded_launcher(&text) {
            text = read_small(Path::new(&next), MAX_LAUNCHER)?;
        }
    }
    let root = launcher_root(&text).ok_or_else(|| {
        format!(
            "{} is not the launcher of Hermes Agent 1.0 or later (it names no Hermes code to start). Update Hermes \
             with `hermes update`, or set the account's program to the `hermes` its installer wrote \
             (~/.local/bin/hermes)",
            launcher.display()
        )
    })?;
    let root = std::fs::canonicalize(&root)
        .map_err(|e| format!("Hermes' code {root} cannot be found: {e}"))?;
    if !root.join("hermes_bootstrap.py").is_file() || !root.join("pm").is_dir() {
        return Err(format!(
            "{} does not hold Hermes Agent 1.0 or later; update it with `hermes update`",
            root.display()
        ));
    }
    let hermes_data = home.join(".hermes");
    let env = environment(&hermes_data, &root)?;
    let python = env.join("bin").join("python");
    if !python.exists() {
        return Err(format!(
            "Hermes' Python environment {} has no bin/python; run `hermes pm repair`",
            env.display()
        ));
    }
    let prefix = base_prefix(&env)?;
    let mut folders = vec![root.clone(), env.clone(), prefix.clone()];
    if let Ok(real) = std::fs::canonicalize(&prefix) {
        if !folders.contains(&real) {
            folders.push(real);
        }
    }
    for f in &folders {
        if !f.is_dir() {
            return Err(format!("{} is not a folder", f.display()));
        }
        if let Some(why) = folder_problem(f, home, &hermes_data, private) {
            return Err(format!(
                "Hermes' install cannot be shown to the agent: {why}. Install Hermes with its own installer, which \
                 keeps its code and Python apart from its settings"
            ));
        }
    }
    Ok(Install {
        root,
        python,
        folders,
        home: home.to_path_buf(),
        private: private.to_vec(),
    })
}

/// Hermes' managed settings for a task on a model server of the person's own: the server (`base_url`, as the
/// sandbox reaches it), the model, a placeholder for a key, the model's size when the account says it, that it asks
/// before an edit (Hermes' default) and before a command it finds dangerous (`approvals.mode: manual`, never `smart`
/// or `off`), and that its commands run where it runs, in the sandbox (`terminal.backend: local`). Values are written
/// as JSON strings, which YAML reads as they are.
pub fn managed_config(server: &crate::server::ModelServer, base_url: &str) -> String {
    let q = |s: &str| serde_json::Value::String(s.to_string()).to_string();
    let mut out = String::from(
        "# Written by Workroom for one task's sandbox, where it is read-only. Its values win over Hermes' own settings.\n",
    );
    out.push_str("model:\n  provider: custom\n");
    out.push_str(&format!("  base_url: {}\n", q(&format!("{base_url}/v1"))));
    out.push_str(&format!("  default: {}\n", q(&server.model)));
    out.push_str(&format!(
        "  api_key: {}\n",
        q(crate::server::PLACEHOLDER_TOKEN)
    ));
    if let Some(tokens) = server.context_tokens {
        out.push_str(&format!("  context_length: {tokens}\n"));
    }
    out.push_str("approvals:\n  mode: manual\n");
    out.push_str("terminal:\n  backend: local\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_whose_kind_cannot_be_told_is_refused_not_passed_over() {
        let gone = std::io::Error::from(std::io::ErrorKind::NotFound);
        let said = is_folder(Err(gone), Path::new("/opt/a/venv/x")).unwrap_err();
        assert!(
            said.contains("/opt/a/venv/x") && said.contains("cannot be told"),
            "{said}"
        );
        let dir = std::fs::symlink_metadata("/").unwrap().file_type();
        assert_eq!(is_folder(Ok(dir), Path::new("/")), Ok(true));
    }

    /// A launcher as Hermes writes one (`_launchers._write_shell`: `shlex.join`), shortened.
    fn launcher(python: &str, root: &str) -> String {
        // As Python's repr writes the path: in double quotes when it holds a single one.
        let repr = if root.contains('\'') {
            format!("\"{root}\"")
        } else {
            format!("'{root}'")
        };
        let script = format!(
            "import os, re, sys\nos.environ.pop('PYTHONHOME', None)\nsys.path.insert(0, {repr})\nimport hermes_bootstrap\n"
        );
        let quoted = format!("'{}'", script.replace('\'', "'\"'\"'"));
        format!("#!/bin/sh\nexec {python} -I -c {quoted} \"$@\"\n")
    }

    #[test]
    fn the_code_folder_is_read_from_a_hermes_launcher() {
        let text = launcher(
            "/srv/person/.hermes/tools/python-3.14/bin/python3",
            "/srv/person/.hermes/hermes-agent",
        );
        assert_eq!(
            launcher_root(&text).as_deref(),
            Some("/srv/person/.hermes/hermes-agent")
        );
        // A launcher from before 1.0 runs a script in the checkout's own environment: not taken.
        assert_eq!(
            launcher_root("#!/usr/bin/env bash\n# old\nexec /srv/person/.hermes/hermes-agent/venv/bin/hermes \"$@\"\n"),
            None
        );
        // A path Workroom would have to escape is not taken.
        assert_eq!(launcher_root(&launcher("/p", "/srv/person/it's")), None);
        assert_eq!(launcher_root(&launcher("/p", "relative/root")), None);
        assert_eq!(launcher_root("#!/bin/sh\nexec /p -I -c 'unclosed"), None);
        assert_eq!(
            launcher_root("#!/bin/sh\n# exec /p -c 'sys.path.insert(0, \"/x\")'\n"),
            None
        );
    }

    #[test]
    fn a_launcher_that_hands_on_is_followed_once() {
        // As Hermes 1.0.4 writes ~/.local/bin/hermes.
        let text = "#!/bin/sh\nexec /srv/person/.hermes/hermes-agent/.hermes/bin/hermes \"$@\"\n";
        assert_eq!(launcher_root(text), None);
        assert_eq!(
            forwarded_launcher(text).as_deref(),
            Some("/srv/person/.hermes/hermes-agent/.hermes/bin/hermes")
        );
        // Only to a launcher in a Hermes code folder, with nothing else on its line.
        assert_eq!(
            forwarded_launcher("#!/bin/sh\nexec /usr/bin/env \"$@\"\n"),
            None
        );
        assert_eq!(
            forwarded_launcher("#!/bin/sh\nexec /x/.hermes/bin/hermes acp \"$@\"\n"),
            None
        );
        assert_eq!(
            forwarded_launcher("#!/bin/sh\nexec rel/.hermes/bin/hermes \"$@\"\n"),
            None
        );
    }

    #[test]
    fn the_install_key_is_hermes_own() {
        // sha256("/opt/hermes")[:16], as Python's hashlib gives it.
        assert_eq!(install_key(Path::new("/opt/hermes")), "351f81cc06284494");
    }

    #[test]
    fn the_managed_settings_pin_the_server_and_asking() {
        let mut server =
            crate::server::ModelServer::parse("http://127.0.0.1:8010", "qwen4-35b").unwrap();
        server.context_tokens = std::num::NonZeroU32::new(131072);
        let text = managed_config(&server, "http://127.0.0.1:8080");
        for line in [
            "  provider: custom",
            "  base_url: \"http://127.0.0.1:8080/v1\"",
            "  default: \"qwen4-35b\"",
            "  api_key: \"workroom-local-model-no-key\"",
            "  context_length: 131072",
            "approvals:\n  mode: manual",
            "terminal:\n  backend: local",
        ] {
            assert!(text.contains(line), "{line}\n{text}");
        }
    }

    /// An install laid out as Hermes' installer lays it out, in a home folder of its own.
    fn installed(base: &Path) -> (PathBuf, PathBuf) {
        let home = base.join("home");
        let data = home.join(".hermes");
        let root = data.join("hermes-agent");
        std::fs::create_dir_all(root.join("pm")).unwrap();
        std::fs::write(root.join("hermes_bootstrap.py"), "").unwrap();
        let prefix = data.join("tools/python-3.14.9-linux");
        std::fs::create_dir_all(prefix.join("bin")).unwrap();
        std::fs::write(prefix.join("bin/python3"), "").unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        let env = data
            .join("installs")
            .join(install_key(&root))
            .join("environments/e1/venv");
        std::fs::create_dir_all(env.join("bin")).unwrap();
        std::os::unix::fs::symlink(prefix.join("bin/python3"), env.join("bin/python")).unwrap();
        std::fs::write(
            env.join("pyvenv.cfg"),
            format!(
                "home = {}\nversion_info = 3.14.9\n",
                prefix.join("bin").display()
            ),
        )
        .unwrap();
        std::fs::write(
            data.join("installs")
                .join(install_key(&root))
                .join("facts.json"),
            serde_json::json!({"packages": {"venv": {"environment": env}}, "schema": 1})
                .to_string(),
        )
        .unwrap();
        std::fs::write(data.join(".env"), "KEY=secret").unwrap();
        std::fs::write(data.join("auth.json"), "{}").unwrap();
        let bin = home.join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let program = bin.join("hermes");
        std::fs::write(
            &program,
            launcher(
                &prefix.join("bin/python3").to_string_lossy(),
                &root.to_string_lossy(),
            ),
        )
        .unwrap();
        (home, program)
    }

    fn scratch(name: &str) -> testdir::TestDir {
        testdir::TestDir::new("workroom-hermes", name)
    }

    #[test]
    fn an_install_is_found_from_its_launcher_and_shown_by_its_own_folders() {
        let base = scratch("found");
        let (home, program) = installed(&base);
        let got = find(&program, &home, &[]).unwrap();
        let data = home.join(".hermes");
        assert_eq!(got.root, data.join("hermes-agent"));
        assert!(got.python.ends_with("environments/e1/venv/bin/python"));
        assert_eq!(got.folders.len(), 3);
        for f in &got.folders {
            assert!(f.starts_with(&data) && f != &data, "{}", f.display());
            assert!(!f.join(".env").exists() && !f.join("auth.json").exists());
        }
        let args = got.args();
        assert_eq!(&args[..2], ["-I", "-c"]);
        assert!(args[2].contains(&format!("sys.path.insert(0, '{}')", got.root.display())));
        assert_eq!(args[3], "acp");
        // Hermes 1.0.4's layout: the launcher on PATH hands on to the one in the code folder.
        let inner = got.root.join(".hermes/bin/hermes");
        std::fs::create_dir_all(inner.parent().unwrap()).unwrap();
        std::fs::rename(&program, &inner).unwrap();
        std::fs::write(
            &program,
            format!("#!/bin/sh\nexec {} \"$@\"\n", inner.display()),
        )
        .unwrap();
        assert_eq!(find(&program, &home, &[]).unwrap().root, got.root);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn an_install_is_checked_again_before_each_turn() {
        let base = scratch("again");
        let (home, program) = installed(&base);
        let got = find(&program, &home, &[]).unwrap();
        assert_eq!(got.problem_now(), None);
        // A key file written into a shown folder after the install was found: refused from the next turn on.
        let late = got.root.join("config/.env");
        std::fs::create_dir_all(late.parent().unwrap()).unwrap();
        std::fs::write(&late, "K=v").unwrap();
        let said = got.problem_now().unwrap();
        assert!(
            said.contains("named .env") && said.contains("cannot be shown to the agent now"),
            "{said}"
        );
        // Asked by the check every turn makes before its sandbox is used.
        let agent = crate::entry::AgentEntry {
            id: "local".into(),
            kind: crate::kinds::AgentKind::Hermes,
            args: got.args(),
            program: program.clone(),
            program_named: program.clone(),
            login_file: None,
            egress: vec![],
            extra_ro: vec![],
            tools: vec![],
            user_home: Some(home.clone()),
            rules: crate::rules::Rules::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: Some(got.clone()),
        };
        assert_eq!(agent.check_tools(&base.join("data")), Err(said));
        std::fs::remove_file(&late).unwrap();
        assert_eq!(got.problem_now(), None);
        // Its Python gone.
        std::fs::remove_file(&got.python).unwrap();
        assert!(got.problem_now().unwrap().contains("is not there any more"));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn an_install_that_would_show_keys_is_refused() {
        let base = scratch("refused");
        let (home, program) = installed(&base);
        let data = home.join(".hermes");
        // A checkout with a .env of its own.
        std::fs::write(data.join("hermes-agent/.env"), "K=v").unwrap();
        assert!(find(&program, &home, &[])
            .unwrap_err()
            .contains("named .env"));
        std::fs::remove_file(data.join("hermes-agent/.env")).unwrap();
        // Deep in a folder that is shown: the whole folder is shown, so it is looked through whole.
        let deep = data.join("hermes-agent/plugins/web/config");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("auth.json"), "{}").unwrap();
        let said = find(&program, &home, &[]).unwrap_err();
        assert!(
            said.contains("named auth.json") && said.contains("plugins/web/config/auth.json"),
            "{said}"
        );
        std::fs::remove_file(deep.join("auth.json")).unwrap();
        // A link named so counts as well, and is not followed.
        std::os::unix::fs::symlink(data.join(".env"), deep.join(".env")).unwrap();
        assert!(find(&program, &home, &[])
            .unwrap_err()
            .contains("named .env"));
        std::fs::remove_file(deep.join(".env")).unwrap();
        // Deeper than is looked through: refused, not shown unlooked at.
        let mut far = data.join("hermes-agent");
        for i in 0..=MAX_LOOK_DEPTH {
            far = far.join(format!("d{i}"));
        }
        std::fs::create_dir_all(&far).unwrap();
        let said = find(&program, &home, &[]).unwrap_err();
        assert!(said.contains("folders deep"), "{said}");
        std::fs::remove_dir_all(data.join("hermes-agent/d0")).unwrap();
        assert!(find(&program, &home, &[]).is_ok());
        // A place the rules keep out, such as Workroom's data folder.
        let said = find(&program, &home, &[data.join("tools")]).unwrap_err();
        assert!(
            said.contains("which an agent is shown nothing of"),
            "{said}"
        );
        // Folders of ~/.hermes outside its install places, and the folder itself.
        for (folder, why) in [
            (data.clone(), "Hermes' own folder"),
            (data.join("profiles/x"), "outside its install"),
            (home.clone(), "whole home folder"),
        ] {
            std::fs::create_dir_all(&folder).unwrap();
            let said = folder_problem(&folder, &home, &data, &[]).unwrap();
            assert!(said.contains(why), "{}: {said}", folder.display());
        }
        assert_eq!(
            folder_problem(&data.join("installs"), &home, &data, &[]),
            None
        );
        // No record of an environment: the install is not finished.
        std::fs::remove_dir_all(data.join("installs")).unwrap();
        assert!(find(&program, &home, &[])
            .unwrap_err()
            .contains("hermes pm install"));
        // An old launcher.
        std::fs::write(
            &program,
            "#!/usr/bin/env bash\nexec /x/venv/bin/hermes \"$@\"\n",
        )
        .unwrap();
        assert!(find(&program, &home, &[])
            .unwrap_err()
            .contains("1.0 or later"));
        let _ = std::fs::remove_dir_all(base);
    }
}
