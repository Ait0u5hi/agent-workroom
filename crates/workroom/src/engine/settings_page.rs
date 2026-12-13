//! The Settings panel: the settings file, shown and changed from the page.
//!
//! A change is checked as `workroom config set` checks it, written to the file, and written to the record. It is used
//! from the next start: the running program keeps the settings it started with, so an agent at work is not changed
//! under it, and a change that widens what an agent can reach meets "Before you start" again at that start.
//!
//! A project's own settings are shown and changed the same way, beside the project. They are in the same file.

use std::sync::Mutex;

use serde_json::{json, Value};

use super::{no, Engine, R};
use crate::settings::{self, Settings, CHOICES, KEYS, PROJECT_KEYS, WIDENING};

/// Settings the page does not change. The data folder holds the tasks and the record this page shows: changed from
/// here, the page would come back empty after a restart. Who may reach the page is decided at the machine, not from
/// a browser.
const TERMINAL_ONLY: [&str; 2] = ["home", "host"];

/// The longest value taken from the page.
const MAX_VALUE: usize = 4096;

/// One change at a time: two saves at once would each write the file as they read it, and one would be lost.
static SAVING: Mutex<()> = Mutex::new(());

fn unusable(why: String) -> super::Refusal {
    no(
        409,
        format!("the settings file cannot be used: {why}. Fix it in a text editor or with `workroom config`."),
    )
}

