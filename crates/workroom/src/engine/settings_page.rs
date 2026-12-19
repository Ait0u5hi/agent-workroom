//! The Settings panel: the settings file, shown and changed from the page.
//!
//! A change is checked as `workroom config set` checks it, written to the file, and written to the record. It is used
//! without a restart: the engine reads the file again when it changes (`Engine::agents`). A turn that runs keeps what
//! it started with, but for a rule made stricter, which holds from the agent's next request; the next turn runs with
//! the change. A change that lets agents do more than "Before you start" said when it was accepted meets that screen
//! again before the next agent starts. Only where the page itself is served from waits for a restart (`Setting::at_start`).
//!
//! A project's own settings are shown and changed the same way, beside the project. They are in the same file.

use std::sync::{Arc, Mutex};

use agent::kinds::AgentKind;
use serde_json::{json, Value};

use super::{lock, no, Engine, R};
use crate::settings::{self, Setting, Settings, PROJECT_KEYS, SECTIONS, SETTINGS};

/// Is the setting one the page does not change ([`Setting::terminal_only`])? The data folder holds the tasks and the
/// record this page shows: changed from here, the page would come back empty after a restart. Who may reach the page
/// is decided at the machine, not from a browser.
fn terminal_only(key: &str) -> bool {
    settings::setting(key).is_some_and(|s| s.terminal_only)
}

/// Is the setting used only when Workroom starts ([`Setting::at_start`]): the data folder it opens and the address and
/// port it listens on? Every other setting is used from the next turn of an agent.
fn at_start(key: &str) -> bool {
    settings::setting(key).is_some_and(|s| s.at_start)
}

/// A setting's words on the page, as the table has them: its section, label and help, the value it has when nothing
/// sets it (where that is one value), the words it offers and each one's label and help.
fn page_words(s: &Setting) -> Value {
    let labels: serde_json::Map<String, Value> = s
        .choice_labels()
        .into_iter()
        .map(|(word, label, help)| (word.to_string(), json!([label, help])))
        .collect();
    json!({
        "section": s.section,
        "label": s.label,
        "help": s.help,
        "default": s.default,
        "choices": s.choices(),
        "choice_labels": labels,
        "used": used_short(s.key),
    })
}

/// A row of the page's settings: what `fields` say, with the setting's words on the page.
fn row_of(s: &Setting, fields: Value) -> Value {
    let mut row = page_words(s);
    if let (Some(row), Value::Object(fields)) = (row.as_object_mut(), fields) {
        row.extend(fields);
    }
    row
}

/// When a saved setting is used: in full, and in the few words the page puts after "Saved" (empty for a setting used
/// from the next start, where the page says that itself). One table, so a new kind of setting is said in both.
fn used_when(key: &str) -> (&'static str, &'static str) {
    match key {
        _ if at_start(key) => ("It is used from the next start of Workroom.", ""),
        _ if key.starts_with("rules.") => (
            "Agents use it now: a stricter rule from their next request, even in a turn that runs; a looser one from their next turn.",
            "stricter now, looser next turn",
        ),
        settings::INTAKE_SCHEDULES => (
            "It is used from the next time a schedule is due.",
            "used from the next time a schedule is due",
        ),
        settings::INTAKE_HOOKS_START => (
            "It is used for the next item a webhook makes.",
            "used for the next item a webhook makes",
        ),
        settings::BACKUP_KEEP => (
            "It is used at the next daily backup.",
            "used at the next daily backup",
        ),
        settings::BASE_CHECK_REMOTE => (
            "It is used when the next task starts, and at the next Update from the base.",
            "used when the next task starts",
        ),
        _ => (
            "Agents use it from their next turn. A turn that runs now keeps what it started with.",
            "used from the next turn",
        ),
    }
}

fn used_from(key: &str) -> &'static str {
    used_when(key).0
}

fn used_short(key: &str) -> &'static str {
    used_when(key).1
}

