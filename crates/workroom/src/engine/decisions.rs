//! Decisions an author reports in its reply (`DECISION: {...}` lines), kept in the record with the task, and a digest
//! that a person reads instead of every step: how many decisions each area had, every one that may not be undone
//! easily, and a random few of the rest. The entries are the record's own decision entries (`ledger::decision`), so
//! `workroom record decisions` counts them with the ones a person writes.
//!
//! What this does not promise: that an agent reports its decisions. It is asked to, in its note; a decision it does not
//! report is not here. Nothing is allowed or refused because of a decision: the digest is for reading.

use super::*;
use agent::decisions;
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

    /// What an author is told about reporting decisions, for the project of `task_id`.
    pub(super) fn decision_note(&self, task_id: i64) -> String {
        let project = self
            .row("tasks", task_id)
            .map(|t| t["project_id"].as_i64().unwrap_or(0))
            .unwrap_or(0);
        decisions::instructions(&self.decision_areas(project))
    }

    /// Take the decision lines out of what an author said, and keep each: in the record as a decision entry (tier 2,
    /// made and reported, by the agent, with the task it was made in), and in the database for the digest. A line
    /// that cannot be read, or that the record's own check refuses, is said in the task, so the person sees it was lost.
    pub(super) fn take_decisions(&self, ctx: &TurnCtx, text: &str) {
        if ctx.role != "author" || !text.contains(decisions::MARK) {
            return;
        }
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let agent = format!("agent:{}", self.agent_id(task_id));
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
            let entry = LedgerDecision {
                area: d.area.clone(),
                options: d.options.clone(),
                choice: d.choice.clone(),
                reason: d.reason.clone(),
                tier: 2,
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
            if let Err(e) = self.rec_map(
                &agent,
                ledger::decision::ACTION,
                &ledger::decision::subject(&d.area),
                detail,
            ) {
                lost(&format!("the record could not be written ({e})"));
                continue;
            }
            let id = self.db(|c| {
                db::insert(
                    c,
                    "INSERT INTO decisions (task_id, session_id, turn_id, area, options, choice, reason, reversible, ts) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        task_id,
                        sid,
                        ctx.turn_id,
                        d.area,
                        json!(d.options).to_string(),
                        d.choice,
                        d.reason,
                        d.reversible,
                        now()
                    ],
                )
            });
            self.emit(
                task_id,
                sid,
                "decision",
                json!({"id": id.as_ref().ok(), "area": d.area, "options": d.options, "choice": d.choice,
                    "reason": d.reason, "reversible": d.reversible}),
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
                    WHERE d.ts >= ?1 AND (?2 = 0 OR t.project_id = ?2)";
        let cols = "d.id, d.task_id, d.area, d.options, d.choice, d.reason, d.reversible, d.ts, t.title, t.project_id";
        let (areas, one_way, picked, total) = self.db(|c| {
            Ok((
                db::rows(
                    c,
                    &format!(
                        "SELECT t.project_id, d.area, COUNT(*) AS n, \
                         SUM(1 - d.reversible) AS one_way {from} \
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
        }))
    }
}
