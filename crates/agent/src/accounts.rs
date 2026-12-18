//! Accounts: the logins a person already has, each one an agent program on this machine with the place that program
//! keeps one login in. A person with two subscriptions to one program has two accounts of its kind.
//!
//! - Each kind's own default login (`~/.claude`, `~/.copilot`, Antigravity CLI's one place) is an account without
//!   being written anywhere. Its id is the kind's word (`claude`), as before there were accounts.
//! - A second login is a second folder of the program's own, which the program is pointed at with its own variable
//!   ([`AgentKind::login_dir_var`]): `CLAUDE_CONFIG_DIR` for Claude Code, `COPILOT_HOME` for Copilot CLI. Antigravity
//!   CLI has no such variable, so it has its one default login on a machine and a login folder for it is refused.
//! - Nothing here opens, copies or passes on a sign-in. An account names a folder; the program signs in there
//!   itself, in the person's own terminal ([`Account::sign_in_command`]), and a task that runs as the account is
//!   shown that folder's sign-in file read-only, exactly as a task of the default login is shown the default one
//!   (`entry.rs`).
//! - An account can instead name a model server of the person's own (`server.rs`): a local-model account. It has no
//!   sign-in at all, so no sign-in file is shown to its tasks, the default login's neither, and a login folder for
//!   it is refused.
//! - One account is never tried in place of another: a task runs as the account it was made for or not at all.
//!
//! What is promised of a login folder is checked by name and by where links lead ([`login_dir`]), not by looking
//! into it.

use std::path::{Component, Path, PathBuf};

use crate::entry::settled;
use crate::kinds::AgentKind;
use crate::server::ModelServer;

/// The longest id of an account.
pub const MAX_ID: usize = 32;
/// The longest label of an account.
pub const MAX_LABEL: usize = 60;
/// The longest login folder, as written.
const MAX_DIR: usize = 1024;

/// One account of the settings file (`[accounts.ID]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// Its name in the settings, in tasks and in the record: lower-case letters, digits and dashes.
    pub id: String,
    pub kind: AgentKind,
    /// What a person calls it. Empty: the program's name with the id.
    pub label: String,
    /// The program's own folder for this login, by its full path. None: the kind's default place.
    pub login_dir: Option<PathBuf>,
    /// The program, when it is not the kind's own as found on PATH.
    pub program: Option<String>,
    /// The person's own model server, for a local-model account (`server.rs`). Such an account has no sign-in.
    pub server: Option<ModelServer>,
    /// What an account of an open ACP agent (`acp`) names of its own: the words that start its program, its network
    /// list and its sign-in file. Empty for every other kind, whose program Workroom knows.
    pub acp: AcpOwn,
}

/// What an account of an open ACP agent (`acp`) says of its own program: a named profile of a program Workroom does
/// not know, beside the one `agent.kind = "acp"` runs. Each is that account's alone: an account is never given the
/// words, network list or sign-in that the settings set for `agent.kind = "acp"`, which are another program's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AcpOwn {
    /// The words after the program that start its ACP mode (`args`), split at spaces. Empty: none.
    pub args: Vec<String>,
    /// The places it may reach on the network (`egress`), each `host:port`. Empty: no network at all.
    pub egress: Vec<(String, u16)>,
    /// The file the program keeps its sign-in in (`login_file`), by its full path: shown read-only, as a kind's
    /// default sign-in is, and never opened by Workroom. None: no sign-in is shown.
    pub sign_in_file: Option<PathBuf>,
}

/// Is this a name an account can have? A short slug, and not a kind's word: that is the name of the kind's own
/// default login.
pub fn id_ok(id: &str) -> Result<(), String> {
    let rule = crate::slug::SlugRule {
        max: MAX_ID,
        letter_first: false,
        trailing_dash: false,
        underscore: false,
    };
    if !crate::slug::slug_ok(id, rule) {
        return Err(format!(
            "an account is named with at most {MAX_ID} lower-case letters, digits and dashes (got {id:?})"
        ));
    }
    if let Some(kind) = AgentKind::of_default_login(id) {
        return Err(format!(
            "{id} is the name of {}'s own default login, which is there without being written; give the account \
             another name",
            kind.name()
        ));
    }
    Ok(())
}

