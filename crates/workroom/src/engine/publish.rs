//! Push a task's branch, or open a draft pull request for it: for a project whose remote takes changes by pull request,
//! where Finish (a merge on this machine) is not how work lands.
//!
//! These are the person's own commands, run on this machine outside the sandbox, so they are held to the rules for
//! anything that runs outside it:
//!
//! - **Shown before it runs.** `GET /api/tasks/N/publish` gives the exact command lines; the page shows them in its
//!   confirm, and `POST` must send back the lines it showed. Lines that are not what would run now (the remote or the
//!   title changed meanwhile) are refused, so what runs is always what was read.
//! - **Started by the person's click only.** Nothing else starts them: no workflow action, no tool of an agent's. An
//!   agent cannot reach the page's API at all (its network is the proxy, which refuses this page's port).
//! - **Written to the record**, with the command, how it ended and the end of what it printed (`task.push`,
//!   `task.draft_pr`).
//!
//! They run in the project folder, as the person would type them there: git and gh with the person's own sign-in
//! (their settings, SSH agent, credential helper, gh's login) and the person's own git hooks, since a hook that checks
//! a push before it goes (a pre-push check) is the person's protection and is not gone around. Never in the task's
//! worktree: a hooks folder named by a path inside the repository would then be read from the agent's files. Nothing
//! asks a question (a sign-in that needs one fails instead), and a run is ended after [`RUN_TIME`].

use super::*;

/// How long a push (with the person's pre-push hooks) or `gh pr create` may run before it is ended.
const RUN_TIME: Duration = Duration::from_secs(600);

/// The tasks whose push or pull request is under way: one at a time for a task.
fn busy() -> &'static Mutex<HashSet<i64>> {
    static BUSY: std::sync::OnceLock<Mutex<HashSet<i64>>> = std::sync::OnceLock::new();
    BUSY.get_or_init(|| Mutex::new(HashSet::new()))
}

/// What a push or a draft pull request of one task would run: the folder, and each command's words.
struct Plan {
    dir: PathBuf,
    remote: String,
    url: String,
    branch: String,
    base: String,
    push: Vec<String>,
    pr: Option<Vec<String>>,
}

