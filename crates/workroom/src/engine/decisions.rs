//! Decisions an author reports in its reply (`DECISION: {...}` lines), kept in the record with the task, and a digest
//! that a person reads instead of every step: how many decisions each area had, every one that may not be undone
//! easily, and a random few of the rest. The entries are the record's own decision entries (`ledger::decision`), so
//! `workroom record decisions` counts them with the ones a person writes.
//!
//! A person can reverse an agent's decision: that is a decision of their own, written with `reverses` naming the agent's
//! entry, so the weekly count has it. Each area of a project has a level (`agent::decisions::Level`): ask first, decide
//! and report, or decide alone. From the last weeks' counts Workroom proposes a level, more room where nothing was
//! reversed and less where much was; the level changes only when the person accepts, and each change is in the record.
//!
//! What this does not promise: that an agent reports its decisions, or that it asks first where it is told to. It is
//! asked to, in its note; a decision it does not report is not here, and the tier of one kept in an "ask" area is the
//! level's, not proof that it asked. Nothing is allowed or refused because of a decision: the digest is for reading.

use super::*;
use agent::decisions::{self, Level};
use ledger::decision::Decision as LedgerDecision;

/// The most decisions taken from one message, so a reply cannot flood the record.
const MAX_PER_MESSAGE: usize = 20;
/// The longest period a digest covers, in days, and the most decisions its sample holds.
const MAX_DAYS: i64 = 366;
const MAX_SAMPLE: i64 = 100;

impl Engine {
    /// The areas a project names for its decisions, as the person wrote them.
    pub(super) fn decision_areas(&self, project_id: i64) -> Vec<String> {
        self.row("projects", project_id)
            .map(|p| decisions::areas_of(p["decision_areas"].as_str().unwrap_or("")))
            .unwrap_or_default()
    }

    fn project_of(&self, task_id: i64) -> i64 {
        self.row("tasks", task_id)
            .map(|t| t["project_id"].as_i64().unwrap_or(0))
            .unwrap_or(0)
    }

