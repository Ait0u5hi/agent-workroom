//! Goals: what a person's work is for, across projects. A project is a folder where tasks run; a goal is a product,
//! a push to tidy things up, a design system: work that can touch several projects at once. A task belongs to one
//! project and may belong to one goal of its organization.
//!
//! A goal is a plain file in its organization's folder, beside the named agents and the workflows:
//!
//! ```text
//! orgs/
//!   studio/
//!     org.md
//!     agents/
//!     workflows/
//!     goals/
//!       front-end-design.md
//! ```
//!
//! (The built-in organization's are in `goals/` beside the settings file.) A file looks like this:
//!
//! ```text
//! ---
//! schema_version: 1
//! name: Front-end design
//! about: One design system for every page
//! status: active
//! ---
//! Use the shared design tokens. Never write a colour by hand.
//! ```
//!
//! Only these four keys are read, each one line of plain text; the rest is the goal's notes, which the agent of each
//! of its tasks is given, after the organization's. `status` is `active` (the default when it is left out), `paused`
//! or `done`: only an active goal takes new tasks; a paused or done one keeps the tasks it has. A file that is wrong
//! is shown with what is wrong and not used: no task is put in it.
//!
//! A goal holds nothing of the machine and widens nothing: no key names an account, a folder, a rule or a place on
//! the network. What it does is group work, and say what the work is for.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::{agent_files, orgs};

/// The keys a goal's header may have, in the order they are written.
pub const KEYS: [&str; 4] = ["schema_version", "name", "about", "status"];
/// The one version of the file this program reads.
pub const SCHEMA_VERSION: &str = "1";
/// The words `status` may be. The first is the default.
pub const STATUSES: [&str; 3] = ["active", "paused", "done"];
/// The longest notes.
pub const MAX_NOTES: usize = agent_files::MAX_INSTRUCTIONS;
const MAX_NAME: usize = 60;
const MAX_ABOUT: usize = 300;
/// The most goal files read from one organization.
const MAX_GOALS: usize = 200;

/// A goal as its file says it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Goal {
    /// The file's name without `.md`: lower-case letters, digits and dashes.
    pub id: String,
    pub name: String,
    pub about: String,
    /// `active`, `paused` or `done`.
    pub status: String,
    /// The file's body: what the agent of each of its tasks is told.
    pub notes: String,
}

/// The folder of an organization's goals.
pub fn goals_of(root: &Path, org: &str) -> PathBuf {
    orgs::folder_of(root, org).join("goals")
}

/// A word that can name a goal's file.
pub fn id_ok(id: &str) -> bool {
    agent_files::id_ok(id)
}

/// A file name from a goal's name: "Front-end design" is `front-end-design`.
pub fn id_from(name: &str) -> String {
    let id = agent_files::id_from(name);
    // The named agents' rule falls back on "agent" for a name with no letter or digit.
    if name.chars().any(|c| c.is_ascii_alphanumeric()) {
        id
    } else {
        "goal".into()
    }
}

impl Goal {
    /// Does the goal take new tasks?
    pub fn takes_tasks(&self) -> bool {
        self.status == STATUSES[0]
    }

    pub fn check(&self) -> Result<(), String> {
        if !id_ok(&self.id) {
            return Err(format!(
                "{:?} is not a file name of lower-case letters, digits and dashes",
                self.id
            ));
        }
        if self.name.trim().is_empty() {
            return Err("a goal needs a name".into());
        }
        agent_files::plain("name", &self.name, MAX_NAME)?;
        agent_files::plain("about", &self.about, MAX_ABOUT)?;
        if !STATUSES.contains(&self.status.as_str()) {
            return Err(format!(
                "status is {}, not {:?}",
                STATUSES.join(", "),
                self.status
            ));
        }
        if self.notes.len() > MAX_NOTES {
            return Err(format!("the notes are longer than {} KB", MAX_NOTES >> 10));
        }
        Ok(())
    }

    /// Read a goal's file. `id` is its name without `.md`.
    pub fn parse(id: &str, text: &str) -> Result<Goal, String> {
        let (head, notes) = agent_files::header(text, &KEYS, "a goal")?;
        let mut goal = Goal {
            id: id.to_string(),
            notes,
            status: STATUSES[0].into(),
            ..Goal::default()
        };
        let mut version = None;
        for (key, v) in head {
            match key {
                "schema_version" => version = Some(v),
                "name" => goal.name = v,
                "about" => goal.about = v,
                _ => goal.status = v,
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
        goal.check()?;
        Ok(goal)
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
        out.push_str(&format!("status: {}\n---\n", self.status));
        if !self.notes.is_empty() {
            out.push('\n');
            out.push_str(&self.notes);
            out.push('\n');
        }
        out
    }

    pub fn json(&self) -> Value {
        json!({"id": self.id, "name": self.name, "about": self.about, "status": self.status, "notes": self.notes})
    }

    /// A goal from what the page sends: a missing status is active, as in a file.
    pub fn from_json(id: &str, v: &Value) -> Goal {
        let text = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
        let status = text("status");
        Goal {
            id: id.to_string(),
            name: text("name"),
            about: text("about"),
            status: if status.is_empty() {
                STATUSES[0].into()
            } else {
                status
            },
            notes: v["notes"].as_str().unwrap_or("").trim().to_string(),
        }
    }
}

/// One file of the folder: the goal it holds, or why it cannot be used.
pub struct Listed {
    pub id: String,
    pub file: PathBuf,
    pub goal: Result<Goal, String>,
}

/// Every `.md` file of the folder, by name. A folder that is not there is an empty one.
pub fn list(dir: &Path) -> Vec<Listed> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = read
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "md") && p.is_file())
        .collect();
    files.sort();
    files.truncate(MAX_GOALS);
    files
        .into_iter()
        .map(|file| {
            let id = file
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let goal = if !id_ok(&id) {
                Err("its file name is not lower-case letters, digits and dashes".into())
            } else {
                match std::fs::metadata(&file) {
                    Ok(m) if m.len() > (MAX_NOTES as u64) + 4096 => {
                        Err("the file is too long to be a goal".into())
                    }
                    _ => std::fs::read_to_string(&file)
                        .map_err(|e| format!("it cannot be read: {e}"))
                        .and_then(|t| Goal::parse(&id, &t)),
                }
            };
            Listed { id, file, goal }
        })
        .collect()
}