/// What `agent.kinds` can name, for the page's switches: each program that runs with its own default login, then each
/// account of the file, with its program and whether that is found on this machine (on PATH, or by its own path).
/// Looked up, not run: nothing is started to say it.
fn agent_choices(s: &Settings, data: &std::path::Path) -> Value {
    let found = |program: &str| agent::entry::find_program(program);
    let mut out: Vec<Value> = AgentKind::ALL
        .into_iter()
        .filter(|k| AgentKind::of_default_login(k.word()).is_some() && k.program().is_some())
        .map(|k| {
            let program = k.program().unwrap_or_default();
            let at = found(program);
            json!({"word": k.word(), "name": k.name(), "kind": k.word(), "account": false,
                   "program": at.as_ref().map_or(program.to_string(), |p| p.display().to_string()),
                   "found": at.is_some()})
        })
        .collect();
    let accounts = settings::accounts_of(s, crate::paths::user_home().as_deref(), data, &[])
        .unwrap_or_default();
    for a in accounts {
        let program = a
            .program
            .clone()
            .or_else(|| a.kind.program().map(str::to_string))
            .unwrap_or_default();
        let at = found(&program);
        out.push(
            json!({"word": a.id, "name": a.name(), "kind": a.kind.word(), "account": true,
                        "program": at.as_ref().map_or(program.clone(), |p| p.display().to_string()),
                        "found": at.is_some()}),
        );
    }
    Value::Array(out)
}

/// The longest value taken from the page.
const MAX_VALUE: usize = 4096;

/// One change at a time: two saves at once would each write the file as they read it, and one would be lost.
pub(super) static SAVING_SETTINGS: Mutex<()> = Mutex::new(());

/// A change of the settings file from the page, as the record has it: the key checked alone (`check_all`'s), and the
/// entry's action, subject and detail. The detail gets the file and `"via": "page"`.
pub(super) struct SettingsChange<'a> {
    pub check_key: Option<&'a str>,
    pub action: &'a str,
    pub subject: &'a str,
    pub detail: Value,
}

pub(super) fn unusable(why: String) -> super::Refusal {
    no(
        409,
        format!("the settings file cannot be used: {why}. Fix it in a text editor or with `workroom config`."),
    )
}

impl Engine {
    /// Write the settings file as `after` says, when the program would start with it, and write the change to the
    /// record as the person's. A change the record could not take is taken back: `before` is written again.
    pub(super) fn save_settings(
        &self,
        before: &Settings,
        after: &Settings,
        change: SettingsChange,
    ) -> R<std::path::PathBuf> {
        self.save_settings_with(before, after, change, |_| Ok(()))
    }

    /// As `save_settings`, with a step of the caller's own between the check and the file: one that fails leaves
    /// the file as it was. It may add to the record entry's detail.
    pub(super) fn save_settings_with(
        &self,
        before: &Settings,
        after: &Settings,
        change: SettingsChange,
        before_write: impl FnOnce(&mut Value) -> R<()>,
    ) -> R<std::path::PathBuf> {
        let SettingsChange {
            check_key,
            action,
            subject,
            mut detail,
        } = change;
        settings::check_all(after, check_key)
            .map_err(|why| no(400, format!("not saved: {why}")))?;
        before_write(&mut detail)?;
        let file = after
            .save()
            .map_err(|why| no(500, format!("not saved: {why}")))?;
        detail["file"] = json!(file.display().to_string());
        detail["via"] = json!("page");
        // A change that is not in the record is taken back.
        if let Err(e) = self.rec("person", action, subject, detail) {
            let undone = before.save().is_ok();
            return Err(no(
                500,
                format!(
                    "the change could not be written to the record ({e}), so it {}",
                    if undone {
                        "was taken back"
                    } else {
                        "is in the file but NOT in the record"
                    }
                ),
            ));
        }
        Ok(file)
    }

    /// Every setting: its value now and what decided it, what the file says, whether the page may change it, and
    /// whether a restart would change what this program runs with.
    /// The machine's checks, as `workroom doctor --json` gives them, for the page's setup. The port is left out: this
    /// program is the one listening on it. Reads only; changes nothing.
    pub fn doctor_view(&self) -> R<Value> {
        let s = Settings::load().map_err(unusable)?;
        let mut checks =
            crate::doctor::machine(&self.cfg.fence_bin, &crate::doctor::Places::system());
        checks.extend(
            crate::doctor::configured(&s, Some(&self.home), None)
                .into_iter()
                .filter(|c| c.name != "port"),
        );
        Ok(crate::checks::list_json(&checks))
    }

