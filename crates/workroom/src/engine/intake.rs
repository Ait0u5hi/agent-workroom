//! Work that starts by itself: schedules and webhooks. Each makes a new item in a workflow, as a person would
//! through `POST /api/tasks`, and through the same checks; neither runs an old item again.
//!
//! **Schedules** are written in a workflow file (`schedules:`), which holds nothing of the machine. So two things
//! of this machine's settings decide whether one fires here: `intake.schedules = on` (off unless the person says
//! so: an organization's folder copied to a machine starts nothing by being there), and a project that carries the
//! word the schedule names (`intake = "WORD"` in the project's table). One thread looks at the clock every few
//! seconds. A time that passed while Workroom was not running, or was more than `GRACE` seconds ago when the
//! thread next looked (the machine slept), is let pass: nothing is caught up. While the item a schedule made
//! last has not ended, the schedule makes no other (`overlap: skip`), unless its file says `overlap: allow`.
//!
//! **Webhooks** are tables of the settings file (`[hooks.ID]`), each with a key kept apart (`crate::hooks`).
//! `POST /hooks/ID` is answered without the page password: the request's signature is what lets it in. What this
//! file promises of it:
//!
//! - nothing is made, and nothing is written to the record, for a request without a right signature of that
//!   hook's key over its own bytes, with a time within five minutes of this machine's. Such a request is counted,
//!   in memory, and that is all: a stranger cannot fill the record or the database;
//! - a hook takes at most `hooks::PER_MINUTE` signed requests a minute; requests without its key only count, so
//!   however many there are they never keep the real sender out;
//! - one `webhook-id` makes one item: the ids of taken requests are kept for as long as a request of their time
//!   would still be taken, in the database, so a restart does not forget them;
//! - the item's text holds the request's body as data between two marker lines, said to be from outside;
//! - the item's first step does not run by itself (`intake.hooks_start = wait`, the default): what it holds was
//!   written by someone else, and an agent that reads it may be told things by it. The person reads it and lets
//!   it go (`release_task`), or sets `intake.hooks_start = run`, which "Before you start" then names.
//!
//! Every item made here is in the record as `task.create` by `schedule:ORG/WORKFLOW/ID` or `hook:ID`, beside the
//! `schedule.fire` or `hook.receive` that made it, and what the item's workflow then does names the same
//! principal.

use serde_json::{json, Value};

use super::settings_page::SAVING_SETTINGS;
use super::*;
use crate::cron::{self, Cron};
use crate::hooks::{self, Bad};
use crate::settings::{HookText, Settings};
use crate::workflows::{self, Schedule};

/// How often the clock is looked at.
const TICK: Duration = Duration::from_secs(5);
/// How late a firing may be and still happen. Later than this it is let pass.
pub(crate) const GRACE: i64 = 5 * 60;

/// The clock the schedules go by: the machine's. Only a debug build can be told to move it (`test_clock`).
fn clock() -> i64 {
    now() + test_clock::offset()
}

/// A clock the flow check can move, so that it sees a schedule fire at a whole minute, and the next minute skipped,
/// without waiting for the minutes to pass. `WORKROOM_TEST_CLOCK_FILE` names a file holding a whole number of
/// seconds that the schedules' clock is ahead of the machine's; while it is set the clock is looked at every second.
/// A file that holds `fail` makes each look stop with an error part way, so the flow check sees what `GET
/// /api/health` says of a look that keeps failing. Unset, nothing changes. This is in debug builds only: a release build is compiled without it
/// (`cfg(debug_assertions)`), so no setting, file or environment of an installed Workroom moves its clock, and
/// `make dist` refuses a release program that holds the variable's name.
#[cfg(debug_assertions)]
mod test_clock {
    use std::ffi::OsString;
    use std::time::Duration;

    const VAR: &str = "WORKROOM_TEST_CLOCK_FILE";

    fn file() -> Option<OsString> {
        std::env::var_os(VAR).filter(|v| !v.is_empty())
    }

    pub(super) fn offset() -> i64 {
        offset_in(file())
    }

    pub(super) fn tick() -> Duration {
        tick_for(file())
    }

    /// The seconds the file holds; nothing, when there is no file or it holds no whole number.
    pub(super) fn offset_in(file: Option<OsString>) -> i64 {
        file.and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|text| text.trim().parse().ok())
            .unwrap_or(0)
    }

    pub(super) fn tick_for(file: Option<OsString>) -> Duration {
        if file.is_some() {
            Duration::from_secs(1)
        } else {
            super::TICK
        }
    }

    /// Stop the look with an error, as a part of it that fails would, when the file says `fail`.
    pub(super) fn fail_if_asked() {
        let asked = file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .is_some_and(|text| text.trim() == "fail");
        if asked {
            panic!("the test clock file asks this look to fail");
        }
    }
}

/// A release build: the machine's clock, looked at every `TICK`, and nothing that could change either.
#[cfg(not(debug_assertions))]
mod test_clock {
    pub(super) const fn offset() -> i64 {
        0
    }

    pub(super) const fn tick() -> std::time::Duration {
        super::TICK
    }