impl Account {
    /// The account's sign-in file, when it has a login folder of its own. It is named, never opened.
    pub fn login_file(&self) -> Option<PathBuf> {
        if let Some(file) = &self.acp.sign_in_file {
            return Some(file.clone());
        }
        let (_, file) = self.kind.login_dir_file()?;
        self.login_dir.as_ref().map(|d| d.join(file))
    }

    /// What no agent is shown as a tool folder, whichever account it runs as: the login folder and the sign-in file.
    pub fn kept(&self) -> Vec<PathBuf> {
        self.login_dir
            .iter()
            .cloned()
            .chain(self.login_file())
            .collect()
    }

    /// The account's name for a person.
    pub fn name(&self) -> String {
        if self.label.trim().is_empty() {
            format!("{} ({})", self.kind.name(), self.id)
        } else {
            self.label.trim().to_string()
        }
    }

    /// The variable that points the program at this account's folder, with the folder, for one run of the program
    /// outside the sandbox (its "am I signed in?"). None for an account of the default place.
    pub fn env(&self) -> Option<(&'static str, String)> {
        let var = self.kind.login_dir_var()?;
        let dir = self.login_dir.as_ref()?;
        Some((var, dir.to_string_lossy().into_owned()))
    }

    /// The command that signs this account in, for the person to run in a terminal on this machine: the program's
    /// own command, led by the variable that names the account's folder. Workroom never runs it.
    pub fn sign_in_command(&self) -> Option<String> {
        if self.server.is_some() {
            // A local-model account has nothing to sign in to.
            return None;
        }
        let program = self
            .program
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty());
        sign_in_command_of(self.kind, self.login_dir.as_deref(), program)
    }
}

/// The program's own sign-in command, with the variable that names a login folder in front when there is one.
pub fn sign_in_command(kind: AgentKind, login_dir: Option<&Path>) -> Option<String> {
    sign_in_command_of(kind, login_dir, None)
}

/// The same, run with `program` (an account's program of its own) in place of the one the kind's command names: an
/// account of another install signs in with that install, not the one found on PATH.
pub fn sign_in_command_of(
    kind: AgentKind,
    login_dir: Option<&Path>,
    program: Option<&str>,
) -> Option<String> {
    let own = kind.sign_in_command()?;
    let command = match program {
        Some(program) => {
            let args = own.split_once(' ').map_or("", |(_, args)| args);
            // A program under the home folder keeps its `~/`, which the shell reads only unquoted.
            let program = match program.strip_prefix("~/") {
                Some(rest) => format!("~/{}", shell_word(rest)),
                None => shell_word(program),
            };
            format!("{program} {args}").trim_end().to_string()
        }
        None => own.to_string(),
    };
    match kind.login_dir_var().zip(login_dir) {
        Some((var, dir)) => Some(format!(
            "{var}={} {command}",
            shell_word(&dir.to_string_lossy())
        )),
        None => Some(command),
    }
}

