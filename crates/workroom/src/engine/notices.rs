//! Notices: what happened that the person may want to know about, kept until they clear it. The page shows them
//! behind the bell at the bottom of the left column, newest first, with a count of the unread ones.
//!
//! A notice is a pointer, not a decision: it never answers, moves or starts anything, and clearing one changes
//! nothing else. Each is written once (its `key` is unique), where the thing happens:
//!
//! - `asks`: an agent asks a permission or a question (one per request)
//! - `ready`: an item's turn ended and nothing more runs on it, so it waits for the person
//! - `failed`: an item's turn failed
//! - `interrupted`: an item's turn was cut by a restart of Workroom (`recover.rs`)
//! - `held`: a message between agents is held for the person
//! - `budget`: a budget passed its warning mark (once per budget and period)
//! - `made`: a schedule or a webhook made an item
//! - `room`: a team chat's round ended (settled, stopped at its cap, or an agent could not answer)
//! - `news`: Workroom was updated, and what is new since the last start (`news.rs`)
//!
//! Read and cleared are marks on the notice alone, but one that tells of what is settled since is read by itself
//! (`read_settled_notices`). The newest MAX_KEPT are kept.

use super::*;

const MAX_KEPT: i64 = 500;
const MAX_SHOWN: i64 = 100;
pub(crate) const MAX_BODY: usize = 300;

/// One notice, as it is written.
pub(super) struct Notice<'a> {
    pub key: String,
    pub kind: &'a str,
    pub task_id: i64,
    pub room_id: i64,
    pub title: String,
    pub body: String,
}

impl Engine {
    /// Write a notice, once for its key. A failure to write one is not the caller's: what it tells of is in the
    /// record and on the item already.
    pub(super) fn notice(&self, n: Notice) {
        let made = self.db(|c| {
            let id = db::insert(
                c,
                "INSERT OR IGNORE INTO notices (key, kind, task_id, room_id, title, body, ts) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![n.key, n.kind, n.task_id, n.room_id, clip(&n.title, 200), clip(&n.body, MAX_BODY), now()],
            )?;
            db::exec(
                c,
                "DELETE FROM notices WHERE id <= (SELECT id FROM notices ORDER BY id DESC LIMIT 1 OFFSET ?1)",
                params![MAX_KEPT],
            )?;
            Ok(id)
        });
        if let Ok(id) = made {
            if id != 0 {
                self.emit(0, 0, "notice", json!({"id": id, "kind": n.kind}));
            }
        }
    }

    /// What a notice of an item told of is settled: an ask answered, or cancelled when its turn ended (a Stop, a
    /// restart); an item that was ready, failed, cut or made, now merged, discarded or at work again. Its unread
    /// notices of those are marked read, so the bell does not count what waits for nobody. Called when the item's
    /// state changes and when an ask of it is answered (`emit`).
    pub(super) fn read_settled_notices(&self, task_id: i64) {
        let at = now();
        let marked = self.db(|c| {
            db::exec(
                c,
                "UPDATE notices SET read_ts = ?1 WHERE task_id = ?2 AND read_ts = 0 AND cleared_ts = 0 AND ( \
                   (kind = 'asks' AND NOT EXISTS (SELECT 1 FROM permissions p WHERE notices.key = 'ask-' || p.id AND p.state = 'pending')) \
                   OR (kind IN ('ready', 'failed', 'interrupted', 'made') \
                       AND EXISTS (SELECT 1 FROM tasks t WHERE t.id = ?2 AND t.state IN ('merged', 'discarded', 'working'))))",
                params![at, task_id],
            )
        });
        if marked.is_ok_and(|n| n > 0) {
            self.emit(
                0,
                0,
                "notice",
                json!({"marked": "settled", "task_id": task_id}),
            );
        }
    }

    /// The title an item goes by in a notice.
    fn notice_title(&self, task_id: i64) -> String {
        self.row("tasks", task_id)
            .ok()
            .and_then(|t| t["title"].as_str().map(str::to_string))
            .unwrap_or_else(|| format!("Item {task_id}"))
    }

    /// An agent asks the person something: a permission, or a question.
    pub(super) fn notice_ask(&self, task_id: i64, permission: i64, tool: &str, what: &str) {
        let title = self.notice_title(task_id);
        let asks = if tool == rules::QUESTION_TOOL {
            "asks you a question".to_string()
        } else if tool == rules::PLAN_TOOL {
            "wants to start work on its plan".to_string()
        } else {
            format!("asks to use {tool}")
        };
        self.notice(Notice {
            key: format!("ask-{permission}"),
            kind: "asks",
            task_id,
            room_id: 0,
            title: format!("{title} {asks}"),
            body: local_paths(&self.home, what),
        });
    }