    pub(super) const fn fail_if_asked() {}
}

/// What coming into a step does to an item: `starts` when its `enter` list does work (an agent, a command, a move,
/// new items), `asks` when it only waits for the person, `nothing` when it has none.
fn then_of(step: Option<&workflows::Step>) -> &'static str {
    use workflows::Action;
    let enter: Vec<&Action> = step
        .into_iter()
        .flat_map(|s| s.on.iter())
        .filter(|(t, _)| t == "enter")
        .flat_map(|(_, list)| list.iter())
        .collect();
    if enter
        .iter()
        .any(|a| !matches!(a, Action::WaitForPerson | Action::UseOutcome))
    {
        "starts"
    } else if enter.iter().any(|a| matches!(a, Action::WaitForPerson)) {
        "asks"
    } else {
        "nothing"
    }
}

/// What is kept in memory of schedules and hooks. A restart starts it again: the next time of each schedule is
/// worked out from the clock then, and the counts of refused requests begin at nothing.
#[derive(Default)]
pub(super) struct Intake {
    timers: HashMap<String, Timer>,
    /// Schedules whose last firing was skipped for an item that has not ended: the skip is recorded once.
    skipping: HashSet<String>,
    counters: hooks::Counters,
}

/// When a schedule fires next, and for which cron line and zone that was worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Timer {
    spec: String,
    next: Option<i64>,
    /// The last time that was let pass, when one was.
    missed: Option<i64>,
}

#[derive(Debug, PartialEq, Eq)]
enum Due {
    No,
    Fire(i64),
    Missed(i64),
}

/// One look at the clock for one schedule. A schedule seen for the first time, or whose line changed, gets its
/// next time from now on: nothing before now is owed.
fn look(
    timer: &mut Option<Timer>,
    spec: &str,
    now: i64,
    next_after: impl Fn(i64) -> Option<i64>,
) -> Due {
    match timer {
        Some(t) if t.spec == spec => match t.next {
            Some(at) if at <= now => {
                t.next = next_after(now);
                if now - at > GRACE {
                    t.missed = Some(at);
                    Due::Missed(at)
                } else {
                    Due::Fire(at)
                }
            }
            _ => Due::No,
        },
        _ => {
            *timer = Some(Timer {
                spec: spec.to_string(),
                next: next_after(now),
                missed: None,
            });
            Due::No
        }
    }
}

/// A schedule of a workflow file, as it is now.
struct Found {
    org: String,
    workflow: String,
    sha: String,
    s: Schedule,
    /// The step its items are made in, by id and name, and what coming into it does (its `enter` list): `starts`
    /// (an agent, a command, a move, new items), `asks` (it waits for the person) or `nothing` (an item waits there
    /// until someone moves it).
    lands: (String, String, &'static str),
}

impl Found {
    /// The schedule's name in the record, and on the items it makes.
    fn key(&self) -> String {
        format!("schedule:{}/{}/{}", self.org, self.workflow, self.s.id)
    }

    fn subject(&self) -> String {
        format!("schedule/{}/{}/{}", self.org, self.workflow, self.s.id)
    }

    fn spec(&self) -> String {
        format!("{}\n{}", self.s.cron, self.s.tz)
    }
}

fn hook_actor(id: &str) -> String {
    format!("hook:{id}")
}

impl Engine {
    // ------------------------------------------------------------------ schedules