/// A word as a shell takes it whole, to show a command a person can paste: as it is when it is plain, else in single
/// quotes. Plain is letters, digits and `/ . _ - + @ = , : %`, none of which a POSIX shell reads as anything but
/// itself in a word.
pub fn shell_word(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+@=,:%".contains(c));
    if plain {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// An account's login folder from what the settings say, by its full path, or why it is refused.
///
/// It is absolute or starts with `~/`; it lies inside the person's home folder and is not the home folder itself;
/// it does not meet Workroom's data folder or a project (`projects`, each by its folder), by its name or by where
/// links lead; and it is not the kind's own default folder, which is the kind's default login already. The folder
/// need not be there yet: the program makes it when the person signs in. A kind whose folder cannot be moved has no
/// login folder at all.
pub fn login_dir(
    kind: AgentKind,
    text: &str,
    home: Option<&Path>,
    data: &Path,
    projects: &[PathBuf],
) -> Result<PathBuf, String> {
    let bad = |why: &str| Err(format!("login_dir {text:?}: {why}"));
    let Some((usual, _)) = kind
        .login_dir_file()
        .filter(|_| kind.login_dir_var().is_some())
    else {
        return Err(match kind {
            AgentKind::Antigravity => "Antigravity CLI keeps its login in one place and has no setting to move it, \
                                       so it has the one login of this machine: an account of it has no login_dir"
                .to_string(),
            _ => format!("an account of {} has no login_dir", kind.name()),
        });
    };
    if text.len() > MAX_DIR || text.chars().any(char::is_control) {
        return bad("a folder is one line of plain text");
    }
    let Some(home) = home else {
        return bad("HOME is not set, so the home folder is not known");
    };
    let dir = match text.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if text.starts_with('/') => PathBuf::from(text),
        None => {
            return bad("give the folder as an absolute path, or from your home folder as ~/NAME")
        }
    };
    if dir.components().any(|c| c == Component::ParentDir) {
        return bad("name the folder without `..`");
    }
    // As components, so `~/a/./b/` and `~/a/b` are one folder.
    let dir: PathBuf = dir.components().collect();
    if dir.to_str().is_none() {
        return bad("its name is not plain text");
    }
    let (real, real_home) = (settled(&dir), settled(home));
    if !real.starts_with(&real_home) || !dir.starts_with(home) && !dir.starts_with(&real_home) {
        return bad("an account's login folder lies inside your home folder");
    }
    if real == real_home {
        return bad("is your whole home folder; give the account a folder of its own, such as ~/.claude-work");
    }
    if std::fs::symlink_metadata(&real).is_ok_and(|m| !m.is_dir()) {
        return bad("is not a folder");
    }
    let meets = |place: &Path| folders_meet(&dir, place);
    if meets(data) {
        return bad("meets Workroom's data folder; give the account a folder of its own");
    }
    if let Some(project) = projects.iter().find(|p| meets(p)) {
        return bad(&format!(
            "meets the project {}; a login is kept outside every project",
            project.display()
        ));
    }
    if real == settled(&home.join(usual)) {
        return bad(&format!(
            "is {}'s own default folder: that login is the account `{}` already",
            kind.name(),
            kind.word()
        ));
    }
    Ok(dir)
}

/// The sign-in file of an open ACP agent's account (`login_file`) from what the settings say, by its full path, or why
/// it is refused. It is named, never opened.
///
/// It is absolute or starts with `~/`; it lies inside the person's home folder and is not a folder; and it does not
/// meet Workroom's data folder or a project, by its name or by where links lead. It need not be there yet: the program
/// writes it when the person signs in.
pub fn sign_in_file(
    text: &str,
    home: Option<&Path>,
    data: &Path,
    projects: &[PathBuf],
) -> Result<PathBuf, String> {
    let bad = |why: &str| Err(format!("login_file {text:?}: {why}"));
    if text.len() > MAX_DIR || text.chars().any(char::is_control) {
        return bad("a file is one line of plain text");
    }
    let Some(home) = home else {
        return bad("HOME is not set, so the home folder is not known");
    };
    let file = match text.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if text.starts_with('/') => PathBuf::from(text),
        None => {
            return bad("give the file as an absolute path, or from your home folder as ~/NAME")
        }
    };
    if file.components().any(|c| c == Component::ParentDir) {
        return bad("name the file without `..`");
    }
    let file: PathBuf = file.components().collect();
    if file.to_str().is_none() {
        return bad("its name is not plain text");
    }
    let (real, real_home) = (settled(&file), settled(home));
    if !real.starts_with(&real_home) || !file.starts_with(home) && !file.starts_with(&real_home) {
        return bad("an account's sign-in file lies inside your home folder");
    }
    if real == real_home || std::fs::symlink_metadata(&real).is_ok_and(|m| m.is_dir()) {
        return bad("is a folder; name the one file the program keeps its sign-in in");
    }
    if folders_meet(&file, data) {
        return bad("meets Workroom's data folder");
    }
    if let Some(project) = projects.iter().find(|p| folders_meet(&file, p)) {
        return bad(&format!(
            "lies in the project {}; a sign-in is kept outside every project",
            project.display()
        ));
    }
    Ok(file)
}