/// One goal by its id, as its file says it now; or why it cannot be used.
pub fn load(dir: &Path, id: &str) -> Result<Goal, String> {
    if !id_ok(id) {
        return Err(format!("there is no goal {id:?}"));
    }
    list(dir)
        .into_iter()
        .find(|l| l.id == id)
        .ok_or_else(|| format!("there is no goal {id:?}"))?
        .goal
        .map_err(|why| format!("the goal {id:?} cannot be used: {why}"))
}

/// Write a goal's file, in place of any with its id. Written whole, then moved into place.
pub fn save(dir: &Path, g: &Goal) -> Result<PathBuf, String> {
    g.check()?;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let path = dir.join(format!("{}.md", g.id));
    crate::fsutil::write_atomic(
        &path,
        g.render().as_bytes(),
        crate::fsutil::WriteOpts::PLAIN,
    )
    .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Goal {
        Goal {
            id: "front-end-design".into(),
            name: "Front-end design".into(),
            about: "One design system for every page".into(),
            status: "active".into(),
            notes: "Use the shared tokens.\n\n- no colour by hand".into(),
        }
    }

    #[test]
    fn a_goal_file_reads_back_as_it_was_written() {
        let g = sample();
        let text = g.render();
        assert!(
            text.starts_with("---\nschema_version: 1\nname: Front-end design\n"),
            "{text}"
        );
        assert_eq!(Goal::parse(&g.id, &text), Ok(g.clone()));
        // With no status it is active.
        let bare = Goal::parse("x", "---\nschema_version: 1\nname: X\n---\n").unwrap();
        assert_eq!(bare.status, "active");
        assert!(bare.takes_tasks());
        let paused = Goal {
            status: "paused".into(),
            ..g
        };
        assert!(!paused.takes_tasks());
        assert_eq!(Goal::parse(&paused.id, &paused.render()), Ok(paused));
    }

    #[test]
    fn a_key_it_does_not_know_or_a_bad_value_refuses_the_file() {
        for (head, why) in [
            // Nothing of the machine, and nothing that could widen what the settings allow, has a key.
            (
                "schema_version: 1\nname: a\nrules.commands: allow\n",
                "not a key a goal has",
            ),
            ("schema_version: 1\nname: a\nprojects: /home\n", "not a key"),
            ("schema_version: 1\nname: a\nlead: boss\n", "not a key"),
            (
                "schema_version: 1\nname: a\nstatus: maybe\n",
                "status is active, paused, done",
            ),
            ("schema_version: 2\nname: a\n", "this Workroom reads 1"),
            ("name: a\n", "no schema_version"),
            ("schema_version: 1\n", "needs a name"),
            ("schema_version: 1\nname: a\nname: b\n", "twice"),
        ] {
            let said = Goal::parse("x", &format!("---\n{head}---\n")).unwrap_err();
            assert!(said.contains(why), "{head:?}: {said}");
        }
        let long = Goal {
            notes: "x".repeat(MAX_NOTES + 1),
            ..sample()
        };
        assert!(long.check().unwrap_err().contains("longer"));
        for bad in ["", "Front end", "../x", "A"] {
            let named = Goal {
                id: bad.into(),
                ..sample()
            };
            assert!(named.check().is_err(), "{bad}");
        }
    }

    #[test]
    fn ids_come_from_names() {
        assert_eq!(id_from("Front-end design"), "front-end-design");
        assert_eq!(id_from("  Ship v2!  "), "ship-v2");
        assert_eq!(id_from("—"), "goal");
    }

    #[test]
    fn each_file_of_the_folder_is_one_goal_and_a_wrong_one_says_why() {
        let root = testdir::TestDir::new("workroom-goals", "list");
        let dir = goals_of(&root, orgs::DEFAULT);
        assert_eq!(dir, root.join("goals"));
        assert_eq!(goals_of(&root, "studio"), root.join("orgs/studio/goals"));
        assert!(list(&dir).is_empty(), "no folder is no goals");
        save(&dir, &sample()).unwrap();
        std::fs::write(
            dir.join("broken.md"),
            "---\nschema_version: 1\nname: b\nlead: x\n---\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("Bad Name.md"),
            "---\nschema_version: 1\nname: b\n---\n",
        )
        .unwrap();
        std::fs::write(dir.join("notes.txt"), "not a goal").unwrap();
        let all = list(&dir);
        let seen: Vec<(&str, bool)> = all
            .iter()
            .map(|l| (l.id.as_str(), l.goal.is_ok()))
            .collect();
        assert_eq!(
            seen,
            [
                ("Bad Name", false),
                ("broken", false),
                ("front-end-design", true)
            ]
        );
        assert_eq!(load(&dir, "front-end-design"), Ok(sample()));
        assert!(load(&dir, "broken").unwrap_err().contains("cannot be used"));
        assert!(load(&dir, "nobody").unwrap_err().contains("no goal"));
        assert!(load(&dir, "../front-end-design")
            .unwrap_err()
            .contains("no goal"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