impl Engine {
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
        Ok(crate::doctor::as_json(&checks))
    }

    pub fn settings_view(&self) -> R<Value> {
        let s = Settings::load().map_err(unusable)?;
        let now = s.resolve(&self.cfg.flags);
        let rows: Vec<Value> = KEYS
            .iter()
            .zip(&now)
            .map(|((key, var, what), r)| {
                let started = self.cfg.settings_at_start.iter().find(|x| x.key == *key);
                json!({
                    "key": key,
                    "what": what,
                    "variable": var,
                    "value": r.value,
                    "by": r.by,
                    "file_value": s.file_value(key),
                    "widening": WIDENING.contains(key),
                    "page_can_change": !TERMINAL_ONLY.contains(key),
                    "restart": started.is_some_and(|x| x.value != r.value),
                    "choices": CHOICES.iter().find(|(k, _)| k == key).map(|(_, c)| c.to_vec()),
                })
            })
            .collect();
        Ok(json!({
            "file": s.path.as_ref().map(|p| p.display().to_string()),
            "restart": rows.iter().any(|r| r["restart"] == true),
            "settings": rows,
        }))
    }

    /// Set a setting in the file, or take it out of the file (`value` none). Refused before anything is written when
    /// the value would stop the next start, as `workroom config set` refuses it.
    pub fn change_setting(&self, key: &str, value: Option<&str>) -> R<Value> {
        if !KEYS.iter().any(|(k, _, _)| *k == key) {
            return Err(no(400, format!("there is no setting {key}")));
        }
        if TERMINAL_ONLY.contains(&key) {
            return Err(no(
                403,
                format!(
                    "{key} is not changed from the page, which shows what is in it. In a terminal: \
                     workroom config set {key} VALUE, then start Workroom again."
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
        let _one = SAVING.lock().unwrap_or_else(|e| e.into_inner());
        let before = Settings::load().map_err(unusable)?;
        if before.file_value(key).as_deref() == value {
            return self.settings_view();
        }
        let mut after = before.clone();
        after.put(key, value);
        settings::check_all(&after, Some(key))
            .map_err(|why| no(400, format!("not saved: {why}")))?;
        let file = after
            .save()
            .map_err(|why| no(500, format!("not saved: {why}")))?;
        // A change that is not in the record is taken back.
        if let Err(e) = self.rec(
            "person",
            if value.is_some() {
                "settings.set"
            } else {
                "settings.unset"
            },
            "settings",
            json!({"key": key, "value": value, "file": file.display().to_string(), "via": "page"}),
        ) {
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
        if row["restart"] == true {
            said.push("It is used from the next start of Workroom.".into());
            if WIDENING.contains(&key) {
                said.push("It changes what an agent can reach or run, so \"Before you start\" will ask again then.".into());
            }
        }
        view["said"] = json!(said.join(" "));
        Ok(view)
    }

    /// A project's own settings: for each one a project can have, the project's value (if it has one), the value
    /// every project has, and whether a restart would change what its agents run with.
    pub fn project_settings_view(&self, project_id: i64) -> R<Value> {
        let project = self.row("projects", project_id)?;
        let dir = project["path"].as_str().unwrap_or("").to_string();
        let s = Settings::load().map_err(unusable)?;
        let every = s.resolve(&self.cfg.flags);
        let started = self.cfg.project_settings_at_start.get(&dir);
        let rows: Vec<Value> = PROJECT_KEYS
            .iter()
            .map(|key| {
                let (_, _, what) = KEYS.iter().find(|(k, _, _)| k == key).copied().unwrap_or_default();
                let own = s.project_value(&dir, key);
                let at_start = started.and_then(|v| v.iter().find(|(k, _)| k == key)).map(|(_, v)| v.clone());
                json!({
                    "key": key,
                    "what": what,
                    "value": own,
                    "every_project": every.iter().find(|r| r.key == *key).and_then(|r| r.value.clone()),
                    "restart": at_start != own,
                    "choices": CHOICES.iter().find(|(k, _)| k == key).map(|(_, c)| c.to_vec()),
                })
            })
            .collect();
        Ok(json!({
            "project": project_id,
            "path": dir,
            "allowed": self.project_allowed(project_id)?,
            "decision_areas": self.row("projects", project_id)?["decision_areas"],
            "file": s.path.as_ref().map(|p| p.display().to_string()),
            "restart": rows.iter().any(|r| r["restart"] == true),
            "settings": rows,
        }))
    }

    /// Give a project its own value of a setting, or take it out so the project has the one every project has.
    /// Checked as the next start would check it, written to the file and to the record.
    pub fn change_project_setting(
        &self,
        project_id: i64,
        key: &str,
        value: Option<&str>,
    ) -> R<Value> {
        let project = self.row("projects", project_id)?;
        let dir = project["path"].as_str().unwrap_or("").to_string();
        // An empty rule is no rule of its own: the project has the one every project has.
        let value = value.filter(|v| !v.is_empty() || !key.starts_with("rules."));
        if !PROJECT_KEYS.contains(&key) {
            return Err(no(
                400,
                format!(
                    "{key} is not a setting a project can have of its own ({})",
                    PROJECT_KEYS.join(", ")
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
        let _one = SAVING.lock().unwrap_or_else(|e| e.into_inner());
        let before = Settings::load().map_err(unusable)?;
        if before.project_value(&dir, key).as_deref() == value {
            return self.project_settings_view(project_id);
        }
        let mut after = before.clone();
        after.put_project(&dir, key, value);
        settings::check_all(&after, None).map_err(|why| no(400, format!("not saved: {why}")))?;
        let file = after
            .save()
            .map_err(|why| no(500, format!("not saved: {why}")))?;
        if let Err(e) = self.rec(
            "person",
            if value.is_some() { "settings.project.set" } else { "settings.project.unset" },
            &format!("project/{project_id}"),
            json!({"project": dir, "key": key, "value": value, "file": file.display().to_string(), "via": "page"}),
        ) {
            let undone = before.save().is_ok();
            return Err(no(
                500,
                format!(
                    "the change could not be written to the record ({e}), so it {}",
                    if undone { "was taken back" } else { "is in the file but NOT in the record" }
                ),
            ));
        }
        let mut view = self.project_settings_view(project_id)?;
        let mut said = vec![match value {
            Some(_) => format!("{key} of this project saved to {}.", file.display()),
            None => format!(
                "{key} of this project taken out of {}: it has the one every project has.",
                file.display()
            ),
        }];
        if view["restart"] == true {
            said.push(
                "It is used from the next start of Workroom. It changes what an agent can reach or run, so \"Before you \
                 start\" will ask again then."
                    .into(),
            );
        }
        view["said"] = json!(said.join(" "));
        Ok(view)
    }
}