/// Do two folders meet: is one of them the other, or inside it? Each is taken by its name and by where it leads, so
/// a link to a folder meets what the folder meets.
pub fn folders_meet(a: &Path, b: &Path) -> bool {
    let (a_real, b_real) = (settled(a), settled(b));
    [a, a_real.as_path()].iter().any(|x| {
        [b, b_real.as_path()]
            .iter()
            .any(|y| x.starts_with(y) || y.starts_with(x))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn people_home(name: &str) -> PathBuf {
        let base =
            std::env::temp_dir().join(format!("workroom-accounts-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for d in [
            "me/.local/share/workroom",
            "me/work/site",
            "me/.claude",
            "far/logins",
        ] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        std::fs::canonicalize(base).unwrap()
    }

    #[test]
    fn an_account_is_named_with_a_short_slug_that_is_not_a_kinds_word() {
        for id in ["work", "claude-2", "a", "x1-y2"] {
            assert_eq!(id_ok(id), Ok(()), "{id}");
        }
        let long = "a".repeat(MAX_ID + 1);
        for id in [
            "",
            "Work",
            "my account",
            "-work",
            "work-",
            "a/b",
            "a.b",
            long.as_str(),
        ] {
            assert!(id_ok(id).is_err(), "{id}");
        }
        for kind in AgentKind::ALL {
            if kind.needs_model_server() {
                // No default login of its own: an account of another kind may have been named so before.
                assert_eq!(id_ok(kind.word()), Ok(()), "{}", kind.word());
                continue;
            }
            let said = id_ok(kind.word()).unwrap_err();
            assert!(said.contains("default login"), "{said}");
        }
    }

    #[test]
    fn a_login_folder_lies_in_the_home_folder_and_meets_neither_the_data_folder_nor_a_project() {
        let base = people_home("dir");
        let me = base.join("me");
        let data = me.join(".local/share/workroom");
        let projects = vec![me.join("work/site")];
        let ask = |kind, text: &str| login_dir(kind, text, Some(&me), &data, &projects);
        let claude = |text: &str| ask(AgentKind::Claude, text);
        assert_eq!(claude("~/.claude-work").unwrap(), me.join(".claude-work"));
        assert_eq!(claude("~/logins/./work/").unwrap(), me.join("logins/work"));
        let full = me.join("logins/b");
        assert_eq!(claude(full.to_str().unwrap()).unwrap(), full);
        assert_eq!(
            ask(AgentKind::Copilot, "~/.copilot-work").unwrap(),
            me.join(".copilot-work")
        );
        for (text, why) in [
            ("logins/work", "absolute path"),
            ("~", "absolute path"),
            ("~/", "whole home folder"),
            ("~/../far/logins", "without `..`"),
            ("/etc/claude", "inside your home folder"),
            ("~/.local/share/workroom/logins/a", "data folder"),
            ("~/.local", "data folder"),
            ("~/work/site/.login", "the project"),
            ("~/work", "the project"),
            ("~/.claude", "default folder"),
            ("~/a\nb", "one line"),
        ] {
            let said = claude(text).unwrap_err();
            assert!(said.contains(why), "{text}: {said}");
        }
        // Copilot's default folder is its own, not Claude Code's.
        assert!(ask(AgentKind::Copilot, "~/.copilot")
            .unwrap_err()
            .contains("default folder"));
        // A link that leads out of the home folder, into the data folder or into a project is followed.
        for (to, at, why) in [
            (base.join("far/logins"), "out", "inside your home folder"),
            (data.clone(), "to-data", "data folder"),
            (me.join("work/site"), "to-site", "the project"),
            (me.join(".claude"), "to-default", "default folder"),
        ] {
            std::os::unix::fs::symlink(to, me.join(at)).unwrap();
            let said = claude(&format!("~/{at}")).unwrap_err();
            assert!(said.contains(why), "{at}: {said}");
            let said = claude(&format!("~/{at}/deeper"));
            assert!(said.is_err() || at == "to-default", "{at}/deeper");
        }
        std::fs::write(me.join("a-file"), "").unwrap();
        assert!(claude("~/a-file").unwrap_err().contains("not a folder"));
        let no_home = login_dir(AgentKind::Claude, "~/x", None, &data, &[]);
        assert!(no_home.unwrap_err().contains("HOME is not set"));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn antigravity_and_an_open_acp_agent_have_no_login_folder() {
        let base = people_home("none");
        let me = base.join("me");
        let data = me.join(".local/share/workroom");
        let agy =
            login_dir(AgentKind::Antigravity, "~/.agy-work", Some(&me), &data, &[]).unwrap_err();
        assert!(agy.contains("one login of this machine"), "{agy}");
        assert!(login_dir(AgentKind::Acp, "~/.acp", Some(&me), &data, &[]).is_err());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn an_account_names_its_sign_in_file_and_the_command_that_signs_it_in() {
        let work = Account {
            id: "work".into(),
            kind: AgentKind::Claude,
            label: String::new(),
            login_dir: Some("/srv/person/.claude-work".into()),
            program: None,
            server: None,
            acp: Default::default(),
        };
        assert_eq!(
            work.login_file(),
            Some(PathBuf::from("/srv/person/.claude-work/.credentials.json"))
        );
        assert_eq!(work.kept().len(), 2);
        assert_eq!(work.name(), "Claude Code (work)");
        assert_eq!(
            work.env(),
            Some(("CLAUDE_CONFIG_DIR", "/srv/person/.claude-work".to_string()))
        );
        assert_eq!(
            work.sign_in_command().unwrap(),
            "CLAUDE_CONFIG_DIR=/srv/person/.claude-work claude auth login"
        );
        let team = Account {
            id: "team".into(),
            kind: AgentKind::Copilot,
            label: " The team's plan ".into(),
            login_dir: Some("/srv/person/copilot team".into()),
            program: None,
            server: None,
            acp: Default::default(),
        };
        assert_eq!(team.name(), "The team's plan");
        assert_eq!(
            team.login_file(),
            Some(PathBuf::from("/srv/person/copilot team/config.json"))
        );
        assert_eq!(
            team.sign_in_command().unwrap(),
            "COPILOT_HOME='/srv/person/copilot team' copilot login"
        );
        // An account of a program of its own signs in with that program.
        let own = Account {
            program: Some("/opt/claude-next/bin/claude".into()),
            ..work.clone()
        };
        assert_eq!(
            own.sign_in_command().unwrap(),
            "CLAUDE_CONFIG_DIR=/srv/person/.claude-work /opt/claude-next/bin/claude auth login"
        );
        let home = Account {
            program: Some("~/tools/my agy".into()),
            login_dir: None,
            kind: AgentKind::Antigravity,
            ..work.clone()
        };
        assert_eq!(
            home.sign_in_command().unwrap(),
            "~/'tools/my agy' login --no-browser"
        );
        // An account of the default place: the program's own command, and nothing kept beyond the kind's own.
        let plain = Account {
            id: "agy-main".into(),
            kind: AgentKind::Antigravity,
            label: String::new(),
            login_dir: None,
            program: None,
            server: None,
            acp: Default::default(),
        };
        assert_eq!(plain.login_file(), None);
        assert!(plain.kept().is_empty() && plain.env().is_none());
        assert_eq!(plain.sign_in_command().unwrap(), "agy login --no-browser");
        assert_eq!(shell_word("it's"), "'it'\\''s'");
        assert_eq!(shell_word(""), "''");
    }

    #[test]
    fn a_word_is_quoted_only_when_a_shell_would_read_more_into_it() {
        for plain in [
            "/a/b-1.0/workroom",
            "a:b",
            "50%",
            "k=v,w",
            "me@host", // leak-gate: allow an example address in a test, names nobody
            "x+y_z.md",
        ] {
            assert_eq!(shell_word(plain), plain);
        }
        for (word, quoted) in [
            ("/a b/h", "'/a b/h'"),
            ("/it's", "'/it'\\''s'"),
            ("$HOME", "'$HOME'"),
            ("a;b", "'a;b'"),
            ("~/x", "'~/x'"),
            ("*", "'*'"),
            ("a\nb", "'a\nb'"),
        ] {
            assert_eq!(shell_word(word), quoted, "{word:?}");
        }
    }
}