    /// A turn has ended and everything that follows it has run: when nothing more runs on the item, it waits for
    /// the person, or its turn failed. A turn the person stopped tells them nothing new; a team chat's agent tells
    /// of its room instead (`room_round_ended`).
    pub(super) fn notice_after_turn(&self, task_id: i64, turn_id: i64, said: &str) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if task["room"].as_str().is_some_and(|r| !r.is_empty()) {
            return;
        }
        if matches!(self.running_session(task_id), Ok(Some(_))) {
            return;
        }
        let turn = self.row("turns", turn_id).unwrap_or(Value::Null);
        let title = task["title"].as_str().unwrap_or("An item").to_string();
        match turn["state"].as_str() {
            Some("failed") => self.notice(Notice {
                key: format!("failed-{turn_id}"),
                kind: "failed",
                task_id,
                room_id: 0,
                title: format!("{title}: the turn failed"),
                body: turn["outcome"].as_str().unwrap_or("").to_string(),
            }),
            Some("done") => {
                let chat = self.is_chat(task_id);
                // A step that waits for the person says why; that is what they need to read first.
                let why = actions::Flow::of(&task).why();
                // An item its workflow brought to a final step of the `done` kind has nothing left of its workflow:
                // what is left is the person's Finish, and that is what it says.
                let ended = self.finish_left(&task);
                let first = said
                    .trim()
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("")
                    .trim();
                self.notice(Notice {
                    key: format!("ready-{turn_id}"),
                    kind: "ready",
                    task_id,
                    room_id: 0,
                    title: if chat {
                        format!("{title}: the agent answered")
                    } else if ended.is_some() {
                        format!("{title} is done in its workflow")
                    } else {
                        format!("{title} is ready for you")
                    },
                    body: match &ended {
                        Some((base, true)) => format!("Finish it to merge its work into {base}."),
                        Some((_, false)) => "Its branch has no change to merge.".to_string(),
                        None => why.unwrap_or_else(|| first.to_string()),
                    },
                })
            }
            _ => {}
        }
    }

    /// A turn was running when Workroom last ended, and was cut there: the item waits for a follow-up, not as one
    /// whose turn ended. A team chat's agent tells of nothing of its own.
    pub(super) fn notice_interrupted(&self, task_id: i64, turn_id: i64, read_only: bool) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if task["room"].as_str().is_some_and(|r| !r.is_empty()) {
            return;
        }
        let title = task["title"].as_str().unwrap_or("An item").to_string();
        self.notice(Notice {
            key: format!("interrupted-{turn_id}"),
            kind: "interrupted",
            task_id,
            room_id: 0,
            title: format!("{title}: the turn was interrupted by a restart"),
            body: if read_only {
                "It only read the work. Send a follow-up to go on.".to_string()
            } else {
                "Its work so far is kept. Send a follow-up to go on.".to_string()
            },
        });
    }

    /// When an item's own workflow has ended in a final step of the `done` kind, its work neither merged nor
    /// discarded: the base branch its Finish would merge into, and whether its branch holds work to merge.
    pub(super) fn finish_left(&self, task: &Value) -> Option<(String, bool)> {
        let ended = self.ended_in_flow(task, &mut HashMap::new());
        if ended["category"] != "done" {
            return None;
        }
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .ok()?;
        Some((
            project["base_branch"].as_str().unwrap_or("").to_string(),
            ended["changed"] == json!(true),
        ))
    }

    /// GET /api/notices: the notices not cleared, newest first, each with where it opens and whether what it tells
    /// of still waits; and how many are unread.
    pub fn notices_view(&self) -> R<Value> {
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM notices WHERE cleared_ts = 0 ORDER BY id DESC LIMIT ?1",
                params![MAX_SHOWN],
            )
        })?;
        let unread = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT COUNT(*) AS n FROM notices WHERE cleared_ts = 0 AND read_ts = 0",
                    [],
                )
            })?
            .and_then(|r| r["n"].as_i64())
            .unwrap_or(0);
        let notices: Vec<Value> = rows
            .into_iter()
            .map(|mut n| {
                let task = n["task_id"].as_i64().unwrap_or(0);
                let room = n["room_id"].as_i64().unwrap_or(0);
                n["open"] = json!(if n["kind"] == "news" {
                    "news".to_string()
                } else if room != 0 {
                    format!("team/{room}")
                } else if task != 0 {
                    format!("task-{task}")
                } else {
                    "needs".to_string()
                });
                n["read"] = json!(n["read_ts"].as_i64().unwrap_or(0) != 0);
                // Whether what it tells of still waits for the person: an ask still unanswered, a held message
                // still held. Null where there is nothing to wait for.
                let key = n["key"].as_str().unwrap_or("").to_string();
                n["waiting"] = match (n["kind"].as_str(), key.split_once('-')) {
                    (Some("asks"), Some((_, id))) => json!(self
                        .db(|c| db::one(
                            c,
                            "SELECT state FROM permissions WHERE id = ?1",
                            params![id.parse::<i64>().unwrap_or(0)]
                        ))
                        .ok()
                        .flatten()
                        .is_some_and(|p| p["state"] == "pending")),
                    (Some("held"), Some((_, id))) => json!(self
                        .row("messages", id.parse::<i64>().unwrap_or(0))
                        .is_ok_and(|m| m["state"] == "held")),
                    _ => Value::Null,
                };
                // Where an item a notice told was ready stands now, when that changed what is left for the person:
                // `merged`, `discarded`, or `finish` (its workflow ended in a final step; Finish merges it into
                // `into`). Null otherwise.
                n["now"] = Value::Null;
                if n["kind"] == "ready" && task != 0 {
                    if let Ok(t) = self.row("tasks", task) {
                        match t["state"].as_str() {
                            Some(s @ ("merged" | "discarded")) => n["now"] = json!(s),
                            _ => {
                                if let Some((base, true)) = self.finish_left(&t) {
                                    n["now"] = json!("finish");
                                    n["into"] = json!(base);
                                }
                            }
                        }
                    }
                }
                n
            })
            .collect();
        Ok(json!({"notices": notices, "unread": unread}))
    }

    /// POST /api/notices/read and /clear: `{"ids": [N, ...]}` or `{"all": true}`.
    pub fn notices_mark(&self, body: &Value, what: &str) -> R<Value> {
        let column = match what {
            "read" => "read_ts",
            "clear" => "cleared_ts",
            _ => return Err(no(404, "a notice is read or cleared")),
        };
        let at = now();
        if body["all"] == json!(true) {
            self.db(|c| {
                db::exec(
                    c,
                    &format!("UPDATE notices SET {column} = ?1 WHERE {column} = 0"),
                    params![at],
                )
            })?;
        } else {
            let ids = body["ids"].as_array().ok_or_else(|| {
                no(
                    400,
                    "say which notices: {\"ids\": [N, ...]} or {\"all\": true}",
                )
            })?;
            for id in ids {
                let id = id
                    .as_i64()
                    .ok_or_else(|| no(400, "a notice is named by its number"))?;
                self.db(|c| {
                    db::exec(
                        c,
                        &format!("UPDATE notices SET {column} = ?1 WHERE id = ?2 AND {column} = 0"),
                        params![at, id],
                    )
                })?;
            }
        }
        self.emit(0, 0, "notice", json!({"marked": what}));
        self.notices_view()
    }
}