/// A command as the page shows it and the person reads it: each word quoted for a shell where it needs to be.
fn line(words: &[String]) -> String {
    words
        .iter()
        .map(|w| worktree::shell_word(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A branch or base name that git or gh could take for something else.
fn plain(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('-') && !name.chars().any(char::is_control)
}

/// The words of a draft pull request's body: where it came from.
fn pr_body(task_id: i64) -> String {
    format!("Opened from Workroom task T{task_id}, as a draft. Read the change, then mark it ready for review.")
}

impl Engine {
    fn publish_plan(&self, task_id: i64) -> R<Plan> {
        self.not_for_a_chat(task_id, "push")?;
        let task = self.row("tasks", task_id)?;
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let dir = PathBuf::from(project["path"].as_str().unwrap_or(""));
        let base = project["base_branch"].as_str().unwrap_or("").to_string();
        let branch = task["branch"].as_str().unwrap_or("").to_string();
        if branch.is_empty() || !worktree::branch_exists(&dir, &branch) {
            return Err(no(
                409,
                "this task has no branch in the project to push: start it first, or it was finished and its branch removed",
            ));
        }
        if !plain(&branch) || !plain(&base) {
            return Err(no(409, "the branch's name cannot be pushed safely"));
        }
        let Some((remote, url)) = worktree::push_remote(&dir, &base) else {
            return Err(no(
                409,
                format!("this project has no remote to push to: its {base} follows none, and it has no origin"),
            ));
        };
        let push: Vec<String> = ["git", "push", &remote, &branch]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let title = task["title"].as_str().unwrap_or("").trim();
        let title = if title.is_empty() {
            format!("Workroom task T{task_id}")
        } else {
            title.to_string()
        };
        let pr = entry::find_program("gh").map(|_| {
            [
                "gh", "pr", "create", "--draft", "--base", &base, "--head", &branch, "--title",
                &title, "--body",
            ]
            .iter()
            .map(|s| s.to_string())
            .chain([pr_body(task_id)])
            .collect()
        });
        Ok(Plan {
            dir,
            remote,
            url,
            branch,
            base,
            push,
            pr,
        })
    }

    /// What Push branch and Open draft PR would run for a task, for the page to show before the person decides.
    /// A task that cannot be pushed (no remote, no branch yet) is answered `offered: false` with why, not refused: the
    /// page asks for every task it shows, and a refusal would be an error in the browser's console.
    pub fn publish_view(&self, task_id: i64) -> R<Value> {
        let p = match self.publish_plan(task_id) {
            Ok(p) => p,
            Err(e) if e.status == 409 => return Ok(json!({"offered": false, "why": e.text})),
            Err(e) => return Err(e),
        };
        Ok(json!({
            "offered": true,
            "dir": p.dir.to_string_lossy(),
            "remote": p.remote,
            "url": p.url,
            "branch": p.branch,
            "base": p.base,
            "push": [line(&p.push)],
            "draft_pr": p.pr.as_ref().map(|pr| vec![line(&p.push), line(pr)]),
            "no_gh": p.pr.is_none().then_some("gh, GitHub's command-line program, is not on this machine's PATH: install it and sign in with gh auth login to open pull requests from here."),
        }))
    }

    /// Run what the person read and pressed: `action` is `push` or `draft_pr`, `shown` the command lines the page
    /// showed. Runs on a thread of its own; the task's conversation says when it is under way and how it ended.
    pub fn publish(&self, task_id: i64, body: &Value) -> R<Value> {
        let action = body["action"].as_str().unwrap_or("");
        let p = self.publish_plan(task_id)?;
        let commands: Vec<Vec<String>> = match action {
            "push" => vec![p.push.clone()],
            "draft_pr" => match &p.pr {
                Some(pr) => vec![p.push.clone(), pr.clone()],
                None => return Err(no(
                    409,
                    "gh is not on this machine's PATH, so no pull request can be opened from here",
                )),
            },
            _ => return Err(no(400, "`action` must be push or draft_pr")),
        };
        let lines: Vec<String> = commands.iter().map(|c| line(c)).collect();
        let shown: Vec<String> = body["shown"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if shown != lines {
            return Err(no(
                409,
                "Not run: the commands are not the ones you were shown any more. Look at them again, then run them.",
            ));
        }
        if self.running_session(task_id)?.is_some() {
            return Err(no(
                409,
                "a turn is running in this task; wait for it or stop it first",
            ));
        }
        if !lock(busy()).insert(task_id) {
            return Err(no(409, "a push of this task is already under way"));
        }
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            lock(busy()).remove(&task_id);
            return Err(no(500, "Workroom is stopping"));
        };
        let what = if action == "push" {
            format!("Pushing {} to {}…", p.branch, p.remote)
        } else {
            format!(
                "Pushing {} to {} and opening a draft pull request into {}…",
                p.branch, p.remote, p.base
            )
        };
        self.emit(task_id, 0, "note", json!({"text": what}));
        let action = action.to_string();
        std::thread::spawn(move || {
            me.publish_now(task_id, &action, &p, &commands);
            lock(busy()).remove(&task_id);
        });
        Ok(json!({"started": true, "commands": lines}))
    }

    fn publish_now(&self, task_id: i64, action: &str, p: &Plan, commands: &[Vec<String>]) {
        let mut said = String::new();
        let mut ended: Option<i32> = Some(0);
        let mut why = String::new();
        let mut ran = Vec::new();
        for c in commands {
            ran.push(line(c));
            let env = [
                ("GIT_TERMINAL_PROMPT", "0".to_string()),
                ("GCM_INTERACTIVE", "never".to_string()),
                ("GH_PROMPT_DISABLED", "1".to_string()),
                ("GH_NO_UPDATE_NOTIFIER", "1".to_string()),
            ];
            let args: Vec<&str> = c[1..].iter().map(String::as_str).collect();
            match crate::ask::ask(Path::new(&c[0]), &args, RUN_TIME, &env, Some(&p.dir)) {
                Ok(out) => {
                    let text = format!("{}{}", out.stdout, out.stderr);
                    said.push_str(text.trim());
                    said.push('\n');
                    ended = out.status.code();
                    if !out.status.success() {
                        why = format!(
                            "{} ended with {}",
                            c[0],
                            ended.map_or("a signal".to_string(), |n| n.to_string())
                        );
                        break;
                    }
                }
                Err(e) => {
                    ended = None;
                    why = format!("{} could not run: {e}", c[0]);
                    break;
                }
            }
        }
        let said = clip_ends(&redact(said.trim()), 4000);
        let ok = why.is_empty();
        // gh prints the new pull request's address last.
        let pr_url = said
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| l.starts_with("https://") && !l.contains(char::is_whitespace))
            .unwrap_or("")
            .to_string();
        let detail = json!({"branch": p.branch, "remote": p.remote, "url": p.url, "into": p.base, "commands": ran, "dir": p.dir.to_string_lossy(),
                "result": if ok { "done" } else { "failed" }, "exit_code": ended, "why": why, "output": said, "pr": pr_url});
        if action == "push" {
            self.note(task_id, "person", "task.push", detail);
        } else {
            self.note(task_id, "person", "task.draft_pr", detail);
        }
        let text = match (ok, action) {
            (true, "push") => format!("Pushed {} to {} ({}).", p.branch, p.remote, p.url),
            (true, _) if !pr_url.is_empty() => format!(
                "Pushed {} and opened a draft pull request into {}: {pr_url}",
                p.branch, p.base
            ),
            (true, _) => format!(
                "Pushed {} and opened a draft pull request into {}.",
                p.branch, p.base
            ),
            (false, _) => format!("Not done: {why}. What it said:\n{said}"),
        };
        self.emit(task_id, 0, "note", json!({"text": text, "warn": !ok}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_shown_with_its_words_quoted_where_a_shell_needs_it() {
        let words: Vec<String> = [
            "gh",
            "pr",
            "create",
            "--title",
            "Fix the 'odd' case",
            "--body",
            "a; b",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            line(&words),
            r"gh pr create --title 'Fix the '\''odd'\'' case' --body 'a; b'"
        );
        assert!(!plain("-x") && !plain("") && !plain("a\nb") && plain("wr/t5"));
    }
}
