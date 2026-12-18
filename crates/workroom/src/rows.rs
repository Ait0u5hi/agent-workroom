//! Typed rows of the tables read most often: `tasks` and `turns`. A row read as a JSON object (`db::rows`) gives
//! null for a column whose name is written wrong, and the code reading it goes on as if the column were empty. A
//! row read here names each column once, as a field: a name the table does not have is an error at the read, and
//! a field the code names wrong does not compile.
//!
//! Each struct holds every column of its table (the tests hold it to the schema), so `SELECT *` reads into it.
//! What the page is sent is not read through these: the API still answers with the rows as JSON objects.

use rusqlite::Row;

/// A struct with one field per column, each read by its own name, and the list of those names.
macro_rules! row_struct {
    ($(#[$meta:meta])* $name:ident { $($(#[$field_meta:meta])* $field:ident: $ty:ty,)* }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq)]
        pub struct $name {
            $($(#[$field_meta])* pub $field: $ty,)*
        }

        impl $name {
            /// The columns read, by name, in the order of the fields.
            #[allow(dead_code)]
            pub const COLUMNS: &'static [&'static str] = &[$(stringify!($field)),*];

            /// Read a row that has every column of [`Self::COLUMNS`]. A column it lacks, or one of another type, is
            /// an error, never a default.
            pub fn from_row(row: &Row) -> rusqlite::Result<$name> {
                Ok($name {
                    $($field: row.get(stringify!($field))?,)*
                })
            }
        }
    };
}

row_struct! {
    /// A row of `tasks`: an item of work. The columns from `id` to `created_ts` are the table's first ones; the rest
    /// came later (`db::migrate`), each with its default.
    #[allow(dead_code)]
    Task {
        id: i64,
        project_id: i64,
        title: String,
        prompt: String,
        state: String,
        note: String,
        branch: String,
        worktree: String,
        base_sha: String,
        model: String,
        mode: String,
        merge_sha: String,
        created_ts: i64,
        head_sha: String,
        kind: String,
        effort: String,
        agent_report: String,
        named_agent: String,
        agent_name: String,
        agent_notes: String,
        agent_tools: String,
        agent_messages: String,
        org: String,
        org_name: String,
        org_notes: String,
        goal: String,
        goal_name: String,
        goal_notes: String,
        workflow: String,
        workflow_sha: String,
        step: String,
        visits: String,
        flow: String,
        own_agent: String,
        source: String,
        room: String,
        update_after: String,
        parent_id: i64,
    }
}

row_struct! {
    /// A row of `turns`: one turn of an agent in a session.
    #[allow(dead_code)]
    Turn {
        id: i64,
        session_id: i64,
        prompt: String,
        state: String,
        unit: String,
        outcome: String,
        commit_sha: String,
        /// As the column holds it: 0 also for a cost that was never reported, which `no_cost` then says
        /// (`db::unknown_costs` makes that a null for a reader of JSON).
        cost_usd: f64,
        started_ts: i64,
        ended_ts: i64,
        head_start: String,
        head_end: String,
        no_cost: String,
        read_only: i64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use rusqlite::{params, Connection};

    fn fresh() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(db::SCHEMA).unwrap();
        db::migrate(&conn).unwrap();
        conn
    }

    fn columns(conn: &Connection, table: &str) -> Vec<String> {
        db::rows(conn, &format!("PRAGMA table_info({table})"), [])
            .unwrap()
            .iter()
            .map(|r| r["name"].as_str().unwrap().to_string())
            .collect()
    }

    /// Each struct names every column of its table, by the table's own names, and no other: a field renamed in the
    /// struct but not in the schema (or a column added to the schema and not to the struct) fails here.
    #[test]
    fn each_struct_names_the_columns_of_its_table_and_no_other() {
        let conn = fresh();
        for (table, named) in [("tasks", Task::COLUMNS), ("turns", Turn::COLUMNS)] {
            let mut have = columns(&conn, table);
            let mut named: Vec<String> = named.iter().map(|s| s.to_string()).collect();
            have.sort();
            named.sort();
            assert_eq!(
                named, have,
                "the struct of {table} and the schema name other columns"
            );
        }
    }

    #[test]
    fn a_row_reads_with_its_values_and_its_defaults() {
        let conn = fresh();
        let task = db::insert(
            &conn,
            "INSERT INTO tasks (project_id, title, prompt, state, created_ts, parent_id) VALUES (3, 't', 'p', 'new', 9, 2)",
            [],
        )
        .unwrap();
        let t = db::typed_one(
            &conn,
            "SELECT * FROM tasks WHERE id = ?1",
            params![task],
            Task::from_row,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            (t.id, t.project_id, t.parent_id, t.created_ts),
            (task, 3, 2, 9)
        );
        assert_eq!(
            (t.title.as_str(), t.state.as_str(), t.mode.as_str()),
            ("t", "new", "ask")
        );
        assert_eq!(t.head_sha, "", "a later column reads as its default");
        let turn = db::insert(
            &conn,
            "INSERT INTO turns (session_id, prompt, state, started_ts, read_only) VALUES (5, 'go', 'running', 4, 1)",
            [],
        )
        .unwrap();
        let u = db::typed_one(
            &conn,
            "SELECT * FROM turns WHERE id = ?1",
            params![turn],
            Turn::from_row,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            (u.session_id, u.state.as_str(), u.read_only, u.cost_usd),
            (5, "running", 1, 0.0)
        );
        assert_eq!(
            db::typed_one(
                &conn,
                "SELECT * FROM turns WHERE id = 99",
                [],
                Turn::from_row
            )
            .unwrap(),
            None
        );
    }

    /// The point of the structs: where a JSON row gives null for a column name written wrong, a typed read refuses.
    #[test]
    fn a_column_the_row_does_not_have_is_an_error_not_an_empty_value() {
        let conn = fresh();
        db::exec(
            &conn,
            "INSERT INTO turns (session_id, prompt, state, started_ts) VALUES (1, 'p', 'done', 1)",
            [],
        )
        .unwrap();
        // As a JSON row, a name written wrong reads as null, and nothing says so.
        let row = db::one(&conn, "SELECT * FROM turns", []).unwrap().unwrap();
        assert_eq!(row["read_onyl"], serde_json::Value::Null);
        // A row that lacks a column the struct names (here, one renamed in the query) is refused, with its name.
        let said = db::typed_one(
            &conn,
            "SELECT id, session_id, prompt, state, unit, outcome, commit_sha, cost_usd, started_ts, ended_ts, \
             head_start, head_end, no_cost, read_only AS read_onyl FROM turns",
            [],
            Turn::from_row,
        )
        .unwrap_err();
        assert!(said.contains("read_only"), "{said}");
        // And a column of another type is refused, not read as a default.
        let said = db::typed_one(
            &conn,
            "SELECT 'x' AS id, session_id, prompt, state, unit, outcome, commit_sha, cost_usd, started_ts, ended_ts, \
             head_start, head_end, no_cost, read_only FROM turns",
            [],
            Turn::from_row,
        )
        .unwrap_err();
        assert!(said.contains("id") || said.contains("Invalid"), "{said}");
    }
}