    pub fn settings_view(&self) -> R<Value> {
        let s = Settings::load().map_err(unusable)?;
        let now = s.resolve(&self.cfg.flags);
        let rows: Vec<Value> = SETTINGS
            .iter()
            .zip(&now)
            .map(|(one, r)| {
                let key = one.key;
                let started = self.cfg.settings_at_start.iter().find(|x| x.key == key);
                row_of(
                    one,
                    json!({
                        "key": key,
                        "what": one.what,
                        "variable": one.var,
                        "value": r.value,
                        "by": r.by,
                        "file_value": s.file_value(key),
                        // As the file writes it, for a page that shows the file's lines.
                        "file_text": s.file_text(key),
                        "widening": one.widening,
                        "page_can_change": !one.terminal_only,
                        "restart": one.at_start && started.is_some_and(|x| x.value != r.value),
                        "at_start": one.at_start,
                    }),
                )
            })
            .collect();
        Ok(json!({
            "file": s.path.as_ref().map(|p| p.display().to_string()),
            "agent_choices": agent_choices(&s, &self.home),
            "sections": SECTIONS,
            "home": self.home.display().to_string(),
            "restart": rows.iter().any(|r| r["restart"] == true),
            "problem": self.agents_problem(),
            "consent_needed": self.require_consent().is_err(),
            "settings": rows,
        }))
    }

    /// Set a setting in the file, or take it out of the file (`value` none). Refused before anything is written when
    /// the value would stop the next start, as `workroom config set` refuses it.
    pub fn change_setting(self: &Arc<Self>, key: &str, value: Option<&str>) -> R<Value> {
        let value = value.map(str::to_string);
        self.change_setting_from(key, |_| Ok(Some(value)))
            .map(|v| v.unwrap_or_default())
    }

    /// The same, with the new value worked out from the file as it is under the lock that keeps two saves apart:
    /// `value_of` gives `Some(new value)` (`Some(None)` takes the key out of the file), or `None` to change nothing,
    /// which comes back as `None`. Two quick changes that each start from what the file holds (a list one name is
    /// added to, say) so both count, the second on top of the first.
    pub(super) fn change_setting_from(
        self: &Arc<Self>,
        key: &str,
        value_of: impl FnOnce(&Settings) -> R<Option<Option<String>>>,
    ) -> R<Option<Value>> {
        if settings::setting(key).is_none() {
            return Err(no(400, format!("there is no setting {key}")));
        }
        if terminal_only(key) {
            return Err(no(
                403,
                format!(
                    "{key} is not changed from the page, which shows what is in it. In a terminal: \
                     workroom config set {key} VALUE, then start Workroom again."
                ),
            ));
        }
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let Some(value) = value_of(&before)? else {
            return Ok(None);
        };
        let value = value.as_deref();
        if let Some(v) = value {
            if v.len() > MAX_VALUE || v.chars().any(char::is_control) {
                return Err(no(
                    400,
                    format!("a setting is one line of at most {MAX_VALUE} bytes"),
                ));
            }
        }
        if before.file_value(key).as_deref() == value {
            return self.settings_view().map(Some);
        }
        let mut after = before.clone();
        after.put(key, value);
        let file = self.save_settings(
            &before,
            &after,
            SettingsChange {
                check_key: Some(key),
                action: if value.is_some() {
                    "settings.set"
                } else {
                    "settings.unset"
                },
                subject: "settings",
                detail: json!({"key": key, "value": value}),
            },
        )?;
        // Another agent program asked of what it offers (models, modes), as at a start.
        self.probe_agents();
        let mut view = self.settings_view()?;
        let row = view["settings"]
            .as_array()
            .and_then(|rows| rows.iter().find(|r| r["key"] == key))
            .cloned()
            .unwrap_or_default();
        let mut said = vec![match value {
            Some(_) => format!("{key} saved to {}.", file.display()),
            None => format!("{key} taken out of {}.", file.display()),
        }];
        match row["by"].as_str() {
            Some("environment") => said.push(format!(
                "{} is set where Workroom started, and it wins over the file.",
                row["variable"].as_str().unwrap_or("")
            )),
            Some("flag") => said.push(format!(
                "--{key} was given when Workroom started, and it wins over the file."
            )),
            _ => {}
        }
        if row["by"].as_str() == Some("file") || row["by"].as_str() == Some("default") {
            said.push(used_from(key).into());
        }
        if key == settings::FALLBACK && after.fallback_alone() {
            said.push(
                "One account alone moves nothing yet: name a second for an item to go on with."
                    .into(),
            );
        }
        if !at_start(key) && view["consent_needed"] == true {
            said.push("Agents may now do more than \"Before you start\" said when you accepted it, so it asks you again before the next agent starts.".into());
        }
        view["said"] = json!(said.join(" "));
        Ok(Some(view))
    }

