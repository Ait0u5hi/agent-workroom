//! Organizations: a person's agents, grouped. One person may have several, in any field: a software studio, a
//! newsroom, a research desk. An organization is a folder of plain files that a person can read, change by hand, copy
//! and keep in git. The page and a text editor change the same files; neither keeps a copy of its own.
//!
//! ```text
//! config.toml            the machine's settings: accounts, rules, network, folders, which project is in which org
//! org.md                 the built-in organization `default` (optional)
//! agents/                its named agents, as before there were organizations
//! workflows/             its workflows, one YAML file each (`workflows.rs`)
//! orgs/
//!   newsroom/
//!     org.md             the organization: a header, then its standing notes
//!     agents/            its named agents, one file each (`agent_files.rs`)
//!     workflows/         its workflows
//! ```
//!
//! The settings folder itself is the organization `default`: its `agents/` folder is the one named agents were
//! always in, so a setup from before organizations works unchanged, with nothing moved. Its `org.md` is optional;
//! every other organization needs one:
//!
//! ```text
//! ---
//! schema_version: 1
//! name: Newsroom
//! about: Drafts and checks the weekly letter
//! ---
//! Write in plain words. Name a source for every figure.
//! ```
//!
//! Only these three keys are read, each one line of plain text; the rest of the file is the organization's standing
//! notes, which the author agent of each of its tasks is given. A file with any other key, another
//! `schema_version`, or a value that is not plain is shown with what is wrong, and the organization is not used:
//! its agents are not offered and no task is made in it, so a task never runs with half of what the person wrote.
//! One named agent's file that is wrong is shown the same way and left out alone; the organization's other agents
//! still load.
//!
//! An organization's files hold nothing of the machine: no sign-in, key, host name or path. They have no key that
//! could: an agent names an account by its id, and the account itself stays in the settings file. So an
//! organization cannot widen what the settings allow. It has no key for rules, network or folders at all; when it
//! gets one, that key may only narrow.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::agent_files;

/// The built-in organization: the settings folder itself.
pub const DEFAULT: &str = "default";
/// The keys an `org.md` header may have, in the order they are written.
pub const KEYS: [&str; 3] = ["schema_version", "name", "about"];
/// The one version of the file this program reads.
pub const SCHEMA_VERSION: &str = "1";
/// The longest standing notes.
pub const MAX_NOTES: usize = agent_files::MAX_INSTRUCTIONS;
const MAX_NAME: usize = 60;
const MAX_ABOUT: usize = 300;
/// The most organizations read from the folder.
const MAX_ORGS: usize = 100;

/// An organization as its `org.md` says it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Org {
    /// The folder's name: lower-case letters, digits and dashes. `default` is the built-in one.
    pub id: String,
    pub name: String,
    pub about: String,
    /// The file's body: what the organization's author agents are told.
    pub notes: String,
}

/// The settings folder, which holds the organizations.
pub fn root() -> Option<PathBuf> {
    crate::settings::file_path().and_then(|p| p.parent().map(Path::to_path_buf))
}

/// A word that can name an organization: a short slug, as a named agent's file name.
pub fn id_ok(id: &str) -> bool {
    agent_files::id_ok(id)
}

/// The organization's folder: the settings folder for `default`, `orgs/ID` in it for another.
pub fn folder_of(root: &Path, id: &str) -> PathBuf {
    if id == DEFAULT {
        root.to_path_buf()
    } else {
        root.join("orgs").join(id)
    }
}

/// The folder of the organization's named agents.
pub fn agents_of(root: &Path, id: &str) -> PathBuf {
    folder_of(root, id).join("agents")
}

impl Org {
    /// The built-in organization when it has no `org.md`: a name and no notes.
    pub fn builtin() -> Org {
        Org {
            id: DEFAULT.into(),
            name: "Default".into(),
            ..Org::default()
        }
    }

    pub fn check(&self) -> Result<(), String> {
        if !id_ok(&self.id) {
            return Err(format!(
                "{:?} is not a folder name of lower-case letters, digits and dashes",
                self.id
            ));
        }
        if self.name.trim().is_empty() {
            return Err("an organization needs a name".into());
        }
        agent_files::plain("name", &self.name, MAX_NAME)?;
        agent_files::plain("about", &self.about, MAX_ABOUT)?;
        if self.notes.len() > MAX_NOTES {
            return Err(format!("the notes are longer than {} KB", MAX_NOTES >> 10));
        }
        Ok(())
    }

