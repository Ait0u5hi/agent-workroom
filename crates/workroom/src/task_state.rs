//! The state Workroom keeps for a task (the `state` column of `tasks`), as one type.
//!
//! A task is `new` until its first turn starts, `working` while an agent's turn runs, `idle` when the turn has ended
//! and the work waits for the person, and `merged` or `discarded` once it is closed. These words are what the
//! database stores and the API sends; they do not change. The page says them in its own words (`STATE_WORDS` in
//! web-app/src/lib/words.ts), for these five and no others: a test below holds the two together.

use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TaskState {
    New,
    Working,
    Idle,
    Merged,
    Discarded,
}

impl TaskState {
    pub const ALL: [TaskState; 5] = [
        TaskState::New,
        TaskState::Working,
        TaskState::Idle,
        TaskState::Merged,
        TaskState::Discarded,
    ];

    /// The word stored and sent.
    pub const fn as_str(self) -> &'static str {
        match self {
            TaskState::New => "new",
            TaskState::Working => "working",
            TaskState::Idle => "idle",
            TaskState::Merged => "merged",
            TaskState::Discarded => "discarded",
        }
    }

    pub fn parse(word: &str) -> Option<TaskState> {
        Self::ALL.into_iter().find(|s| s.as_str() == word)
    }

    /// The state of a task row (`task["state"]`), when it is one of these.
    pub fn of(task: &Value) -> Option<TaskState> {
        task["state"].as_str().and_then(Self::parse)
    }

    /// Merged or discarded: nothing more runs on it until it is reopened.
    pub fn closed(self) -> bool {
        matches!(self, TaskState::Merged | TaskState::Discarded)
    }

    /// Whether a task row is closed (merged or discarded).
    pub fn is_closed(task: &Value) -> bool {
        Self::of(task).is_some_and(Self::closed)
    }

    /// The step of the built-in workflow a task in this state is in: one never started is to do, a merged one is
    /// done, a discarded one is stopped, and everything between (an agent at work, work that waits for the person)
    /// is doing. The database's move of tasks from before workflows (db.rs) says the same, and is tested against this.
    pub const fn step(self) -> &'static str {
        match self {
            TaskState::New => "todo",
            TaskState::Merged => "done",
            TaskState::Discarded => "stopped",
            TaskState::Working | TaskState::Idle => "doing",
        }
    }
}

impl PartialEq<TaskState> for Value {
    fn eq(&self, other: &TaskState) -> bool {
        self.as_str() == Some(other.as_str())
    }
}

impl PartialEq<TaskState> for &str {
    fn eq(&self, other: &TaskState) -> bool {
        *self == other.as_str()
    }
}

impl PartialEq<TaskState> for String {
    fn eq(&self, other: &TaskState) -> bool {
        self == other.as_str()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_state_reads_back_as_itself_and_nothing_else_reads() {
        for s in TaskState::ALL {
            assert_eq!(TaskState::parse(s.as_str()), Some(s));
            assert!(json!({"state": s.as_str()})["state"] == s);
        }
        // The states an earlier version kept are no state now (the database moves them to idle).
        for word in ["reviewing", "reviewed", "", "Idle"] {
            assert_eq!(TaskState::parse(word), None, "{word:?}");
        }
        assert!(
            TaskState::is_closed(&json!({"state": "merged"}))
                && TaskState::is_closed(&json!({"state": "discarded"}))
        );
        assert!(
            !TaskState::is_closed(&json!({"state": "idle"})) && !TaskState::is_closed(&json!({}))
        );
    }

    /// The page names each state in words, and names these five alone.
    #[test]
    fn the_page_has_words_for_each_state_and_no_other() {
        let words = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("web-app/src/lib/words.ts"),
        )
        .unwrap();
        let line = words
            .lines()
            .find(|l| l.starts_with("export const TASK_STATES"))
            .expect("words.ts has TASK_STATES");
        let listed: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
        let ours: Vec<&str> = TaskState::ALL.iter().map(|s| s.as_str()).collect();
        assert_eq!(listed, ours, "TASK_STATES in words.ts");
        let line = words
            .lines()
            .find(|l| l.starts_with("export const STATE_WORDS"))
            .expect("words.ts has STATE_WORDS");
        for s in ours {
            assert!(
                line.contains(&format!(" {s}: [")),
                "STATE_WORDS in words.ts has no words for {s}"
            );
        }
    }
}