    /// A project's own settings: for each one a project can have, the project's value (if it has one) and the value
    /// every project has. All of them are used from the next turn, as every project's are.
    pub fn project_settings_view(&self, project_id: i64) -> R<Value> {
        let project = self.row("projects", project_id)?;
        let dir = project["path"].as_str().unwrap_or("").to_string();
        let s = Settings::load().map_err(unusable)?;
        let every = s.resolve(&self.cfg.flags);
        let rows: Vec<Value> = PROJECT_KEYS
            .iter()
            .filter_map(|key| settings::setting(key))
            .map(|one| {
                let key = one.key;
                let own = s.project_value(&dir, key);
                row_of(
                    one,
                    json!({
                        "key": key,
                        "what": one.what,
                        "value": own,
                        "every_project": every.iter().find(|r| r.key == key).and_then(|r| r.value.clone()),
                    }),
                )
            })
            .collect();
        let (workflow, workflow_now) = self.project_workflow_view(&project);
        Ok(json!({
            "project": project_id,
            "org": self.org_of_project(&project),
            // The workflow the project names for its new tasks (none: its organization's default), and the one
            // they get as the files are now.
            "workflow": workflow,
            "workflow_now": workflow_now,
            // The word a workflow's schedule names this project by, if it has one.
            "intake": s.project_intakes().remove(&dir),
            "path": dir,
            "allowed": self.project_allowed(project_id)?,
            "file": s.path.as_ref().map(|p| p.display().to_string()),
            "worktrees": self.home.join("worktrees").display().to_string(),
            "sections": SECTIONS,
            "problem": self.agents_problem(),
            "consent_needed": self.require_consent().is_err(),
            "settings": rows,
        }))
    }