    /// Read an `org.md`. `id` is its folder's name.
    pub fn parse(id: &str, text: &str) -> Result<Org, String> {
        let (head, notes) = agent_files::header(text, &KEYS, "an organization")?;
        let mut org = Org {
            id: id.to_string(),
            notes,
            ..Org::default()
        };
        let mut version = None;
        for (key, v) in head {
            match key {
                "schema_version" => version = Some(v),
                "name" => org.name = v,
                _ => org.about = v,
            }
        }
        match version.as_deref() {
            Some(SCHEMA_VERSION) => {}
            Some(other) => {
                return Err(format!(
                    "schema_version is {other:?}, and this Workroom reads {SCHEMA_VERSION}"
                ))
            }
            None => {
                return Err(format!(
                    "the header has no schema_version (schema_version: {SCHEMA_VERSION})"
                ))
            }
        }
        org.check()?;
        Ok(org)
    }

    /// The file's text.
    pub fn render(&self) -> String {
        let mut out = format!(
            "---\nschema_version: {SCHEMA_VERSION}\nname: {}\n",
            self.name
        );
        if !self.about.is_empty() {
            out.push_str(&format!("about: {}\n", self.about));
        }
        out.push_str("---\n");
        if !self.notes.is_empty() {
            out.push('\n');
            out.push_str(&self.notes);
            out.push('\n');
        }
        out
    }

    pub fn json(&self) -> Value {
        json!({"id": self.id, "name": self.name, "about": self.about, "notes": self.notes})
    }
}

/// One organization as its files are now, or why it cannot be used. `Ok(None)`: there is no such organization.
pub fn read(root: &Path, id: &str) -> Result<Option<Org>, String> {
    if !id_ok(id) {
        return Ok(None);
    }
    let dir = folder_of(root, id);
    let file = dir.join("org.md");
    if id != DEFAULT && !dir.is_dir() {
        return Ok(None);
    }
    match std::fs::metadata(&file) {
        Err(_) if id == DEFAULT => Ok(Some(Org::builtin())),
        Err(_) => Err("its folder has no org.md (when an organization is removed, the files it does not remove stay in its folder: add an organization with this id to use them again, or take the folder away)".into()),
        Ok(m) if m.len() > (MAX_NOTES as u64) + 4096 => {
            Err("org.md: the file is too long to be an organization".into())
        }
        Ok(_) => std::fs::read_to_string(&file)
            .map_err(|e| format!("org.md cannot be read: {e}"))
            .and_then(|t| Org::parse(id, &t).map_err(|why| format!("org.md: {why}")))
            .map(Some),
    }
}

/// The organization a task is made in: as its files say it now. One that is not there, or whose `org.md` is wrong,
/// is refused with the reason.
pub fn load(root: &Path, id: &str) -> Result<Org, String> {
    match read(root, id) {
        Ok(Some(org)) => Ok(org),
        Ok(None) => Err(format!(
            "there is no organization {id:?} ({} has no such folder with an org.md)",
            root.join("orgs").display()
        )),
        Err(why) => Err(cannot_use(id, &why)),
    }
}

/// Why an organization that is there cannot be used, in words.
pub fn cannot_use(id: &str, why: &str) -> String {
    format!("the organization {id:?} cannot be used: {why}")
}

/// One organization of the folder: what its `org.md` says, or why it is not used, and each file of its `agents/`.
pub struct Listed {
    pub id: String,
    pub folder: PathBuf,
    pub org: Result<Org, String>,
    pub agents: Vec<agent_files::Listed>,
}

