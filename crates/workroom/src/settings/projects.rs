//! A project's own table of the file: its settings, its organization, its workflow and its intake word.

use super::*;

impl Settings {
    /// The word schedules name each project by, by the project's folder.
    pub fn project_intakes(&self) -> BTreeMap<String, String> {
        self.project_tables()
            .into_iter()
            .filter_map(|(dir, _)| {
                let word = project_table(&self.doc, &dir)?
                    .get(PROJECT_INTAKE)?
                    .as_str()
                    .filter(|w| !w.is_empty())?
                    .to_string();
                Some((dir, word))
            })
            .collect()
    }

    /// Give the project the word schedules name it by, or (none) take it away.
    pub(crate) fn put_project_intake(&mut self, dir: &str, new: Option<&str>) {
        self.put_project_word(dir, PROJECT_INTAKE, new)
    }

    /// The project folders that have settings of their own, in the file's order. A project whose table only says
    /// which organization it is in, or which workflow its tasks get, has none: its agents run with what every
    /// project's run with.
    pub fn project_dirs(&self) -> Vec<String> {
        self.project_tables()
            .into_iter()
            .filter(|(_, only_org)| !only_org)
            .map(|(dir, _)| dir)
            .collect()
    }

    /// Every project folder with a table in the file, and whether the table holds nothing but its organization
    /// and its workflow.
    fn project_tables(&self) -> Vec<(String, bool)> {
        self.doc
            .get(PROJECTS)
            .and_then(Item::as_table_like)
            .map(|t| {
                t.iter()
                    .map(|(dir, item)| {
                        let only_org = item.as_table_like().is_some_and(|p| {
                            !p.is_empty()
                                && p.iter().all(|(k, _)| {
                                    [PROJECT_ORG, PROJECT_WORKFLOW, PROJECT_INTAKE].contains(&k)
                                })
                        });
                        (dir.to_string(), only_org)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The organization of each project that is not in the built-in one, by the project's folder.
    pub fn project_orgs(&self) -> BTreeMap<String, String> {
        self.project_tables()
            .into_iter()
            .map(|(dir, _)| {
                let org = self.project_org(&dir);
                (dir, org)
            })
            .filter(|(_, org)| org != crate::orgs::DEFAULT)
            .collect()
    }

    /// A project's own value of a setting, from the file. Empty, for a setting whose empty value means the default,
    /// is no value of its own.
    pub fn project_value(&self, dir: &str, key: &str) -> Option<String> {
        let (group, name) = key.split_once('.')?;
        project_table(&self.doc, dir)?
            .get(group)?
            .as_table_like()?
            .get(name)
            .and_then(plain)
            .filter(|v| !v.is_empty() || !EMPTY_IS_DEFAULT.contains(&key))
    }

    /// The organization the project in `dir` belongs to: what its table says, else the built-in one.
    pub fn project_org(&self, dir: &str) -> String {
        project_table(&self.doc, dir)
            .and_then(|t| t.get(PROJECT_ORG))
            .and_then(Item::as_str)
            .filter(|id| !id.is_empty())
            .unwrap_or(crate::orgs::DEFAULT)
            .to_string()
    }

    /// The workflow the project in `dir` names for its new tasks, when it names one.
    pub fn project_workflow(&self, dir: &str) -> Option<String> {
        project_table(&self.doc, dir)
            .and_then(|t| t.get(PROJECT_WORKFLOW))
            .and_then(Item::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
    }

    /// The workflow each project names, by the project's folder.
    pub fn project_workflows(&self) -> BTreeMap<String, String> {
        self.project_tables()
            .into_iter()
            .filter_map(|(dir, _)| {
                let workflow = self.project_workflow(&dir)?;
                Some((dir, workflow))
            })
            .collect()
    }

    /// Name the workflow the project's new tasks get, or (none) leave it to its organization.
    pub(crate) fn put_project_workflow(&mut self, dir: &str, new: Option<&str>) {
        self.put_project_word(dir, PROJECT_WORKFLOW, new)
    }

    /// Put the project in `dir` in an organization, or (none) back in the built-in one.
    pub(crate) fn put_project_org(&mut self, dir: &str, new: Option<&str>) {
        self.put_project_word(dir, PROJECT_ORG, new)
    }

    /// One of the keys of a project's table that are a word of their own and no setting of its agents.
    fn put_project_word(&mut self, dir: &str, key: &str, new: Option<&str>) {
        let root = self.doc.as_table_mut();
        if new.is_some() && !root.contains_key(PROJECTS) {
            let mut t = Table::new();
            t.set_implicit(true);
            root.insert(PROJECTS, Item::Table(t));
        }
        let Some(projects) = root.get_mut(PROJECTS).and_then(Item::as_table_like_mut) else {
            return;
        };
        if new.is_some() && !projects.contains_key(dir) {
            projects.insert(dir, Item::Table(Table::new()));
        }
        let Some(project) = projects.get_mut(dir).and_then(Item::as_table_like_mut) else {
            return;
        };
        match new {
            Some(id) => {
                project.insert(key, value(id));
            }
            None => {
                project.remove(key);
            }
        }
        if project.is_empty() {
            projects.remove(dir);
        }
        if projects.is_empty() {
            root.remove(PROJECTS);
        }
    }

    /// The settings a project has of its own, `(key, value)` in the order of `PROJECT_KEYS`.
    pub fn project_values(&self, dir: &str) -> Vec<(&'static str, String)> {
        PROJECT_KEYS
            .iter()
            .filter_map(|k| self.project_value(dir, k).map(|v| (*k, v)))
            .collect()
    }

    /// Look a setting up by its variable's name for an agent that works on the project in `dir`: the project's own
    /// value, else what `fallback` finds (the environment, then the file, for [`Settings::var`]).
    pub fn project_var_with(
        &self,
        dir: &str,
        name: &str,
        fallback: &dyn Fn(&str) -> Option<String>,
    ) -> Option<String> {
        let own = key_of_env(name)
            .filter(|k| PROJECT_KEYS.contains(k))
            .and_then(|k| self.project_value(dir, k));
        if own.is_some() {
            return own;
        }
        // The program, its words, its sign-in and its network list are set for one kind of agent. A project that runs
        // another kind gets that kind's own, unless it sets them itself.
        if FOLLOW_THE_KIND.contains(&name) {
            let kind =
                |v: Option<String>| v.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
            let mine = kind(self.project_value(dir, "agent.kind"));
            let every = kind(fallback("WORKROOM_AGENT_KIND")).unwrap_or_else(|| "claude".into());
            if mine.is_some_and(|m| m != every) {
                return None;
            }
        }
        fallback(name)
    }

    /// [`Settings::project_var_with`], behind the environment and the file.
    pub fn project_var(&self, dir: &str, name: &str) -> Option<String> {
        self.project_var_with(dir, name, &|n| self.var(n))
    }

    /// Change a project's own value of a setting, or take it out. A project left with no settings of its own is taken
    /// out of the file.
    pub(crate) fn put_project(&mut self, dir: &str, key: &str, new: Option<&str>) {
        let Some((group, name)) = key.split_once('.') else {
            return;
        };
        let root = self.doc.as_table_mut();
        if new.is_some() && !root.contains_key(PROJECTS) {
            let mut t = Table::new();
            t.set_implicit(true);
            root.insert(PROJECTS, Item::Table(t));
        }
        let Some(projects) = root.get_mut(PROJECTS).and_then(Item::as_table_like_mut) else {
            return;
        };
        if new.is_some() && !projects.contains_key(dir) {
            projects.insert(dir, Item::Table(Table::new()));
        }
        let Some(project) = projects.get_mut(dir).and_then(Item::as_table_like_mut) else {
            return;
        };
        if new.is_some() && !project.contains_key(group) {
            // Written as `agent.egress = ...` under the project's header, as the same key reads at the top.
            let mut t = Table::new();
            t.set_dotted(true);
            project.insert(group, Item::Table(t));
        }
        if let Some(inner) = project.get_mut(group).and_then(Item::as_table_like_mut) {
            match new {
                Some(v) => {
                    inner.insert(name, value(v));
                }
                None => {
                    inner.remove(name);
                }
            }
            if inner.is_empty() {
                project.remove(group);
            }
        }
        if project.is_empty() {
            projects.remove(dir);
        }
        if projects.is_empty() {
            root.remove(PROJECTS);
        }
    }
}