    /// Give a project its own value of a setting, or take it out so the project has the one every project has.
    /// Checked as the next start would check it, written to the file and to the record.
    ///
    /// Three more keys of the project's table are changed here too, each with its own checks and its own entry in
    /// the record: `org`, the organization it is in (`project.org`), `workflow`, the one its new tasks get
    /// (`project.workflow`), and `intake`, the word schedules name it by (`project.intake`). They are not
    /// `PROJECT_KEYS`: none changes what an agent can reach or do.
    pub fn change_project_setting(
        self: &Arc<Self>,
        project_id: i64,
        key: &str,
        value: Option<&str>,
    ) -> R<Value> {
        match key {
            settings::PROJECT_ORG => return self.set_project_org(project_id, value.unwrap_or("")),
            settings::PROJECT_WORKFLOW => {
                return self.set_project_workflow(project_id, value.unwrap_or(""))
            }
            settings::PROJECT_INTAKE => return self.set_project_intake(project_id, value),
            _ => {}
        }
        let project = self.row("projects", project_id)?;
        let dir = project["path"].as_str().unwrap_or("").to_string();
        // An empty rule is no rule of its own: the project has the one every project has.
        let value = value.filter(|v| !v.is_empty() || !key.starts_with("rules."));
        if !PROJECT_KEYS.contains(&key) {
            return Err(no(
                400,
                format!(
                    "{key} is not a setting a project can have of its own ({}, {}, {}, {})",
                    PROJECT_KEYS.join(", "),
                    settings::PROJECT_ORG,
                    settings::PROJECT_WORKFLOW,
                    settings::PROJECT_INTAKE,
                ),
            ));
        }
        if let Some(v) = value {
            if v.len() > MAX_VALUE || v.chars().any(char::is_control) {
                return Err(no(
                    400,
                    format!("a setting is one line of at most {MAX_VALUE} bytes"),
                ));
            }
        }
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        if before.project_value(&dir, key).as_deref() == value {
            return self.project_settings_view(project_id);
        }
        let mut after = before.clone();
        after.put_project(&dir, key, value);
        let file = self.save_settings(
            &before,
            &after,
            SettingsChange {
                check_key: None,
                action: if value.is_some() {
                    "settings.project.set"
                } else {
                    "settings.project.unset"
                },
                subject: &format!("project/{project_id}"),
                detail: json!({"project": dir, "key": key, "value": value}),
            },
        )?;
        self.probe_agents();
        let mut view = self.project_settings_view(project_id)?;
        let mut said = vec![match value {
            Some(_) => format!("{key} of this project saved to {}.", file.display()),
            None => format!(
                "{key} of this project taken out of {}: it has the one every project has.",
                file.display()
            ),
        }];
        said.push(used_from(key).into());
        if view["consent_needed"] == true {
            said.push("Agents may now do more than \"Before you start\" said when you accepted it, so it asks you again before the next agent starts.".into());
        }
        view["said"] = json!(said.join(" "));
        Ok(view)
    }

    /// Give a project the word a workflow's schedule names it by (`intake = "WORD"` in its table), or (none) take
    /// it away, as `workroom config project DIR set intake WORD` does.
    fn set_project_intake(self: &Arc<Self>, project_id: i64, word: Option<&str>) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if project["kind"] == super::chats::CHATS {
            return Err(no(400, "quick chats are not made by a schedule"));
        }
        let dir = project["path"].as_str().unwrap_or("").to_string();
        let new = word.map(str::trim).filter(|w| !w.is_empty());
        if let Some(w) = new.filter(|w| !crate::workflows::word_ok(w)) {
            return Err(no(
                400,
                format!("{w:?} is not a word: a lower-case letter, then lower-case letters, digits and dashes"),
            ));
        }
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let was = before.project_intakes().remove(&dir);
        if was.as_deref() == new {
            return self.project_settings_view(project_id);
        }
        let mut after = before.clone();
        after.put_project_intake(&dir, new);
        self.save_settings(
            &before,
            &after,
            SettingsChange {
                check_key: None,
                action: "project.intake",
                subject: &format!("project/{project_id}"),
                detail: json!({"project": dir, "intake": new, "was": was}),
            },
        )?;
        let mut view = self.project_settings_view(project_id)?;
        view["said"] = json!(match new {
            Some(w) => format!("A schedule of this project's organization that says `project: {w}` makes its items in this project. Schedules fire only while intake.schedules is on."),
            None => "No schedule names this project now.".to_string(),
        });
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_that_is_not_about_turns_does_not_say_next_turn() {
        for key in [
            settings::INTAKE_SCHEDULES,
            settings::INTAKE_HOOKS_START,
            settings::BACKUP_KEEP,
            settings::BASE_CHECK_REMOTE,
        ] {
            assert!(
                !used_from(key).contains("turn") && !used_short(key).contains("turn"),
                "{key}"
            );
        }
        assert_eq!(
            used_short(settings::INTAKE_SCHEDULES),
            "used from the next time a schedule is due"
        );
        assert_eq!(
            used_short(settings::QUIET_MINUTES),
            "used from the next turn"
        );
        assert_eq!(used_short("rules.edits"), "stricter now, looser next turn");
        assert_eq!(used_short("port"), "");
        // The page's row carries the short words.
        let row = page_words(settings::setting(settings::INTAKE_SCHEDULES).unwrap());
        assert_eq!(row["used"], "used from the next time a schedule is due");
    }
}