/// Every organization: the built-in one first, then each folder of `orgs/` by name. A folder whose name cannot be
/// an organization's is listed with that said. Files that are not folders, and names that start with a dot, are
/// not organizations.
pub fn list(root: &Path) -> Vec<Listed> {
    let mut names: Vec<String> = std::fs::read_dir(root.join("orgs"))
        .map(|read| {
            read.flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names.truncate(MAX_ORGS);
    let one = |id: String, org: Result<Org, String>| Listed {
        folder: folder_of(root, &id),
        agents: agent_files::list(&agents_of(root, &id)),
        org,
        id,
    };
    let mut out = vec![one(
        DEFAULT.into(),
        read(root, DEFAULT).map(|o| o.unwrap_or_else(Org::builtin)),
    )];
    for name in names {
        let org = if name == DEFAULT {
            Err(
                "default is the built-in organization, whose files are beside the settings file"
                    .into(),
            )
        } else if !id_ok(&name) {
            Err("its folder name is not lower-case letters, digits and dashes".into())
        } else {
            read(root, &name).and_then(|o| o.ok_or_else(|| "its folder cannot be read".into()))
        };
        // `orgs/default` would otherwise be shown with the built-in one's folder and agents.
        if name == DEFAULT {
            out.push(Listed {
                folder: root.join("orgs").join(DEFAULT),
                agents: Vec::new(),
                org,
                id: name,
            });
        } else {
            out.push(one(name, org));
        }
    }
    out
}

/// Write an organization's `org.md`, in place of the one it has, and make the folders beside it. Written whole,
/// then moved into place.
pub fn save(root: &Path, org: &Org) -> Result<PathBuf, String> {
    org.check()?;
    let dir = folder_of(root, &org.id);
    for d in [dir.clone(), dir.join("agents"), dir.join("workflows")] {
        std::fs::create_dir_all(&d).map_err(|e| format!("cannot make {}: {e}", d.display()))?;
    }
    let path = dir.join("org.md");
    crate::fsutil::write_atomic(
        &path,
        org.render().as_bytes(),
        crate::fsutil::WriteOpts::PLAIN,
    )
    .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// The name a record actor has for an agent at work in an organization: `agent:ID` in the built-in one, as before
/// there were organizations, and `agent:ORG/ID` in another, so two organizations' agents are never one actor.
pub fn agent_actor(org: &str, agent: &str) -> String {
    if org.is_empty() || org == DEFAULT {
        format!("agent:{agent}")
    } else {
        format!("agent:{org}/{agent}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Org {
        Org {
            id: "newsroom".into(),
            name: "Newsroom".into(),
            about: "Drafts and checks the weekly letter".into(),
            notes: "Write in plain words.\n\n- name a source".into(),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("workroom-orgs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_org_file_reads_back_as_it_was_written() {
        let org = sample();
        let text = org.render();
        assert!(
            text.starts_with("---\nschema_version: 1\nname: Newsroom\n"),
            "{text}"
        );
        assert_eq!(Org::parse("newsroom", &text), Ok(org.clone()));
        let bare = Org {
            about: String::new(),
            notes: String::new(),
            ..org
        };
        assert_eq!(
            bare.render(),
            "---\nschema_version: 1\nname: Newsroom\n---\n"
        );
        assert_eq!(Org::parse("newsroom", &bare.render()), Ok(bare));
    }

    #[test]
    fn a_key_it_does_not_know_a_version_it_does_not_read_or_a_bad_value_refuses_the_file() {
        let refused = [
            // Nothing of the machine, and nothing that could widen what the settings allow, has a key.
            (
                "schema_version: 1\nname: a\nrules.commands: allow\n",
                "not a key an organization has",
            ),
            (
                "schema_version: 1\nname: a\negress: example.com:443\n",
                "not a key",
            ),
            (
                "schema_version: 1\nname: a\ntools: /opt/tools\n",
                "not a key",
            ),
            (
                "schema_version: 1\nname: a\nlogin_dir: ~/.claude\n",
                "not a key",
            ),
            ("schema_version: 1\nname: a\naccount: work\n", "not a key"),
            ("schema_version: 2\nname: a\n", "this Workroom reads 1"),
            ("schema_version: one\nname: a\n", "this Workroom reads 1"),
            ("name: a\n", "no schema_version"),
            ("schema_version: 1\n", "needs a name"),
            ("schema_version: 1\nname: a\nname: b\n", "twice"),
            ("schema_version: 1\nname a\n", "key: value"),
        ];
        for (head, why) in refused {
            let said = Org::parse("x", &format!("---\n{head}---\n")).unwrap_err();
            assert!(said.contains(why), "{head:?}: {said}");
        }
        assert!(Org::parse("x", "name: a\n").unwrap_err().contains("---"));
        let long = Org {
            notes: "x".repeat(MAX_NOTES + 1),
            ..sample()
        };
        assert!(long.check().unwrap_err().contains("longer"));
        let two_lines = Org {
            about: "a\nb".into(),
            ..sample()
        };
        assert!(two_lines.check().is_err());
        for bad in ["", "News room", "../x", "-a", "A"] {
            let named = Org {
                id: bad.into(),
                ..sample()
            };
            assert!(named.check().is_err(), "{bad}");
        }
    }

    #[test]
    fn the_settings_folder_is_the_default_organization_with_nothing_moved() {
        let root = scratch("default");
        // A setup from before organizations: named agents in agents/, and no org.md.
        let agent = "---\nname: Writer\nkind: claude\n---\nWrite.\n";
        std::fs::create_dir_all(root.join("agents")).unwrap();
        std::fs::write(root.join("agents/writer.md"), agent).unwrap();
        assert_eq!(folder_of(&root, DEFAULT), root);
        assert_eq!(agents_of(&root, DEFAULT), root.join("agents"));
        assert_eq!(load(&root, DEFAULT), Ok(Org::builtin()));
        let all = list(&root);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, DEFAULT);
        assert_eq!(all[0].agents.len(), 1);
        assert!(all[0].agents[0].agent.is_ok());
        // Its optional org.md gives it a name and notes; a wrong one refuses it.
        std::fs::write(
            root.join("org.md"),
            "---\nschema_version: 1\nname: Studio\n---\nShip small.\n",
        )
        .unwrap();
        let org = load(&root, DEFAULT).unwrap();
        assert_eq!(
            (org.name.as_str(), org.notes.as_str()),
            ("Studio", "Ship small.")
        );
        std::fs::write(root.join("org.md"), "---\nname: Studio\n---\n").unwrap();
        let said = load(&root, DEFAULT).unwrap_err();
        assert!(
            said.contains("cannot be used") && said.contains("schema_version"),
            "{said}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn each_folder_of_orgs_is_one_and_a_wrong_one_says_why_and_is_not_used() {
        let root = scratch("list");
        let made = save(&root, &sample()).unwrap();
        assert_eq!(made, root.join("orgs/newsroom/org.md"));
        // The places for its agents and its workflows are made with it.
        assert!(root.join("orgs/newsroom/agents").is_dir());
        assert!(root.join("orgs/newsroom/workflows").is_dir());
        let agents = root.join("orgs/newsroom/agents");
        std::fs::write(
            agents.join("editor.md"),
            "---\nname: Editor\nkind: claude\n---\n",
        )
        .unwrap();
        std::fs::write(
            agents.join("broken.md"),
            "---\nname: b\nkind: claude\nsecret: x\n---\n",
        )
        .unwrap();
        for (dir, text) in [
            (
                "research",
                Some("---\nschema_version: 1\nname: Research\nnetwork: all\n---\n"),
            ),
            ("empty", None),
            ("Not Ok", Some("---\nschema_version: 1\nname: n\n---\n")),
            ("default", Some("---\nschema_version: 1\nname: n\n---\n")),
            (".git", None),
        ] {
            std::fs::create_dir_all(root.join("orgs").join(dir)).unwrap();
            if let Some(text) = text {
                std::fs::write(root.join("orgs").join(dir).join("org.md"), text).unwrap();
            }
        }
        std::fs::write(root.join("orgs/README.md"), "not an organization").unwrap();
        let all = list(&root);
        let ids: Vec<&str> = all.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(
            ids,
            ["default", "Not Ok", "default", "empty", "newsroom", "research"]
        );
        let by = |id: &str| all.iter().rfind(|l| l.id == id).unwrap();
        assert_eq!(by("newsroom").org.as_ref().unwrap(), &sample());
        // One wrong agent file is left out alone: the organization and its other agent load.
        let named: Vec<(&str, bool)> = by("newsroom")
            .agents
            .iter()
            .map(|a| (a.id.as_str(), a.agent.is_ok()))
            .collect();
        assert_eq!(named, [("broken", false), ("editor", true)]);
        // A wrong org.md refuses the whole organization.
        for (id, why) in [
            ("research", "not a key"),
            ("empty", "no org.md"),
            ("Not Ok", "folder name"),
            ("default", "built-in"),
        ] {
            let said = by(id).org.as_ref().unwrap_err();
            assert!(said.contains(why), "{id}: {said}");
        }
        assert!(
            all[0].org.is_ok(),
            "the built-in one is not the folder orgs/default"
        );
        assert!(load(&root, "research")
            .unwrap_err()
            .contains("cannot be used"));
        assert!(load(&root, "nobody")
            .unwrap_err()
            .contains("no organization"));
        assert!(load(&root, "../newsroom")
            .unwrap_err()
            .contains("no organization"));
        assert!(load(&root, "Not Ok")
            .unwrap_err()
            .contains("no organization"));
        // No half-written file is left behind.
        assert!(std::fs::read_dir(root.join("orgs/newsroom"))
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().ends_with(".new")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_agent_actor_is_named_with_its_organization_outside_the_built_in_one() {
        assert_eq!(agent_actor("", "claude"), "agent:claude");
        assert_eq!(agent_actor(DEFAULT, "claude"), "agent:claude");
        assert_eq!(agent_actor("newsroom", "claude"), "agent:newsroom/claude");
        assert_ne!(
            agent_actor("newsroom", "work"),
            agent_actor("studio", "work")
        );
    }
}