    /// Start the thread that looks at the clock. It ends when the engine does.
    pub(super) fn start_schedules(self: &Arc<Self>) {
        // The time until its first look counts from here, not from when the engine began: what a start does before
        // (recovering turns, workflows and rooms) is not the thread's lateness.
        self.clock_seen.stamp(now());
        let me = Arc::downgrade(self);
        let _ = std::thread::Builder::new()
            .name("schedules".into())
            .spawn(move || loop {
                std::thread::sleep(test_clock::tick());
                let Some(engine) = me.upgrade() else {
                    return;
                };
                let seen = &engine.clock_seen;
                seen.begin(now());
                // Each part says it got on when it ends: a look that is slow (the daily tidy of many worktrees) is
                // not taken for a stuck one, while one part that hangs still is.
                let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    // A turn that its account's usage limit cut starts again once the limit has reset.
                    engine.resume_tick(now());
                    seen.stamp(now());
                    // Merged tasks' worktrees and branches, once a day.
                    engine.tidy_tick(now());
                    seen.stamp(now());
                    test_clock::fail_if_asked();
                    engine.schedules_tick(clock());
                    seen.stamp(now());
                    // The daily backup, on the same clock (which the flow check can move).
                    engine.backup_tick(clock());
                }));
                seen.end(now(), ran.is_ok());
                if ran.is_err() {
                    eprintln!("workroom: a look at the schedules failed; the next one is tried");
                }
            });
    }

    /// Every schedule of every usable workflow of every usable organization, as the files are now.
    fn schedules_found(&self) -> Vec<Found> {
        let Some(root) = crate::orgs::root() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for org in crate::orgs::list(&root) {
            if org.org.is_err() {
                continue;
            }
            for l in workflows::list(&root, &org.id) {
                self.file_seen(&root, &org.id, &l);
                let Ok(w) = l.usable() else {
                    continue;
                };
                for s in &w.schedules {
                    let at = if s.step.is_empty() { &w.start } else { &s.step };
                    let step = w.steps.iter().find(|x| x.id == *at);
                    let lands = (
                        at.clone(),
                        step.map_or_else(|| at.clone(), |x| x.name.clone()),
                        then_of(step),
                    );
                    out.push(Found {
                        org: org.id.clone(),
                        workflow: l.id.clone(),
                        sha: l.sha.clone(),
                        s: s.clone(),
                        lands,
                    });
                }
            }
        }
        out
    }

    /// One look at the clock. With schedules off nothing is read and no time is kept, so turning them on later
    /// owes nothing from before.
    fn schedules_tick(&self, now: i64) {
        if !self.agents().schedules_on {
            let mut intake = lock(&self.intake);
            intake.timers.clear();
            intake.skipping.clear();
            return;
        }
        let found = self.schedules_found();
        let mut due = Vec::new();
        {
            let mut intake = lock(&self.intake);
            let keys: HashSet<String> = found.iter().map(Found::key).collect();
            intake.timers.retain(|k, _| keys.contains(k));
            intake.skipping.retain(|k| keys.contains(k));
            for f in found {
                let Ok(line) = Cron::parse(&f.s.cron) else {
                    continue;
                };
                // A zone this machine does not know fires nothing; the list says why.
                let Ok(tz) = cron::zone(&f.s.tz) else {
                    continue;
                };
                let mut timer = intake.timers.remove(&f.key());
                let what = look(&mut timer, &f.spec(), now, |t| line.next_after(t, &tz));
                if let Some(t) = timer {
                    intake.timers.insert(f.key(), t);
                }
                if let Due::Fire(at) = what {
                    due.push((f, at));
                }
            }
        }
        for (f, at) in due {
            let who = f.key();
            if let Err(refused) = self.fire(&f, Some(at), &who) {
                eprintln!("workroom: {who} made no item: {}", refused.text);
            }
        }
    }

    /// The project a schedule's word names on this machine: the one project of the schedule's organization that
    /// carries it in the settings.
    /// Whether some project of the organization carries the word (one, or more than one).
    fn carried_in(&self, org: &str, word: &str) -> bool {
        let agents = self.agents();
        self.db(|c| db::rows(c, "SELECT * FROM projects ORDER BY id", []))
            .unwrap_or_default()
            .iter()
            .any(|p| {
                p["kind"] != chats::CHATS
                    && agents
                        .intakes
                        .get(p["path"].as_str().unwrap_or(""))
                        .is_some_and(|w| w == word)
                    && self.org_of_project(p) == org
            })
    }

    fn project_for(&self, org: &str, word: &str) -> Result<Value, String> {
        let agents = self.agents();
        let rows = self
            .db(|c| db::rows(c, "SELECT * FROM projects ORDER BY id", []))
            .map_err(|r| r.text)?;
        let mut carrying: Vec<Value> = rows
            .into_iter()
            .filter(|p| {
                p["kind"] != chats::CHATS
                    && agents
                        .intakes
                        .get(p["path"].as_str().unwrap_or(""))
                        .is_some_and(|w| w == word)
                    && self.org_of_project(p) == org
            })
            .collect();
        match carrying.len() {
            1 => Ok(carrying.remove(0)),
            0 => Err(format!(
                "no project of the organization {org:?} carries the word {word:?} on this machine: give one of its projects \
                 the word, on the Schedules page or in the project's settings (workroom config project DIR set intake {word})"
            )),
            n => Err(format!(
                "{n} projects of the organization {org:?} carry the word {word:?}: only one may"
            )),
        }
    }

    /// The item a schedule or hook made last, and whether it has ended: it is merged or discarded, or in a final
    /// step of its workflow.
    fn last_made(&self, source: &str) -> Option<(Value, bool)> {
        let task = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT * FROM tasks WHERE source = ?1 ORDER BY id DESC LIMIT 1",
                    params![source],
                )
            })
            .ok()??;
        let closed = TaskState::is_closed(&task);
        let in_final = self
            .version(task["workflow_sha"].as_str().unwrap_or(""))
            .ok()
            .and_then(|p| {
                super::workflows::step_of(&p, task["step"].as_str().unwrap_or("")).cloned()
            })
            .is_some_and(|s| s["final"] == json!(true));
        Some((task, closed || in_final))
    }

    fn last_made_json(&self, source: &str) -> Value {
        match self.last_made(source) {
            Some((t, ended)) => {
                json!({"id": t["id"], "title": t["title"], "step": t["step"], "state": t["state"],
                "created_ts": t["created_ts"], "ended": ended})
            }
            None => Value::Null,
        }
    }

    /// A schedule fires: one new item, in the workflow as its file is now. `principal` is the schedule itself for
    /// the clock, `person` for "fire now".
    fn fire(&self, f: &Found, due: Option<i64>, principal: &str) -> R<Value> {
        // One firing at a time: the look at the last item and the making of the next are one step.
        let _one = lock(&self.firing);
        let who = f.key();
        if f.s.overlap == "skip" {
            if let Some((last, false)) = self.last_made(&who) {
                // Said once for each run of skips, not at every time the cron line names.
                if lock(&self.intake).skipping.insert(who.clone()) || principal == "person" {
                    let _ = self.rec(
                        &who,
                        "schedule.skip",
                        &f.subject(),
                        json!({"org": f.org, "workflow": f.workflow, "schedule": f.s.id, "principal": principal,
                            "due": due, "why": "the item it made last has not ended", "task": last["id"]}),
                    );
                }
                return Err(no(
                    409,
                    format!(
                        "the item this schedule made last (task {}) has not ended, and the schedule says overlap: skip",
                        last["id"]
                    ),
                ));
            }
        }
        lock(&self.intake).skipping.remove(&who);
        let project = self
            .project_for(&f.org, &f.s.project)
            .map_err(|why| no(409, why))?;
        let mut body = json!({
            "project_id": project["id"],
            "title": f.s.title,
            "prompt": if f.s.prompt.trim().is_empty() { &f.s.title } else { &f.s.prompt },
            "workflow": f.workflow,
        });
        if !f.s.agent.is_empty() {
            body["agent"] = json!(f.s.agent);
        }
        if !f.s.step.is_empty() {
            body["step"] = json!(f.s.step);
        }
        let by = tasks::Made {
            parent: 0,
            principal,
            source: &who,
            by: if principal == "person" {
                "fire"
            } else {
                "schedule"
            },
            hold: None,
        };
        let task = self.create_task_by(&body, &who, Some(by))?;
        if principal != "person" {
            let tid = task["id"].as_i64().unwrap_or(0);
            self.notice(notices::Notice {
                key: format!("made-{tid}"),
                kind: "made",
                task_id: tid,
                room_id: 0,
                title: format!(
                    "The schedule {} made “{}”",
                    f.s.id,
                    task["title"].as_str().unwrap_or("")
                ),
                body: format!("Workflow {}", f.workflow),
            });
        }
        let detail = json!({
            "org": f.org, "workflow": f.workflow, "workflow_sha": f.sha, "schedule": f.s.id, "principal": principal,
            "task": task["id"], "project": project["id"], "cron": f.s.cron,
            "tz": if f.s.tz.is_empty() { "UTC" } else { &f.s.tz }, "due": due, "overlap": f.s.overlap,
        });
        if let Err(e) = self.rec(&who, "schedule.fire", &f.subject(), detail) {
            eprintln!("workroom: NOT RECORDED (schedule.fire): {e}");
        }
        Ok(json!({"ok": true, "task": task}))
    }

    /// Every schedule as the files are now: when it fires next, the item it made last, and why it would make
    /// none, when it would not.
    pub fn schedules_view(&self) -> R<Value> {
        let on = self.agents().schedules_on;
        let at = clock();
        let rows: Vec<Value> = self
            .schedules_found()
            .iter()
            .map(|f| {
                let who = f.key();
                let zone = cron::zone(&f.s.tz);
                let timer = lock(&self.intake).timers.get(&who).cloned();
                let next = match (&zone, Cron::parse(&f.s.cron)) {
                    (Ok(tz), Ok(line)) => timer
                        .as_ref()
                        .filter(|t| t.spec == f.spec())
                        .map_or_else(|| line.next_after(at, tz), |t| t.next),
                    _ => None,
                };
                let project = self.project_for(&f.org, &f.s.project);
                let problem = zone
                    .as_ref()
                    .err()
                    .cloned()
                    .or_else(|| project.as_ref().err().cloned());
                let mut v = f.s.json();
                v["org"] = json!(f.org);
                v["workflow"] = json!(f.workflow);
                v["actor"] = json!(who);
                v["next_ts"] = json!(next);
                v["next"] = json!(next.map(cron::utc_text));
                v["fires"] = json!(on && problem.is_none() && next.is_some());
                v["problem"] = json!(problem);
                // Whether no project of its organization carries its word yet: the page then offers to give it one.
                v["needs_project"] =
                    json!(project.is_err() && !self.carried_in(&f.org, &f.s.project));
                v["project_id"] = project.map_or(Value::Null, |p| p["id"].clone());
                v["missed_ts"] = json!(timer.and_then(|t| t.missed));
                v["last"] = self.last_made_json(&who);
                // Where its items are made, and whether they start there or wait for someone to move them.
                v["lands"] = json!({"step": f.lands.0, "name": f.lands.1, "then": f.lands.2});
                v
            })
            .collect();
        Ok(json!({
            "on": on,
            "setting": crate::settings::INTAKE_SCHEDULES,
            "said": if on {
                "Schedules fire. A time that passes while Workroom is not running is not caught up."
            } else {
                "Schedules are off on this machine, so none fires: workroom config set intake.schedules on"
            },
            "schedules": rows,
        }))
    }

    /// The person fires a schedule now. It is the schedule that makes the item, as at its own time, and the
    /// person who set it off. Refused while schedules are off, as the clock's firing is.
    pub fn fire_schedule(&self, org: &str, workflow: &str, id: &str) -> R<Value> {
        if !self.agents().schedules_on {
            return Err(no(
                409,
                "schedules are off on this machine (intake.schedules), so none makes an item: workroom config set intake.schedules on",
            ));
        }
        let found = self
            .schedules_found()
            .into_iter()
            .find(|f| f.org == org && f.workflow == workflow && f.s.id == id)
            .ok_or_else(|| {
                no(
                    404,
                    format!("the workflow {workflow:?} of the organization {org:?} has no schedule {id:?} that can be used"),
                )
            })?;
        self.fire(&found, None, "person")
    }

    // ------------------------------------------------------------------ hooks

    /// What stands in the way of a hook making an item, as things are now: its project, its organization and its
    /// workflow. Gives the project.
    fn hook_project(&self, hook: &HookText) -> Result<Value, String> {
        let project = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT * FROM projects WHERE path = ?1",
                    params![hook.project],
                )
            })
            .map_err(|r| r.text)?
            .filter(|p| p["kind"] != chats::CHATS)
            .ok_or_else(|| format!("{} is not a project of this Workroom", hook.project))?;
        let org = self.org_of_project(&project);
        if !hook.org.is_empty() && hook.org != org {
            return Err(format!(
                "the hook was made for the organization {:?}, and its project is in {org:?} now",
                hook.org
            ));
        }
        if !hook.workflow.is_empty() {
            let l = self.load_workflow(&org, &hook.workflow).ok_or_else(|| {
                format!(
                    "the organization {org:?} has no workflow {:?}",
                    hook.workflow
                )
            })?;
            l.usable()
                .map_err(|why| format!("the workflow {:?} cannot be used: {why}", hook.workflow))?;
        }
        Ok(project)
    }

    fn hook_json(&self, id: &str, hook: &HookText) -> Value {
        let project = self.hook_project(hook);
        let has_key = hooks::read_key(&self.home, id).is_some();
        let n = lock(&self.intake).counters.of(id);
        let problem = project.as_ref().err().cloned().or_else(|| {
            (!has_key).then(|| {
                "it has no key yet, so it takes nothing: POST /api/hooks/ID/secret makes one"
                    .to_string()
            })
        });
        json!({
            "id": id, "project": hook.project, "workflow": hook.workflow, "org": hook.org, "title": hook.title,
            "project_id": project.map_or(Value::Null, |p| p["id"].clone()),
            "path": format!("/hooks/{id}"),
            "has_key": has_key,
            "actor": hook_actor(id),
            "problem": problem,
            "since_start": {"taken": n.taken, "refused": n.refused, "too_many": n.too_many,
                "last_refused_ts": n.last_refused, "last_refusal": n.last_refusal},
            "last": self.last_made_json(&hook_actor(id)),
        })
    }

    pub fn hooks_view(&self) -> R<Value> {
        let agents = self.agents();
        let unknown = lock(&self.intake).counters.of(hooks::UNKNOWN);
        Ok(json!({
            "start": if agents.hooks_run { "run" } else { "wait" },
            "setting": crate::settings::INTAKE_HOOKS_START,
            "said": if agents.hooks_run {
                "An item a hook makes runs its first step by itself."
            } else {
                "An item a hook makes waits for you: its first step runs when you let it go."
            },
            "limits": {"body_bytes": hooks::MAX_BODY, "per_minute": hooks::PER_MINUTE, "tolerance_secs": hooks::TOLERANCE},
            "unknown_since_start": {"refused": unknown.refused, "too_many": unknown.too_many},
            "hooks": agents.hooks.iter().map(|(id, h)| self.hook_json(id, h)).collect::<Vec<_>>(),
        }))
    }

    /// A hook's table as a request to make or change one says it: the project by its number here, a workflow of
    /// that project's organization, and a pointer to the title.
    fn hook_from(&self, body: &Value, before: Option<&HookText>) -> R<HookText> {
        let word = |key: &str, was: &str| match &body[key] {
            Value::String(s) => Ok(s.trim().to_string()),
            Value::Null => Ok(was.to_string()),
            _ => Err(no(400, format!("{key} is text"))),
        };
        let mut hook = before.cloned().unwrap_or_default();
        if let Some(n) = body["project_id"].as_i64() {
            let project = self.row("projects", n).map_err(named_in_body)?;
            if project["kind"] == chats::CHATS {
                return Err(no(400, "a hook makes its items in a project of yours"));
            }
            hook.project = project["path"].as_str().unwrap_or("").to_string();
            // The organization it is made for is its project's now. A project put in another one later stops
            // the hook until the person has looked at it again.
            hook.org = self.org_of_project(&project);
        } else if before.is_none() {
            return Err(no(
                400,
                "say which project its items are made in: {\"project_id\": N}",
            ));
        }
        hook.workflow = word("workflow", &hook.workflow)?;
        hook.title = word("title", &hook.title)?;
        if !hook.workflow.is_empty() && !workflows::word_ok(&hook.workflow) {
            return Err(no(400, "workflow is a workflow's id"));
        }
        if !hook.title.is_empty() && !hooks::pointer_ok(&hook.title) {
            return Err(no(
                400,
                "title is a JSON pointer into the request's body, such as /issue/title",
            ));
        }
        self.hook_project(&hook).map_err(|why| no(400, why))?;
        Ok(hook)
    }

    /// Write a hook's table to the settings file, or take it out, and say so in the record.
    fn hook_save(&self, id: &str, new: Option<&HookText>, action: &str) -> R<()> {
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(settings_page::unusable)?;
        let was = before.hook_text(id);
        match (action, &was) {
            ("hook.add", Some(_)) => {
                return Err(no(
                    409,
                    format!(
                        "there is a hook {id:?} already: change it, or give this one another id"
                    ),
                ))
            }
            ("hook.change" | "hook.remove", None) => return Err(not_found("hook", id)),
            _ => {}
        }
        let mut after = before.clone();
        after.put_hook(id, new);
        let table = |h: &HookText| json!({"project": h.project, "workflow": h.workflow, "org": h.org, "title": h.title});
        self.save_settings(
            &before,
            &after,
            settings_page::SettingsChange {
                check_key: None,
                action,
                subject: &format!("hook/{id}"),
                detail: json!({"id": id, "hook": new.map(table), "was": was.as_ref().map(table),
                    "principal": "person"}),
            },
        )?;
        Ok(())
    }

    fn hook_id(id: &str) -> R<&str> {
        if hooks::id_ok(id) {
            Ok(id)
        } else {
            Err(no(
                400,
                "a hook's id is a lower-case letter, then lower-case letters, digits and dashes",
            ))
        }
    }

    /// A new hook. It takes nothing until it has a key (`new_hook_key`).
    pub fn add_hook(&self, body: &Value) -> R<Value> {
        let id = Self::hook_id(body["id"].as_str().unwrap_or("").trim())?.to_string();
        if self.agents().hooks.contains_key(&id) {
            return Err(no(
                409,
                format!("there is a hook {id:?} already: change it, or give this one another id"),
            ));
        }
        let hook = self.hook_from(body, None)?;
        self.hook_save(&id, Some(&hook), "hook.add")?;
        // A key left by a hook of this name that was taken out of the file by hand is not this one's.
        hooks::remove_key(&self.home, &id);
        self.emit(0, 0, "state", json!({"hook": id}));
        Ok(json!({"ok": true, "hook": self.hook_json(&id, &hook)}))
    }

    pub fn change_hook(&self, id: &str, body: &Value) -> R<Value> {
        let id = Self::hook_id(id)?;
        let before = self
            .agents()
            .hooks
            .get(id)
            .cloned()
            .ok_or_else(|| not_found("hook", id))?;
        let hook = self.hook_from(body, Some(&before))?;
        if hook != before {
            self.hook_save(id, Some(&hook), "hook.change")?;
        }
        self.emit(0, 0, "state", json!({"hook": id}));
        Ok(json!({"ok": true, "hook": self.hook_json(id, &hook)}))
    }

    /// A hook taken away: its table, its key, and what was kept of its requests. Items it made stay.
    pub fn remove_hook(&self, id: &str) -> R<Value> {
        let id = Self::hook_id(id)?;
        self.hook_save(id, None, "hook.remove")?;
        hooks::remove_key(&self.home, id);
        lock(&self.intake).counters.forget(id);
        let _ = self.db(|c| db::exec(c, "DELETE FROM hook_seen WHERE hook = ?1", params![id]));
        self.emit(0, 0, "state", json!({"hook": id}));
        Ok(json!({"ok": true}))
    }

    /// Make a hook's key, in place of any it had, and give it this once. It is kept in a file of the data folder
    /// that only its owner reads; the record says that a key was made, never the key.
    pub fn new_hook_key(&self, id: &str) -> R<Value> {
        let id = Self::hook_id(id)?;
        if !self.agents().hooks.contains_key(id) {
            return Err(not_found("hook", id));
        }
        let had = hooks::read_key(&self.home, id).is_some();
        let key = hooks::new_key().map_err(|e| no(500, e))?;
        // The record first: a key that is not in it is not made.
        self.rec(
            "person",
            "hook.secret",
            &format!("hook/{id}"),
            json!({"id": id, "replaced": had, "principal": "person"}),
        )
        .map_err(|e| {
            no(
                500,
                format!("no key was made: the record could not be written ({e})"),
            )
        })?;
        hooks::write_key(&self.home, id, &key).map_err(|e| no(500, e))?;
        // The ids taken under the old key are forgotten, as when the hook is removed: a sender given a new key may
        // count its ids from the start again, and its requests would be answered as taken already and lost. A
        // request signed with the old key is refused by its signature, so nothing old is taken twice.
        let _ = self.db(|c| db::exec(c, "DELETE FROM hook_seen WHERE hook = ?1", params![id]));
        Ok(json!({
            "ok": true, "id": id, "secret": key, "replaced": had,
            "said": "This is shown once. Give it to the sender; Workroom keeps it and never shows it again. A new one takes its place.",
        }))
    }

    /// `POST /hooks/ID`: a request from outside. Gives the answer's status and body. See the head of this file
    /// for what is promised; the order here is the order of the guards.
    pub fn hook_receive(
        &self,
        id: &str,
        msg_id: Option<&str>,
        timestamp: Option<&str>,
        signatures: Option<&str>,
        body: &[u8],
    ) -> (u16, Value) {
        let at = now();
        let hook = Some(id)
            .filter(|id| hooks::id_ok(id))
            .and_then(|id| self.agents().hooks.get(id).cloned());
        // An id nobody made is counted under one name, so made-up ids fill nothing.
        let name = if hook.is_some() { id } else { hooks::UNKNOWN };
        let refuse = |why: &'static str| {
            lock(&self.intake).counters.refused(name, why, at);
            // The same words whatever was wrong: a sender without the key learns nothing from them.
            (401, json!({"error": "not taken"}))
        };
        if body.len() > hooks::MAX_BODY {
            lock(&self.intake).counters.refused(name, "too large", at);
            return (413, json!({"error": "the request is too large"}));
        }
        let Some(hook) = hook else {
            return refuse("no such hook");
        };
        let Some(key) = hooks::read_key(&self.home, id) else {
            return refuse("the hook has no key");
        };
        let sent = match hooks::verify(&key, msg_id, timestamp, signatures, body, at) {
            Ok(sent) => sent,
            Err(Bad::Headers) => return refuse("headers"),
            Err(Bad::Time) => return refuse("time"),
            Err(Bad::Signature) => return refuse("signature"),
        };
        // Only a request signed with the hook's key counts toward its limit, so that requests without the key,
        // however many, never keep the real sender out.
        if !lock(&self.intake).counters.admit(id, at) {
            return (
                429,
                json!({"error": "too many requests for this hook; try again in a minute"}),
            );
        }
        let msg_id = msg_id.unwrap_or("");
        let who = hook_actor(id);
        // From here on the sender holds the key. One request at a time: the look for its id and the making of
        // its item are one step.
        let _one = lock(&self.firing);
        let seen = self.db(|c| {
            db::exec(c, "DELETE FROM hook_seen WHERE expires < ?1", params![at])?;
            db::one(
                c,
                "SELECT task_id FROM hook_seen WHERE hook = ?1 AND msg_id = ?2",
                params![id, msg_id],
            )
        });
        match seen {
            Ok(None) => {}
            // The sender did not hear the first answer and sent it again: it is told it was taken, and nothing
            // more is made.
            Ok(Some(first)) => {
                return (
                    200,
                    json!({"ok": true, "duplicate": true, "task": first["task_id"]}),
                )
            }
            Err(e) => return (500, json!({"error": e.text})),
        }
        let unplaced = |status: u16, why: String| {
            lock(&self.intake)
                .counters
                .refused(id, "could not be placed", at);
            let _ = self.rec(
                &who,
                "hook.refuse",
                &format!("hook/{id}"),
                json!({"id": id, "principal": who, "msg_id": msg_id, "sent_ts": sent, "bytes": body.len(),
                    "body_sha256": ledger::hex::sha256_hex(String::from_utf8_lossy(body).as_bytes()), "why": clip(&why, 1500)}),
            );
            (status, json!({"error": why}))
        };
        let project = match self.hook_project(&hook) {
            Ok(p) => p,
            Err(why) => return unplaced(409, why),
        };
        let mark = match crate::password::random_hex::<8>() {
            // leak-gate: allow password module call, no secret
            Ok(mark) => mark,
            Err(e) => return (500, json!({"error": e})),
        };
        let run = self.agents().hooks_run;
        let mut task_body = json!({
            "project_id": project["id"],
            "title": hooks::title_of(id, &hook.title, body, msg_id),
            "prompt": hooks::prompt_of(id, &mark, body),
        });
        if !hook.workflow.is_empty() {
            task_body["workflow"] = json!(hook.workflow);
        }
        let by = tasks::Made {
            parent: 0,
            principal: &who,
            source: &who,
            by: "hook",
            hold: (!run).then(|| {
                format!(
                    "This item came from outside, by the hook {id}. Nothing of its step runs until you have read it \
                     and let it go."
                )
            }),
        };
        let task = match self.create_task_by(&task_body, &who, Some(by)) {
            Ok(t) => t,
            Err(refused) => {
                return unplaced(if refused.status >= 500 { 500 } else { 409 }, refused.text)
            }
        };
        // Kept for as long as the sender may send it again, each time signed at a new time: not only for as long as a
        // request of this time would be taken.
        let _ = self.db(|c| {
            db::exec(
                c,
                "INSERT OR REPLACE INTO hook_seen (hook, msg_id, expires, task_id) VALUES (?1, ?2, ?3, ?4)",
                params![id, msg_id, sent.max(at) + hooks::SEEN_SECS, task["id"].as_i64().unwrap_or(0)],
            )
        });
        if let Err(e) = self.rec(
            &who,
            "hook.receive",
            &format!("hook/{id}"),
            json!({"id": id, "principal": who, "task": task["id"], "msg_id": msg_id, "sent_ts": sent,
                "bytes": body.len(), "body_sha256": ledger::hex::sha256_hex(String::from_utf8_lossy(body).as_bytes()),
                "held": !run, "workflow": task["workflow"], "workflow_sha": task["workflow_sha"]}),
        ) {
            eprintln!("workroom: NOT RECORDED (hook.receive): {e}");
        }
        let tid = task["id"].as_i64().unwrap_or(0);
        self.notice(notices::Notice {
            key: format!("made-{tid}"),
            kind: "made",
            task_id: tid,
            room_id: 0,
            title: format!(
                "The webhook {id} made “{}”",
                task["title"].as_str().unwrap_or("")
            ),
            body: if run {
                String::new()
            } else {
                "It waits for you to read it and let it in.".to_string()
            },
        });
        lock(&self.intake).counters.taken(id);
        (200, json!({"ok": true, "task": task["id"], "held": !run}))
    }

    /// A request to a hook declared more than a hook takes, and was not read: counted, as any refused one. It is
    /// not signed as far as anyone knows, so it uses up nothing of the hook's limit, which is for signed requests.
    pub(crate) fn hook_too_large(&self, id: &str) {
        let name = if self.has_hook(id) {
            id
        } else {
            hooks::UNKNOWN
        };
        lock(&self.intake)
            .counters
            .refused(name, "too large", now());
    }

    /// Is there a hook of this id? Asked before a request's body is read: only a hook that is there takes a hook's
    /// size of body.
    pub(crate) fn has_hook(&self, id: &str) -> bool {
        hooks::id_ok(id) && self.agents().hooks.contains_key(id)
    }

    /// Are there hooks at all? Asked before a request from another account of this machine is read.
    pub(crate) fn has_hooks(&self) -> bool {
        !self.agents().hooks.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schedule_owes_nothing_from_before_it_was_seen_and_lets_a_late_time_pass() {
        let line = Cron::parse("0 * * * *").unwrap();
        let next = |t: i64| line.next_after(t, &jiff::tz::TimeZone::UTC);
        let noon = cron::utc(2026, 3, 2, 12, 0);
        let mut timer = None;
        // First seen at 12:30: the 12:00 that passed is not owed.
        assert_eq!(look(&mut timer, "a", noon + 1800, next), Due::No);
        assert_eq!(timer.as_ref().unwrap().next, Some(noon + 3600));
        assert_eq!(look(&mut timer, "a", noon + 3599, next), Due::No);
        // At its time, and a little after it: it fires once.
        assert_eq!(
            look(&mut timer, "a", noon + 3603, next),
            Due::Fire(noon + 3600)
        );
        assert_eq!(look(&mut timer, "a", noon + 3608, next), Due::No);
        assert_eq!(timer.as_ref().unwrap().next, Some(noon + 7200));
        // The machine slept through 14:00, 15:00 and 16:00 and woke at 16:20: none is caught up.
        assert_eq!(
            look(&mut timer, "a", noon + 4 * 3600 + 1200, next),
            Due::Missed(noon + 7200)
        );
        assert_eq!(timer.as_ref().unwrap().missed, Some(noon + 7200));
        assert_eq!(look(&mut timer, "a", noon + 4 * 3600 + 1205, next), Due::No);
        assert_eq!(
            look(&mut timer, "a", noon + 5 * 3600, next),
            Due::Fire(noon + 5 * 3600)
        );
        // Late by no more than the grace: it still fires.
        assert_eq!(
            look(&mut timer, "a", noon + 6 * 3600 + GRACE, next),
            Due::Fire(noon + 6 * 3600)
        );
        // The line was changed in its file: the next time is worked out again, and nothing is owed.
        assert_eq!(look(&mut timer, "b", noon + 9 * 3600, next), Due::No);
        assert_eq!(timer.as_ref().unwrap().next, Some(noon + 10 * 3600));
    }

    /// The flow check's clock, in a debug build: unset it is the machine's, looked at every `TICK`; set, it is
    /// ahead by what its file holds, and a file that holds no whole number moves nothing.
    #[cfg(debug_assertions)]
    #[test]
    fn a_debug_build_moves_the_schedules_clock_only_by_its_test_file() {
        use std::ffi::OsString;
        let dir = std::env::temp_dir().join(format!("workroom-test-clock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("offset");
        let named = || Some(OsString::from(&file));
        assert_eq!(test_clock::offset_in(None), 0);
        assert_eq!(test_clock::tick_for(None), TICK);
        assert_eq!(test_clock::offset_in(named()), 0, "no file yet");
        std::fs::write(&file, "125\n").unwrap();
        assert_eq!(test_clock::offset_in(named()), 125);
        assert_eq!(test_clock::tick_for(named()), Duration::from_secs(1));
        std::fs::write(&file, "soon").unwrap();
        assert_eq!(test_clock::offset_in(named()), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
