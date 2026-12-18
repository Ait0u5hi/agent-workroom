//! Workroom's own tables in `HOME/workroom.db` (the record's anchor copy lives in the same file, through the crate `store`).
//! Rows are handed to the rest of the program as JSON objects, one key per column, or, for the tables read most
//! often (`tasks`, `turns`), as typed rows (`rows.rs`, [`typed_one`]) whose columns are named once.

use std::path::Path;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Params};
use serde_json::{json, Map, Value};

/// The meter (`meter`: one row a turn, with what its program reported; a number it did not report is NULL, not 0)
/// and what budgets keep beside it (`budget_marks`: a warning already given in a period; `budget_allowed`: turns a
/// person let through past a limit) are described in `budgets/`. A database from before gets them empty: turns
/// that ran before the meter are not in it.
///
/// Earlier versions kept the decisions agents reported in three more tables (`decisions`, `decision_reversals`,
/// `decision_levels`) and a column `projects.decision_areas`. This version makes none of them and reads none: a
/// database that has them keeps them, with every row, untouched (`migrate` does not name them).
///
/// `workflow_files` holds the SHA-256 of each workflow file as Workroom last saw it, so that a file changed by hand
/// is noticed and written to the record once. `hook_seen` holds the `webhook-id` of each request a hook took, for
/// as long as a request of that time would still be taken, so that the same request makes one item.
/// `messages` holds what agents sent one another (`engine::messages`): who sent it, from which turn, to which item,
/// its text, whether it asks for an answer, the chain of wakes it is part of and how far along it, and what became
/// of it (`waiting`, `delivered`, `held`, `dropped`). `message_turns` holds, for a turn that was given a message,
/// the chain and the furthest hop it was given, so that a message the turn sends goes one hop further.
/// `account_rest` holds each account that reached its usage limit and until when it rests; `resume_after_limit` the
/// turn that limit cut, to start again once it resets (`engine::rest`).
/// `rooms` holds the team chats (`engine::rooms`): each one's name and organization, who is in line to answer
/// (`queue`, task ids as JSON), who answers now and in which turn, and how many answers the person's last message
/// may still set off. `room_members` holds each agent of a room with its quick chat and the last line it was shown;
/// `room_lines` what was said in it, by the person, an agent or Workroom. `notices` holds what the page's bell
/// lists (`engine::notices`): each once by its key, with when the person read and cleared it. `news_told` holds
/// the entries of What's new already told (`engine::news`).
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS messages (id INTEGER PRIMARY KEY, from_task INTEGER NOT NULL, from_turn INTEGER NOT NULL,
  from_actor TEXT NOT NULL, from_name TEXT NOT NULL, to_task INTEGER NOT NULL, text TEXT NOT NULL,
  needs_reply INTEGER NOT NULL DEFAULT 0, reply_to INTEGER NOT NULL DEFAULT 0, chain INTEGER NOT NULL DEFAULT 0,
  hop INTEGER NOT NULL DEFAULT 0, state TEXT NOT NULL, why TEXT NOT NULL DEFAULT '', created_ts INTEGER NOT NULL,
  delivered_turn INTEGER NOT NULL DEFAULT 0, delivered_ts INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS messages_to ON messages (to_task, id);
CREATE INDEX IF NOT EXISTS messages_from ON messages (from_task, id);
CREATE TABLE IF NOT EXISTS rooms (id INTEGER PRIMARY KEY, name TEXT NOT NULL, org TEXT NOT NULL,
  created_ts INTEGER NOT NULL, queue TEXT NOT NULL DEFAULT '[]', current INTEGER NOT NULL DEFAULT 0,
  turn INTEGER NOT NULL DEFAULT 0, turns_left INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS room_members (room_id INTEGER NOT NULL, task_id INTEGER NOT NULL, agent TEXT NOT NULL,
  name TEXT NOT NULL, pos INTEGER NOT NULL, seen INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (room_id, task_id));
CREATE TABLE IF NOT EXISTS room_lines (id INTEGER PRIMARY KEY, room_id INTEGER NOT NULL, who TEXT NOT NULL,
  task_id INTEGER NOT NULL DEFAULT 0, text TEXT NOT NULL, extra TEXT NOT NULL DEFAULT '{}', ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS room_lines_room ON room_lines (room_id, id);
CREATE TABLE IF NOT EXISTS notices (id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE, kind TEXT NOT NULL,
  task_id INTEGER NOT NULL DEFAULT 0, room_id INTEGER NOT NULL DEFAULT 0, title TEXT NOT NULL,
  body TEXT NOT NULL DEFAULT '', ts INTEGER NOT NULL, read_ts INTEGER NOT NULL DEFAULT 0,
  cleared_ts INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS notices_task ON notices (task_id);
CREATE TABLE IF NOT EXISTS news_told (id TEXT PRIMARY KEY, ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS message_turns (turn_id INTEGER PRIMARY KEY, chain INTEGER NOT NULL, hop INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS projects (id INTEGER PRIMARY KEY, name TEXT NOT NULL, path TEXT NOT NULL UNIQUE,
  base_branch TEXT NOT NULL, created_ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS tasks (id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL, title TEXT NOT NULL,
  prompt TEXT NOT NULL, state TEXT NOT NULL, note TEXT NOT NULL DEFAULT '', branch TEXT NOT NULL DEFAULT '',
  worktree TEXT NOT NULL DEFAULT '', base_sha TEXT NOT NULL DEFAULT '', model TEXT NOT NULL DEFAULT '',
  mode TEXT NOT NULL DEFAULT 'ask', merge_sha TEXT NOT NULL DEFAULT '', created_ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS tasks_state ON tasks (state, id);
CREATE INDEX IF NOT EXISTS tasks_project ON tasks (project_id);
CREATE TABLE IF NOT EXISTS sessions (id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL, role TEXT NOT NULL,
  agent TEXT NOT NULL, agent_session TEXT NOT NULL DEFAULT '', state TEXT NOT NULL, verdict TEXT NOT NULL DEFAULT '',
  summary TEXT NOT NULL DEFAULT '', cost_usd REAL NOT NULL DEFAULT 0, created_ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS sessions_task ON sessions (task_id, id);
CREATE TABLE IF NOT EXISTS turns (id INTEGER PRIMARY KEY, session_id INTEGER NOT NULL, prompt TEXT NOT NULL,
  state TEXT NOT NULL, unit TEXT NOT NULL DEFAULT '', outcome TEXT NOT NULL DEFAULT '', commit_sha TEXT NOT NULL DEFAULT '',
  cost_usd REAL NOT NULL DEFAULT 0, started_ts INTEGER NOT NULL, ended_ts INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS turns_session ON turns (session_id, id);
CREATE TABLE IF NOT EXISTS events (id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, task_id INTEGER NOT NULL,
  session_id INTEGER NOT NULL, kind TEXT NOT NULL, data TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS events_task ON events (task_id, id);
CREATE INDEX IF NOT EXISTS events_kind_task ON events (kind, task_id, id);
CREATE TABLE IF NOT EXISTS frames (id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, session_id INTEGER NOT NULL,
  turn_id INTEGER NOT NULL, dir TEXT NOT NULL, body TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS frames_ts ON frames (ts);
CREATE TABLE IF NOT EXISTS permissions (id INTEGER PRIMARY KEY, session_id INTEGER NOT NULL, task_id INTEGER NOT NULL,
  turn_id INTEGER NOT NULL, request_id TEXT NOT NULL, tool TEXT NOT NULL, input TEXT NOT NULL, state TEXT NOT NULL,
  answer TEXT NOT NULL DEFAULT '', asked_ts INTEGER NOT NULL, answered_ts INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS permissions_task_state ON permissions (task_id, state, id);
CREATE INDEX IF NOT EXISTS permissions_turn ON permissions (turn_id, id);
CREATE TABLE IF NOT EXISTS rules (id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL, tool TEXT NOT NULL,
  created_ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS rules_task ON rules (task_id);
CREATE TABLE IF NOT EXISTS project_rules (id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL, tool TEXT NOT NULL,
  prefix TEXT NOT NULL DEFAULT '', created_ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS project_rules_project ON project_rules (project_id);
CREATE TABLE IF NOT EXISTS checks (id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL, head TEXT NOT NULL, command TEXT NOT NULL,
  by TEXT NOT NULL DEFAULT 'workroom', state TEXT NOT NULL, exit_code INTEGER, output TEXT NOT NULL DEFAULT '', why TEXT NOT NULL DEFAULT '',
  started_ts INTEGER NOT NULL, ended_ts INTEGER NOT NULL DEFAULT 0, duration_ms INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS checks_task ON checks (task_id, id);
CREATE TABLE IF NOT EXISTS queued (id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL, text TEXT NOT NULL,
  extra TEXT NOT NULL DEFAULT '', now INTEGER NOT NULL DEFAULT 0, created_ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS queued_task ON queued (task_id, id);
-- the files and images attached to a task's own prompt when it was made, kept as a waiting message keeps its own
-- (`extra`): they go with the prompt whenever an agent is told the task's text in a new conversation
CREATE TABLE IF NOT EXISTS task_attachments (task_id INTEGER PRIMARY KEY, extra TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS workflow_versions (sha TEXT PRIMARY KEY, workflow TEXT NOT NULL, text TEXT NOT NULL,
  parsed TEXT NOT NULL, created_ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS workflow_files (org TEXT NOT NULL, id TEXT NOT NULL, sha TEXT NOT NULL, seen_ts INTEGER NOT NULL,
  PRIMARY KEY (org, id));
CREATE TABLE IF NOT EXISTS mcp_changes (id TEXT PRIMARY KEY, ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS hook_seen (hook TEXT NOT NULL, msg_id TEXT NOT NULL, expires INTEGER NOT NULL,
  task_id INTEGER NOT NULL, PRIMARY KEY (hook, msg_id));
CREATE TABLE IF NOT EXISTS workflow_prompts (sha TEXT PRIMARY KEY, org TEXT NOT NULL, path TEXT NOT NULL, text TEXT NOT NULL,
  created_ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS workflow_kept (task_id INTEGER NOT NULL, kind TEXT NOT NULL, data TEXT NOT NULL, ts INTEGER NOT NULL,
  PRIMARY KEY (task_id, kind));
CREATE TABLE IF NOT EXISTS meter (turn_id INTEGER PRIMARY KEY, started_ts INTEGER NOT NULL, ended_ts INTEGER NOT NULL DEFAULT 0,
  state TEXT NOT NULL DEFAULT 'running', task_id INTEGER NOT NULL, project_id INTEGER NOT NULL DEFAULT 0,
  org TEXT NOT NULL DEFAULT '', account TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL DEFAULT '',
  workflow TEXT NOT NULL DEFAULT '', step TEXT NOT NULL DEFAULT '', by TEXT NOT NULL DEFAULT '', model TEXT NOT NULL DEFAULT '',
  input_tokens INTEGER, output_tokens INTEGER, cache_read_tokens INTEGER, cache_write_tokens INTEGER, cost_usd REAL,
  no_cost TEXT NOT NULL DEFAULT '', no_tokens TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS meter_started ON meter (started_ts);
CREATE TABLE IF NOT EXISTS budget_marks (budget TEXT NOT NULL, period_start INTEGER NOT NULL, kind TEXT NOT NULL,
  key TEXT NOT NULL DEFAULT '', ts INTEGER NOT NULL, PRIMARY KEY (budget, period_start, kind, key));
CREATE TABLE IF NOT EXISTS budget_allowed (id INTEGER PRIMARY KEY, budget TEXT NOT NULL, period_start INTEGER NOT NULL,
  item INTEGER NOT NULL DEFAULT 0, turns INTEGER NOT NULL, used INTEGER NOT NULL DEFAULT 0, ts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS account_rest (account TEXT PRIMARY KEY, until INTEGER NOT NULL, kind TEXT NOT NULL,
  since INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS resume_after_limit (session_id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL,
  at INTEGER NOT NULL, since INTEGER NOT NULL, prompt TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS agent_offers (agent TEXT NOT NULL, program TEXT NOT NULL, args TEXT NOT NULL,
  report TEXT NOT NULL, ts INTEGER NOT NULL, PRIMARY KEY (agent, program, args));
CREATE TABLE IF NOT EXISTS links (id INTEGER PRIMARY KEY, from_task INTEGER NOT NULL, to_task INTEGER NOT NULL,
  kind TEXT NOT NULL, by TEXT NOT NULL, ts INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS links_from ON links (from_task);
CREATE INDEX IF NOT EXISTS links_to ON links (to_task);
CREATE TABLE IF NOT EXISTS requests (id INTEGER PRIMARY KEY, from_task INTEGER NOT NULL, to_task INTEGER NOT NULL,
  from_goal TEXT NOT NULL DEFAULT '', to_goal TEXT NOT NULL, org TEXT NOT NULL, wait INTEGER NOT NULL DEFAULT 1,
  state TEXT NOT NULL, outcome TEXT NOT NULL DEFAULT '', answer TEXT NOT NULL DEFAULT '', ts INTEGER NOT NULL,
  answered_ts INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS requests_to ON requests (to_task);
CREATE TABLE IF NOT EXISTS proposals (id INTEGER PRIMARY KEY, from_task INTEGER NOT NULL, from_turn INTEGER NOT NULL,
  project_id INTEGER NOT NULL, project_named TEXT NOT NULL, title TEXT NOT NULL, prompt TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'open', task_made INTEGER NOT NULL DEFAULT 0, ts INTEGER NOT NULL,
  decided_ts INTEGER NOT NULL DEFAULT 0);
";

/// Rows of `turns` or `sessions` as a reader gets them: a cost that was never reported is `null`, not 0. The
/// column itself cannot hold NULL (it is older than this rule), so the reason beside it (`no_cost`) says it.
pub fn unknown_costs(mut rows: Vec<Value>) -> Vec<Value> {
    for r in rows.iter_mut() {
        let none = r["no_cost"].as_str().is_some_and(|w| !w.is_empty());
        if none && r["cost_usd"].as_f64().unwrap_or(0.0) == 0.0 {
            r["cost_usd"] = Value::Null;
        }
    }
    rows
}

fn err(e: rusqlite::Error) -> String {
    format!("database: {e}")
}

pub fn open(path: &Path) -> Result<Connection, String> {
    let conn = Connection::open(path).map_err(err)?;
    conn.busy_timeout(std::time::Duration::from_millis(5000))
        .map_err(err)?;
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(err)?;
    conn.execute_batch(SCHEMA).map_err(err)?;
    migrate(&conn)?;
    Ok(conn)
}

/// Columns that came after the first build. A database made by an earlier build gets them added.
pub fn migrate(conn: &Connection) -> Result<(), String> {
    let mut cols_by_table: std::collections::HashMap<&str, std::collections::HashSet<String>> =
        std::collections::HashMap::new();
    let mut has_col = |tx: &rusqlite::Transaction<'_>,
                       table: &'static str,
                       column: &str|
     -> Result<bool, String> {
        let cols = match cols_by_table.entry(table) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let names = rows(tx, &format!("PRAGMA table_info({table})"), [])?
                    .into_iter()
                    .filter_map(|r| r["name"].as_str().map(str::to_string))
                    .collect();
                e.insert(names)
            }
        };
        Ok(!cols.insert(column.to_string()))
    };
    let tx = conn.unchecked_transaction().map_err(err)?;
    for (table, column) in [
        // the commit a reviewer of an earlier version was shown. Nothing writes it now; kept so that a database
        // of any age has the same columns
        ("sessions", "reviewed_head"),
        // why the last attempt to bring this session's work out of its sandbox failed, if it did
        ("sessions", "work_pending"),
        // the commit the task's branch is at, as Workroom last left it
        ("tasks", "head_sha"),
        // the command Workroom runs to check a task's work, set by the person; empty is none
        ("projects", "check_command"),
        // folders the check carries in from the task's worktree (ignored ones, such as installed packages), by commas
        ("projects", "check_carry"),
        // a command the check runs first (an install, a build): when it fails the work was not checked
        ("projects", "check_prepare"),
        // when the check runs by itself: empty or `turn`, after each turn that moved the task's commit; `asked`, only
        // when the person asks for it
        ("projects", "check_when"),
        // a command of the person's that Workroom runs in the project folder, outside the sandbox, after a task of the
        // project is finished (merged); empty is none
        ("projects", "after_finish"),
        // what the agent's conversation said it had cost so far, at the end of its last turn; empty is unknown
        ("sessions", "agent_cost"),
        // for a command tool: the words a command must start with for an "always allow" to cover it; empty is all
        ("rules", "prefix"),
        // the kind of agent chosen for the task, by its word; empty is the one its project runs
        ("tasks", "kind"),
        // how hard the agent thinks (an effort or thinking level the agent offers); empty leaves it to the agent
        ("tasks", "effort"),
        // what the task's agent last said it offers (models, thinking levels, modes, slash commands), as JSON
        ("tasks", "agent_report"),
        // the named agent the task was started as, by its file's id; empty is none
        ("tasks", "named_agent"),
        // that named agent's name and instructions as they were when the task was made: what its agent is told
        ("tasks", "agent_name"),
        ("tasks", "agent_notes"),
        // the ids of the tools (MCP servers) that named agent had when the task was made (or when a workflow's step
        // put it on the task), split at commas; empty is none. What each is comes from the settings as they are
        ("tasks", "agent_tools"),
        // what that named agent may do with messages between agents (`messages`: both, send, receive or off) when
        // the task was made or a step put it on the task; empty is both
        ("tasks", "agent_messages"),
        // the organization the task was made in, by its id; empty is the built-in one (a task from before there were)
        ("tasks", "org"),
        // that organization's name and standing notes as they were when the task was made: what its author is told
        ("tasks", "org_name"),
        ("tasks", "org_notes"),
        // the goal of its organization the task is in, by its file's id (`crate::goals`); empty is none. Its name and
        // notes as they were when the task was put in it: what its agent is told
        ("tasks", "goal"),
        ("tasks", "goal_name"),
        ("tasks", "goal_notes"),
        // the goal of the item's organization a proposal asks, by its id: started, it is a request to that goal
        // (`engine::requests`); empty is none. `wait`: "1" when the item that proposed it waits for its answer
        ("proposals", "goal"),
        ("proposals", "wait"),
        // what a project is: empty for a person's own, "chats" for the one Workroom keeps for quick chats
        ("projects", "kind"),
        // the workflow the task is on, by its id, and the SHA-256 of its file as it was when the task was made:
        // the version the task follows, kept in workflow_versions
        ("tasks", "workflow"),
        ("tasks", "workflow_sha"),
        // the step of that workflow the task is in, and how often it has been in each step, as a JSON map
        ("tasks", "step"),
        ("tasks", "visits"),
        // where the task stands in its workflow besides its step, as JSON: whether it waits for the person and why,
        // what the workflow is doing on it now, how many moves the workflow made by itself, and its last actions
        ("tasks", "flow"),
        // the agent the task was made to run as (kind, named agent, model, effort, mode), as JSON, kept the first
        // time a step of its workflow names another: a step that names none runs as this one again
        ("tasks", "own_agent"),
        // what made the task when no person and no other item did: `schedule:ORG/WORKFLOW/ID` or `hook:ID`
        ("tasks", "source"),
        // the team chat an agent's quick chat speaks in, by its id; empty is none (`engine::rooms`)
        ("tasks", "room"),
        // who asked for an update from the base while a turn ran (`person`), to be made when that turn ends
        // (`engine::update_waits`); empty is none
        ("tasks", "update_after"),
        // the commit the task's branch was at when the turn started, and when it had ended (after the turn's own
        // commit, when it made one): an outcome the turn reports is about the second, and is followed only while
        // the branch is still there
        ("turns", "head_start"),
        ("turns", "head_end"),
        // why the turn has no cost, in words, when its program reported none that Workroom keeps (a model server
        // of the person's own, an agent that names no cost); empty when `cost_usd` is what it reported. For a
        // session: the same, of its last turn without one
        ("turns", "no_cost"),
        ("sessions", "no_cost"),
        // of a turn its account's usage limit cut, to start again (`engine::rest`): what was asked first, without
        // the words that start it again around it, who asked it (the record's actor) and who set that off (the
        // record's principal, empty when nothing did)
        ("resume_after_limit", "request"),
        ("resume_after_limit", "by"),
        ("resume_after_limit", "principal"),
    ] {
        if !has_col(&tx, table, column)? {
            tx.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN {column} TEXT NOT NULL DEFAULT ''"
            ))
            .map_err(err)?;
        }
    }
    for (table, column, kind) in [
        // where a waiting message stands among its task's: they go lowest first; 0 for one kept before there was
        ("queued", "pos", "INTEGER NOT NULL DEFAULT 0"),
        // 1 for a waiting message that waits because its item's account rested after its usage limit: it goes once
        // the limit has reset, however the item's last turn ended (`engine::rest`)
        ("queued", "rest", "INTEGER NOT NULL DEFAULT 0"),
        // the project a check ran for
        ("checks", "project_id", "INTEGER NOT NULL DEFAULT 0"),
        // the item that made this one by a create_items action of its workflow; 0 for one a person made
        ("tasks", "parent_id", "INTEGER NOT NULL DEFAULT 0"),
        // 1 for a turn that only read the work (`access: read` on its step): nothing of it is brought back or
        // committed, also when Workroom stopped while it ran
        ("turns", "read_only", "INTEGER NOT NULL DEFAULT 0"),
        // the chain of messages between agents the cut turn was on and how far along (0 when none), and how often
        // its start again was refused
        ("resume_after_limit", "chain", "INTEGER NOT NULL DEFAULT 0"),
        ("resume_after_limit", "hop", "INTEGER NOT NULL DEFAULT 0"),
        ("resume_after_limit", "tries", "INTEGER NOT NULL DEFAULT 0"),
        // the cut turn itself, which never counts as a turn that went on after it (0 in a row from before)
        (
            "resume_after_limit",
            "cut_turn",
            "INTEGER NOT NULL DEFAULT 0",
        ),
    ] {
        if !has_col(&tx, table, column)? {
            tx.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"))
                .map_err(err)?;
        }
    }
    tx.execute_batch("CREATE INDEX IF NOT EXISTS tasks_parent ON tasks (parent_id);")
        .map_err(err)?;
    retired_states(&tx)?;
    workflows(&tx)?;
    tx.commit().map_err(err)
}

/// Earlier versions ran a review of their own, and a task could be `reviewing` (the review's turn was running) or
/// `reviewed` (it had ended with a verdict). This version has neither state: such a task is work that waits for the
/// person, which is `idle`. Only the state's word changes. The review's session, its turns, its verdict and
/// summary, the task's events and the record's entries stay as they were written.
fn retired_states(conn: &Connection) -> Result<(), String> {
    conn.execute(
        "UPDATE tasks SET state = 'idle' WHERE state IN ('reviewing', 'reviewed')",
        [],
    )
    .map_err(err)?;
    Ok(())
}

/// The built-in workflow is kept as a version like any other, and a task from before workflows is on it, in the
/// step its state gives it (`TaskState::step`), with one visit to each step it has been in for certain.
fn workflows(conn: &Connection) -> Result<(), String> {
    use crate::workflows::{builtin, BUILTIN, BUILTIN_TEXT};
    let sha = ledger::hex::sha256_hex(BUILTIN_TEXT);
    conn.execute(
        "INSERT OR IGNORE INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![
            sha,
            BUILTIN,
            BUILTIN_TEXT,
            builtin().json().to_string(),
            ledger::record::now_ts() as i64
        ],
    )
    .map_err(err)?;
    conn.execute(
        "UPDATE tasks SET workflow = ?1, workflow_sha = ?2, \
           step = CASE state WHEN 'new' THEN 'todo' WHEN 'merged' THEN 'done' WHEN 'discarded' THEN 'stopped' ELSE 'doing' END, \
           visits = CASE state WHEN 'new' THEN '{\"todo\":1}' WHEN 'merged' THEN '{\"doing\":1,\"done\":1,\"todo\":1}' \
             WHEN 'discarded' THEN '{\"stopped\":1,\"todo\":1}' ELSE '{\"doing\":1,\"todo\":1}' END \
         WHERE workflow = ''",
        rusqlite::params![BUILTIN, sha],
    )
    .map_err(err)?;
    Ok(())
}

/// Every row of a query, each as an object.
pub fn rows(conn: &Connection, sql: &str, params: impl Params) -> Result<Vec<Value>, String> {
    let mut st = conn.prepare(sql).map_err(err)?;
    let names: Vec<String> = st.column_names().map(|s| s.to_string()).collect();
    let mut found = st.query(params).map_err(err)?;
    let mut out = Vec::new();
    while let Some(row) = found.next().map_err(err)? {
        let mut m = Map::new();
        for (i, name) in names.iter().enumerate() {
            let v = match row.get_ref(i).map_err(err)? {
                ValueRef::Null | ValueRef::Blob(_) => Value::Null,
                ValueRef::Integer(n) => json!(n),
                ValueRef::Real(x) => json!(x),
                ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
            };
            m.insert(name.clone(), v);
        }
        out.push(Value::Object(m));
    }
    Ok(out)
}

/// The first row of a query, read by `from`, a typed row's `from_row` (`rows.rs`): a column `from` names that the
/// query does not give is an error, not a null.
pub fn typed_one<T>(
    conn: &Connection,
    sql: &str,
    params: impl Params,
    from: impl Fn(&rusqlite::Row) -> rusqlite::Result<T>,
) -> Result<Option<T>, String> {
    let mut st = conn.prepare(sql).map_err(err)?;
    let mut found = st.query(params).map_err(err)?;
    match found.next().map_err(err)? {
        Some(row) => from(row).map(Some).map_err(err),
        None => Ok(None),
    }
}

pub fn one(conn: &Connection, sql: &str, params: impl Params) -> Result<Option<Value>, String> {
    Ok(rows(conn, sql, params)?.into_iter().next())
}

pub fn exec(conn: &Connection, sql: &str, params: impl Params) -> Result<usize, String> {
    conn.execute(sql, params).map_err(err)
}

/// Run an insert and give the new row's id.
pub fn insert(conn: &Connection, sql: &str, params: impl Params) -> Result<i64, String> {
    conn.execute(sql, params).map_err(err)?;
    Ok(conn.last_insert_rowid())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    #[test]
    fn rows_come_back_as_objects_with_their_column_names() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        migrate(&conn).unwrap();
        migrate(&conn).unwrap();
        let id = insert(
            &conn,
            "INSERT INTO projects (name, path, base_branch, created_ts) VALUES (?1, ?2, ?3, ?4)",
            params!["p", "/x", "main", 7],
        )
        .unwrap();
        let row = one(&conn, "SELECT * FROM projects WHERE id = ?1", params![id])
            .unwrap()
            .unwrap();
        assert_eq!(row["name"], "p");
        assert_eq!(row["created_ts"], 7);
        assert_eq!(
            one(&conn, "SELECT * FROM projects WHERE id = 99", []).unwrap(),
            None
        );
        exec(&conn, "INSERT INTO sessions (task_id, role, agent, state, created_ts) VALUES (1, 'reviewer', 'a', 'idle', 1)", []).unwrap();
        let s = one(
            &conn,
            "SELECT reviewed_head, work_pending FROM sessions",
            [],
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            s["reviewed_head"], "",
            "the later columns are there, once, with their default"
        );
    }

    #[test]
    fn a_task_from_before_workflows_is_on_the_built_in_one_in_the_step_of_its_state() {
        use crate::task_state::TaskState;
        use crate::workflows::{builtin, BUILTIN_TEXT};
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        // The move's SQL names the states itself: it is held here to TaskState::step, for every state there is.
        let states = TaskState::ALL;
        for state in states {
            exec(
                &conn,
                "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (1, 't', 'p', ?1, 1)",
                params![state.as_str()],
            )
            .unwrap();
        }
        migrate(&conn).unwrap();
        let sha = ledger::hex::sha256_hex(BUILTIN_TEXT);
        let tasks = rows(&conn, "SELECT * FROM tasks ORDER BY id", []).unwrap();
        for (task, state) in tasks.iter().zip(states) {
            let step = state.step();
            assert_eq!(task["workflow"], "simple", "{state:?}");
            assert_eq!(task["workflow_sha"], sha.as_str());
            assert_eq!(task["step"], step, "{state:?}");
            let visits: Value = serde_json::from_str(task["visits"].as_str().unwrap()).unwrap();
            assert_eq!(visits[step], 1, "{state:?}: {visits}");
            assert_eq!(visits["todo"], 1);
        }
        // The version they follow is kept, once, and reads as the built-in workflow.
        let kept = rows(&conn, "SELECT * FROM workflow_versions", []).unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0]["text"], BUILTIN_TEXT);
        let parsed: Value = serde_json::from_str(kept[0]["parsed"].as_str().unwrap()).unwrap();
        assert_eq!(parsed, builtin().json());
        // A second start changes nothing: a task that was moved since stays where it is.
        exec(&conn, "UPDATE tasks SET step = 'done' WHERE id = 1", []).unwrap();
        migrate(&conn).unwrap();
        let first = one(&conn, "SELECT step FROM tasks WHERE id = 1", [])
            .unwrap()
            .unwrap();
        assert_eq!(first["step"], "done");
        assert_eq!(
            rows(&conn, "SELECT * FROM workflow_versions", [])
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn a_task_an_earlier_version_left_under_review_waits_for_the_person_with_its_history_kept() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        for (state, note) in [
            ("reviewing", ""),
            ("reviewed", "review: approve"),
            ("idle", "done"),
            ("merged", "merged"),
        ] {
            exec(
                &conn,
                "INSERT INTO tasks (project_id, title, prompt, state, note, created_ts) VALUES (1, 't', 'p', ?1, ?2, 1)",
                params![state, note],
            )
            .unwrap();
        }
        // What the review of task 2 left: its session with a verdict and a summary, and its events.
        exec(
            &conn,
            "INSERT INTO sessions (task_id, role, agent, state, verdict, summary, created_ts) VALUES (2, 'reviewer', 'a', 'ended', 'approve', 'fine', 1)",
            [],
        )
        .unwrap();
        exec(
            &conn,
            "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (1, 2, 1, 'review', '{\"verdict\":\"approve\"}')",
            [],
        )
        .unwrap();
        // The tables an earlier version kept agents' decisions in, as it made them, with a row each.
        conn.execute_batch(
            "CREATE TABLE decisions (id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL, session_id INTEGER NOT NULL,
               turn_id INTEGER NOT NULL, area TEXT NOT NULL, options TEXT NOT NULL, choice TEXT NOT NULL, reason TEXT NOT NULL,
               reversible INTEGER NOT NULL, ts INTEGER NOT NULL, entry INTEGER NOT NULL DEFAULT 0, tier INTEGER NOT NULL DEFAULT 2);
             CREATE TABLE decision_reversals (decision_id INTEGER PRIMARY KEY, choice TEXT NOT NULL, reason TEXT NOT NULL,
               entry INTEGER NOT NULL, ts INTEGER NOT NULL);
             CREATE TABLE decision_levels (project_id INTEGER NOT NULL, area TEXT NOT NULL, level TEXT NOT NULL DEFAULT 'report',
               quiet_until INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (project_id, area));
             ALTER TABLE projects ADD COLUMN decision_areas TEXT NOT NULL DEFAULT '';
             INSERT INTO projects (name, path, base_branch, created_ts, decision_areas) VALUES ('p', '/x', 'main', 1, 'ci, docs');
             INSERT INTO decisions (task_id, session_id, turn_id, area, options, choice, reason, reversible, ts, entry, tier)
               VALUES (2, 1, 1, 'ci', '[]', 'x', 'y', 1, 1, 7, 2);
             INSERT INTO decision_reversals (decision_id, choice, reason, entry, ts) VALUES (1, 'z', 'w', 8, 2);
             INSERT INTO decision_levels (project_id, area, level) VALUES (1, 'ci', 'alone');",
        )
        .unwrap();
        migrate(&conn).unwrap();
        migrate(&conn).unwrap();
        let tasks = rows(&conn, "SELECT state, note, step FROM tasks ORDER BY id", []).unwrap();
        let got: Vec<(&str, &str, &str)> = tasks
            .iter()
            .map(|t| {
                (
                    t["state"].as_str().unwrap(),
                    t["note"].as_str().unwrap(),
                    t["step"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("idle", "", "doing"),
                ("idle", "review: approve", "doing"),
                ("idle", "done", "doing"),
                ("merged", "merged", "done"),
            ],
            "the two retired states are work that waits for the person; nothing else of the row changes"
        );
        let session = one(
            &conn,
            "SELECT role, state, verdict, summary FROM sessions",
            [],
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            session,
            json!({"role": "reviewer", "state": "ended", "verdict": "approve", "summary": "fine"}),
            "the review's session is kept as it was written"
        );
        let event = one(&conn, "SELECT kind, data FROM events", [])
            .unwrap()
            .unwrap();
        assert_eq!(event["kind"], "review");
        // The decisions an earlier version kept are not read any more, and not removed: every row is as it was.
        let kept = one(
            &conn,
            "SELECT d.area, d.choice, d.entry, r.choice AS instead, l.level, p.decision_areas FROM decisions d \
             JOIN decision_reversals r ON r.decision_id = d.id JOIN decision_levels l ON l.area = d.area \
             JOIN projects p ON p.id = l.project_id",
            [],
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            kept,
            json!({"area": "ci", "choice": "x", "entry": 7, "instead": "z", "level": "alone", "decision_areas": "ci, docs"})
        );
        // A database made by this version has none of them.
        let fresh = Connection::open_in_memory().unwrap();
        fresh.execute_batch(SCHEMA).unwrap();
        migrate(&fresh).unwrap();
        let tables = rows(
            &fresh,
            "SELECT name FROM sqlite_master WHERE name LIKE 'decision%'",
            [],
        )
        .unwrap();
        assert_eq!(tables, Vec::<Value>::new());
    }

    #[test]
    fn hot_query_indexes_exist_after_migrate() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        migrate(&conn).unwrap();
        migrate(&conn).unwrap();
        let have: std::collections::HashSet<String> = rows(
            &conn,
            "SELECT name FROM sqlite_master WHERE type = 'index'",
            [],
        )
        .unwrap()
        .into_iter()
        .filter_map(|r| r["name"].as_str().map(str::to_string))
        .collect();
        for idx in [
            "notices_task",
            "tasks_state",
            "tasks_project",
            "tasks_parent",
            "sessions_task",
            "turns_session",
            "events_task",
            "events_kind_task",
            "frames_ts",
            "permissions_task_state",
            "permissions_turn",
            "rules_task",
            "project_rules_project",
        ] {
            assert!(have.contains(idx), "missing index {idx}");
        }
    }
}