    /// The level the person set for each area of a project that has one, with when its proposal is quiet until.
    fn decision_levels(&self, project_id: i64) -> HashMap<String, (Level, i64)> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT area, level, quiet_until FROM decision_levels WHERE project_id = ?1",
                params![project_id],
            )
        })
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| {
            Some((
                r["area"].as_str()?.to_string(),
                (
                    Level::of(r["level"].as_str()?)?,
                    r["quiet_until"].as_i64().unwrap_or(0),
                ),
            ))
        })
        .collect()
    }

    fn decision_level(&self, project_id: i64, area: &str) -> Level {
        self.decision_levels(project_id)
            .get(area)
            .map_or(Level::Report, |l| l.0)
    }

    /// What an author is told about reporting decisions, for the project of `task_id`.
    pub(super) fn decision_note(&self, task_id: i64) -> String {
        let project = self.project_of(task_id);
        let mut ask: Vec<String> = self
            .decision_levels(project)
            .into_iter()
            .filter(|(_, l)| l.0 == Level::Ask)
            .map(|(a, _)| a)
            .collect();
        ask.sort();
        decisions::instructions(&self.decision_areas(project), &ask)
    }

    /// Take the decision lines out of what an author said, and keep each: in the record as a decision entry (by the
    /// agent, with the task it was made in, at the tier of its area's level), and in the database for the digest. Each
    /// is shown in the task, except one made alone that may be undone easily. A line that cannot be read, or that the
    /// record's own check refuses, is said in the task, so the person sees it was lost.
    pub(super) fn take_decisions(&self, ctx: &TurnCtx, text: &str) {
        if ctx.role != "author" || !text.contains(decisions::MARK) {
            return;
        }
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let agent = format!("agent:{}", self.agent_id(task_id));
        let project = self.project_of(task_id);
        let lost = |why: &str| {
            self.emit(
                task_id,
                sid,
                "note",
                json!({"text": format!("A decision the agent reported could not be kept: {why}.")}),
            );
        };
        for found in decisions::in_text(text).into_iter().take(MAX_PER_MESSAGE) {
            let d = match found {
                Ok(d) => d,
                Err(why) => {
                    lost(&why);
                    continue;
                }
            };
            let level = self.decision_level(project, &d.area);
            let entry = LedgerDecision {
                area: d.area.clone(),
                options: d.options.clone(),
                choice: d.choice.clone(),
                reason: d.reason.clone(),
                tier: level.tier(),
                reversible: d.reversible,
                reverses: None,
            };
            // No reversal is named, so the record's text is not needed for the check.
            let mut detail = match ledger::decision::detail(&entry, "") {
                Ok(m) => m,
                Err(why) => {
                    lost(&why);
                    continue;
                }
            };
            detail.insert("task".into(), LValue::Int(task_id.to_string()));
            detail.insert("session".into(), LValue::Int(sid.to_string()));
            detail.insert("level".into(), LValue::Str(level.word().into()));
            let seq = match self.rec_map(
                &agent,
                ledger::decision::ACTION,
                &ledger::decision::subject(&d.area),
                detail,
            ) {
                Ok(n) => n,
                Err(e) => {
                    lost(&format!("the record could not be written ({e})"));
                    continue;
                }
            };
            let id = self.db(|c| {
                db::insert(
                    c,
                    "INSERT INTO decisions (task_id, session_id, turn_id, area, options, choice, reason, reversible, ts, \
                     entry, tier) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        task_id,
                        sid,
                        ctx.turn_id,
                        d.area,
                        json!(d.options).to_string(),
                        d.choice,
                        d.reason,
                        d.reversible,
                        now(),
                        seq as i64,
                        level.tier()
                    ],
                )
            });
            if level == Level::Alone && d.reversible {
                continue;
            }
            self.emit(
                task_id,
                sid,
                "decision",
                json!({"id": id.as_ref().ok(), "area": d.area, "options": d.options, "choice": d.choice,
                    "reason": d.reason, "reversible": d.reversible, "level": level.word()}),
            );
        }
    }

    /// Set the areas a project's decisions are sorted by. Empty: none, and an agent names its own.
    pub fn set_decision_areas(&self, project_id: i64, body: &Value) -> R<Value> {
        self.row("projects", project_id)?;
        let text = body["areas"].as_str().ok_or_else(|| {
            no(
                400,
                "send {\"areas\": \"...\"}: the areas, separated by commas",
            )
        })?;
        if text.len() > 4000 {
            return Err(no(400, "the areas are at most 4000 characters in all"));
        }
        let areas = decisions::areas_of(text).join(", ");
        self.db(|c| {
            db::exec(
                c,
                "UPDATE projects SET decision_areas = ?1 WHERE id = ?2",
                params![areas, project_id],
            )
        })?;
        self.rec(
            "person",
            "project.decision_areas",
            &format!("project/{project_id}"),
            json!({"project": project_id, "areas": areas}),
        )
        .map_err(|e| {
            no(
                500,
                format!("the change could not be written to the record: {e}"),
            )
        })?;
        self.emit(0, 0, "state", json!({"project": project_id}));
        Ok(json!({"ok": true, "areas": areas}))
    }

    /// The digest of the last `days` days, of one project or every one: the count of each area, every decision that
    /// may not be undone easily, and a random `sample` of the rest.
    pub fn decision_digest(&self, days: i64, sample: i64, project: Option<i64>) -> R<Value> {
        let days = days.clamp(1, MAX_DAYS);
        let sample = sample.clamp(0, MAX_SAMPLE);
        let since = now() - days * 86400;
        // A project of 0 is every project.
        let project = project.unwrap_or(0);
        let from = "FROM decisions d JOIN tasks t ON t.id = d.task_id \
                    LEFT JOIN decision_reversals r ON r.decision_id = d.id \
                    WHERE d.ts >= ?1 AND (?2 = 0 OR t.project_id = ?2)";
        let cols = "d.id, d.task_id, d.area, d.options, d.choice, d.reason, d.reversible, d.ts, d.entry, d.tier, \
                    t.title, t.project_id, r.choice AS reversed_choice, r.reason AS reversed_reason, r.ts AS reversed_ts";
        let (areas, one_way, picked, total) = self.db(|c| {
            Ok((
                db::rows(
                    c,
                    &format!(
                        "SELECT t.project_id, d.area, COUNT(*) AS n, \
                         SUM(1 - d.reversible) AS one_way, COUNT(r.decision_id) AS reversed {from} \
                         GROUP BY t.project_id, d.area ORDER BY n DESC, d.area"
                    ),
                    params![since, project],
                )?,
                db::rows(
                    c,
                    &format!(
                        "SELECT {cols} {from} AND d.reversible = 0 ORDER BY d.id DESC LIMIT 500"
                    ),
                    params![since, project],
                )?,
                db::rows(
                    c,
                    &format!(
                        "SELECT {cols} {from} AND d.reversible = 1 ORDER BY RANDOM() LIMIT ?3"
                    ),
                    params![since, project, sample],
                )?,
                db::one(
                    c,
                    &format!("SELECT COUNT(*) AS n {from}"),
                    params![since, project],
                )?,
            ))
        })?;
        let mut picked = picked;
        picked.sort_by_key(|d| -d["id"].as_i64().unwrap_or(0));
        // The options are kept as a JSON list; the page is given the list.
        let listed = |rows: Vec<Value>| -> Vec<Value> {
            rows.into_iter()
                .map(|mut d| {
                    d["options"] = d["options"]
                        .as_str()
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or(json!([]));
                    d
                })
                .collect()
        };
        let (one_way, picked) = (listed(one_way), listed(picked));
        // Whether each area is one its project names: an agent's own word for a project that names areas is shown so.
        let named: HashMap<i64, Vec<String>> = areas
            .iter()
            .filter_map(|a| a["project_id"].as_i64())
            .collect::<HashSet<_>>()
            .into_iter()
            .map(|p| (p, self.decision_areas(p)))
            .collect();
        let areas: Vec<Value> = areas
            .into_iter()
            .map(|mut a| {
                let names = &named[&a["project_id"].as_i64().unwrap_or(0)];
                let area = a["area"].as_str().unwrap_or("");
                a["named"] = json!(names.is_empty() || names.iter().any(|n| n == area));
                a
            })
            .collect();
        Ok(json!({
            "since": since,
            "days": days,
            "total": total.map_or(json!(0), |t| t["n"].clone()),
            "areas": areas,
            "one_way": one_way,
            "sample": picked,
            "sample_size": sample,
            "levels": self.autonomy(project)?,
        }))
    }

    /// For each area of one project or every one: its level, the agents' decisions in it over the last
    /// `PROPOSAL_DAYS`, how many a person reversed, and the level those counts propose, unless the person put the
    /// proposal off. A project's named areas are listed with no decisions yet, so a level can be set before any.
    pub fn autonomy(&self, project: i64) -> R<Vec<Value>> {
        let since = now() - decisions::PROPOSAL_DAYS * 86400;
        let counts = self.db(|c| {
            db::rows(
                c,
                "SELECT t.project_id, d.area, COUNT(*) AS n, COUNT(r.decision_id) AS reversed, \
                 SUM(1 - d.reversible) AS one_way FROM decisions d JOIN tasks t ON t.id = d.task_id \
                 LEFT JOIN decision_reversals r ON r.decision_id = d.id \
                 WHERE d.ts >= ?1 AND (?2 = 0 OR t.project_id = ?2) GROUP BY t.project_id, d.area",
                params![since, project],
            )
        })?;
        let projects: Vec<i64> = if project == 0 {
            self.db(|c| db::rows(c, "SELECT id FROM projects ORDER BY id", []))?
                .iter()
                .filter_map(|p| p["id"].as_i64())
                .collect()
        } else {
            vec![project]
        };
        let mut out = Vec::new();
        for p in projects {
            let levels = self.decision_levels(p);
            let mut areas: Vec<String> = self.decision_areas(p);
            for a in levels.keys().cloned().chain(
                counts
                    .iter()
                    .filter(|c| c["project_id"].as_i64() == Some(p))
                    .filter_map(|c| c["area"].as_str().map(str::to_string)),
            ) {
                if !areas.contains(&a) {
                    areas.push(a);
                }
            }
            for area in areas {
                let (level, quiet) = levels.get(&area).copied().unwrap_or((Level::Report, 0));
                let c = counts
                    .iter()
                    .find(|c| c["project_id"].as_i64() == Some(p) && c["area"] == area.as_str());
                let n = |k: &str| c.and_then(|c| c[k].as_i64()).unwrap_or(0);
                let (decided, reversed, one_way) = (n("n"), n("reversed"), n("one_way"));
                let proposal = decisions::propose(level, decided, reversed, one_way)
                    .filter(|_| quiet <= now())
                    .map(|(to, why)| json!({"level": to.word(), "why": why}));
                out.push(json!({"project_id": p, "area": area, "level": level.word(), "decided": decided,
                    "reversed": reversed, "one_way": one_way, "proposal": proposal, "quiet_until": quiet}));
            }
        }
        Ok(out)
    }

    /// A person reverses an agent's decision: a decision of their own in the same area, naming the agent's entry in
    /// `reverses`, with the choice they make instead (one of the options, or a new one) and why.
    pub fn reverse_decision(&self, id: i64, body: &Value) -> R<Value> {
        let words = |key: &str, max: usize| -> R<String> {
            let s = body[key]
                .as_str()
                .unwrap_or("")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if s.is_empty() {
                return Err(no(400, format!("send \"{key}\", in words")));
            }
            if s.chars().count() > max {
                return Err(no(400, format!("\"{key}\" is at most {max} characters")));
            }
            Ok(s)
        };
        let (choice, reason) = (words("choice", 500)?, words("reason", 1000)?);
        let d = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT d.*, t.project_id FROM decisions d JOIN tasks t ON t.id = d.task_id WHERE d.id = ?1",
                    params![id],
                )
            })?
            .ok_or_else(|| no(404, "no such decision"))?;
        let entry = d["entry"].as_i64().unwrap_or(0);
        if entry <= 0 {
            return Err(no(409, "this decision was kept before decisions could be reversed: its entry in the record is not known"));
        }
        if d["choice"].as_str() == Some(choice.as_str()) {
            return Err(no(
                400,
                "that is the agent's own choice: name what you choose instead",
            ));
        }
        let task_id = d["task_id"].as_i64().unwrap_or(0);
        let area = d["area"].as_str().unwrap_or("").to_string();
        let mut options: Vec<String> = d["options"]
            .as_str()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        if !options.contains(&choice) {
            options.push(choice.clone());
        }
        // Taken first, so a second reversal of the same decision is refused before anything is written.
        let taken = self.db(|c| {
            db::exec(
                c,
                "INSERT OR IGNORE INTO decision_reversals (decision_id, choice, reason, entry, ts) VALUES (?1, ?2, ?3, 0, ?4)",
                params![id, choice, reason, now()],
            )
        })?;
        if taken == 0 {
            return Err(no(409, "this decision was already reversed"));
        }
        let undo = || {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "DELETE FROM decision_reversals WHERE decision_id = ?1",
                    params![id],
                )
            });
        };
        let path = self.home.join("record").join("ledger.ndjson");
        let text = {
            let _lock = ledger::record::read_lock(&path);
            std::fs::read_to_string(&path).unwrap_or_default()
        };
        let mine = LedgerDecision {
            area: area.clone(),
            options,
            choice: choice.clone(),
            reason: reason.clone(),
            tier: 1,
            reversible: d["reversible"].as_i64() == Some(1),
            reverses: Some(entry as u64),
        };
        let mut detail = match ledger::decision::detail(&mine, &text) {
            Ok(m) => m,
            Err(e) => {
                undo();
                return Err(no(409, e));
            }
        };
        detail.insert("task".into(), LValue::Int(task_id.to_string()));
        let seq = match self.rec_map(
            "person",
            ledger::decision::ACTION,
            &ledger::decision::subject(&area),
            detail,
        ) {
            Ok(n) => n,
            Err(e) => {
                undo();
                return Err(no(
                    500,
                    format!("the reversal could not be written to the record: {e}"),
                ));
            }
        };
        self.db(|c| {
            db::exec(
                c,
                "UPDATE decision_reversals SET entry = ?1 WHERE decision_id = ?2",
                params![seq as i64, id],
            )
        })?;
        self.emit(
            task_id,
            0,
            "decision_reversed",
            json!({"id": id, "area": area, "was": d["choice"], "choice": choice, "reason": reason, "entry": seq}),
        );
        Ok(json!({"ok": true, "entry": seq, "task_id": task_id}))
    }

    fn level_row(&self, project_id: i64, body: &Value) -> R<(String, Level)> {
        self.row("projects", project_id)?;
        let area = decisions::area_word(body["area"].as_str().unwrap_or(""));
        if area.is_empty() || area.chars().count() > 60 {
            return Err(no(
                400,
                "send \"area\": one area, in words, at most 60 characters",
            ));
        }
        Ok((area.clone(), self.decision_level(project_id, &area)))
    }

    /// The person sets how much agents decide alone in one area of a project: ask, report or alone. `because` says
    /// why, such as the proposal they accepted; it goes in the record with the change.
    pub fn set_decision_level(&self, project_id: i64, body: &Value) -> R<Value> {
        let (area, from) = self.level_row(project_id, body)?;
        let to = body["level"]
            .as_str()
            .and_then(Level::of)
            .ok_or_else(|| no(400, "send \"level\": ask, report or alone"))?;
        let because: String = body["because"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(300)
            .collect();
        self.db(|c| {
            db::exec(
                c,
                "INSERT INTO decision_levels (project_id, area, level, quiet_until) VALUES (?1, ?2, ?3, 0) \
                 ON CONFLICT (project_id, area) DO UPDATE SET level = ?3, quiet_until = 0",
                params![project_id, area, to.word()],
            )
        })?;
        self.rec(
            "person",
            "project.decision_level",
            &format!("project/{project_id}"),
            json!({"project": project_id, "area": area, "from": from.word(), "to": to.word(), "because": because}),
        )
        .map_err(|e| no(500, format!("the change could not be written to the record: {e}")))?;
        self.emit(0, 0, "state", json!({"project": project_id}));
        Ok(json!({"ok": true, "area": area, "level": to.word()}))
    }

    /// The person puts off the proposal for one area: it is not shown again for `PROPOSAL_DAYS`.
    pub fn quiet_decision_proposal(&self, project_id: i64, body: &Value) -> R<Value> {
        let (area, level) = self.level_row(project_id, body)?;
        let until = now() + decisions::PROPOSAL_DAYS * 86400;
        self.db(|c| {
            db::exec(
                c,
                "INSERT INTO decision_levels (project_id, area, level, quiet_until) VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT (project_id, area) DO UPDATE SET quiet_until = ?4",
                params![project_id, area, level.word(), until],
            )
        })?;
        self.rec(
            "person",
            "project.decision_proposal_put_off",
            &format!("project/{project_id}"),
            json!({"project": project_id, "area": area, "until": until}),
        )
        .map_err(|e| {
            no(
                500,
                format!("the change could not be written to the record: {e}"),
            )
        })?;
        Ok(json!({"ok": true, "area": area, "quiet_until": until}))
    }
}