/// A path inside a session's work copy, as the agent names it, from the work copy's top: the long folder in front
/// of it is the sandbox's and says nothing to a reader (the page's `local` does the same).
fn local_paths(home: &Path, text: &str) -> String {
    let top = format!("{}/sessions/s", home.display());
    let (mut out, mut rest) = (String::new(), text);
    while let Some(at) = rest.find(&top) {
        out.push_str(&rest[..at]);
        let after = &rest[at + top.len()..];
        let digits = after.chars().take_while(char::is_ascii_digit).count();
        match after[digits..].strip_prefix("/work") {
            Some(tail) if digits > 0 && tail.starts_with('/') => rest = &tail[1..],
            // The work copy's top itself.
            Some(tail) if digits > 0 && (tail.is_empty() || tail.starts_with([' ', '\n'])) => {
                out.push('.');
                rest = tail;
            }
            _ => {
                out.push_str(&top);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ask_names_a_file_from_its_work_copys_top_not_the_sandboxs_folder() {
        let home = Path::new("/opt/a/data");
        assert_eq!(
            local_paths(home, "/opt/a/data/sessions/s1/work/notes.py"),
            "notes.py"
        );
        assert_eq!(
            local_paths(
                home,
                "cat /opt/a/data/sessions/s12/work/src/a.rs > /opt/a/data/sessions/s12/work/b.txt"
            ),
            "cat src/a.rs > b.txt"
        );
        assert_eq!(local_paths(home, "ls /opt/a/data/sessions/s3/work"), "ls .");
        // Not a work copy: left as it is.
        for kept in [
            "/opt/a/data/sessions/s1/home/x",
            "/opt/a/data/sessions/sx/work/y",
            "/opt/a/data/sessions/s1/workshop",
        ] {
            assert_eq!(local_paths(home, kept), kept);
        }
    }
}
