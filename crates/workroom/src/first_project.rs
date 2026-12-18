//! The checks a folder gets before it becomes a project: what a task's copy will hold, and what will go wrong in it
//! before it does. They read the folder and change nothing.
//!
//! The checks of it as a git repository (the commit a task starts from, what is not committed, what the ignore rules
//! leave out) are all in `repository`. A folder git does not track yet gets `untracked` in its place: what a first
//! commit of it would take, since adding it starts tracking it (each task's copy is made with git, whatever the work
//! is).
//!
//! What they do not do: say which programs or packages the project's work needs, or whether an agent can reach them.
//! That is the person's to know and to set (`agent.tools`, `agent.egress`). For the kinds of project it knows, the
//! page adds what this machine has of their usual tools and package caches that agents are not shown yet
//! (`sandbox_tools`), with the setting that shows them.

use std::path::Path;

use crate::checks::{check, Check, Status};

/// What a task's copy starts from, seen from a kind of project: the files that say it is one, the build output a task
/// would commit unless it is ignored, and where its packages are installed.
struct Kind {
    name: &'static str,
    /// A file at the top of the folder that says it is this kind; `*.py` means any file with that ending.
    markers: &'static [&'static str],
    /// Folders its tools write and nobody means to commit, as `.gitignore` lines.
    output: &'static [&'static str],
    /// Where its packages are usually installed: ignored, so in no commit and not in a check unless carried in.
    installed: &'static [&'static str],
}

const KINDS: [Kind; 5] = [
    Kind {
        name: "Python",
        markers: &["pyproject.toml", "setup.py", "requirements.txt", "*.py"],
        output: &["__pycache__/"],
        installed: &[".venv"],
    },
    Kind {
        name: "Node.js",
        markers: &["package.json"],
        output: &["node_modules/"],
        installed: &["node_modules"],
    },
    Kind {
        name: "Rust",
        markers: &["Cargo.toml"],
        output: &["target/"],
        installed: &[],
    },
    Kind {
        name: "Go",
        markers: &["go.mod"],
        output: &[],
        installed: &[],
    },
    Kind {
        name: "Ruby",
        markers: &["Gemfile"],
        output: &[],
        installed: &["vendor/bundle"],
    },
];

/// Above this, the size of a task's copy is worth a warning.
const LARGE: u64 = 1 << 30;

/// Every check of `dir`, the repository's first. `track` says whether Workroom would start tracking it, were it no
/// repository yet, and why not.
pub fn checks(dir: &Path, track: &Result<(), String>) -> Vec<Check> {
    let kinds = kinds(dir);
    let mut out = match worktree::inspect(dir) {
        Err(e) => untracked(dir, e, track),
        Ok(_) => repository(dir, &kinds),
    };
    out.extend(check_packages(&kinds));
    out
}

/// The kinds of project the folder looks like, by name ("Rust", "Node.js").
pub fn kind_names(dir: &Path) -> Vec<&'static str> {
    kinds(dir).iter().map(|k| k.name).collect()
}

fn kinds(dir: &Path) -> Vec<&'static Kind> {
    let top: Vec<String> = std::fs::read_dir(dir)
        .map(|it| {
            it.filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    let has = |m: &str| match m.strip_prefix('*') {
        Some(end) => top.iter().any(|f| f.ends_with(end)),
        None => top.iter().any(|f| f == m),
    };
    KINDS
        .iter()
        .filter(|k| k.markers.iter().any(|m| has(m)))
        .collect()
}

use crate::words::and_list as list;

/// A folder that is not a repository with a commit. Adding it can start tracking it, so say what a first commit would
/// hold: every file but build output, secrets included unless they are moved out or ignored first.
fn untracked(dir: &Path, why: String, track: &Result<(), String>) -> Vec<Check> {
    if let Err(not) = track {
        let fix = if not.contains("already") {
            vec![]
        } else {
            vec![format!(
                "Workroom does not start tracking this folder: {not}."
            )]
        };
        return vec![check("repository", Status::Fail, why, fix)];
    }
    let mut out = vec![check(
        "repository",
        Status::Warn,
        "not tracked with git yet. Workroom makes each task's copy with git, so adding this folder starts tracking it: git init here and a first commit of the files as they are. Nothing leaves this machine",
        vec![],
    )];
    let c = crate::folders::contents(dir, 200_000, std::time::Duration::from_secs(3));
    let counted = format!(
        "{}{} {}, {}",
        if c.cut { "more than " } else { "" },
        c.files,
        if c.files == 1 { "file" } else { "files" },
        size(c.bytes)
    );
    out.push(check(
        "files",
        if c.bytes > LARGE || c.cut {
            Status::Warn
        } else {
            Status::Pass
        },
        format!("{counted} go into the first commit, and each task copies them once. Build output such as node_modules/ is left out, and so is what the system and office programs leave beside your files (.DS_Store, Thumbs.db, ~$ lock files of open documents)"),
        vec![],
    ));
    if !c.large.is_empty() {
        let mut fix = vec![
            "Move them out, or list them in a .gitignore here, before you add the folder, unless the agents need them:".to_string(),
        ];
        fix.extend(c.large.iter().map(|(p, n)| format!("{p} ({})", size(*n))));
        out.push(check(
            "large files",
            Status::Warn,
            format!("these files are {} or more. Each task's copy holds them, and git keeps every version of them for good, so the folder's .git grows by their size each time one changes", size(crate::folders::BIG_FILE)),
            fix,
        ));
    }
    out.extend(synced(dir, true));
    if !c.secrets.is_empty() {
        let mut fix = vec![
            "Move them out, or list them in a .gitignore here, before you add the folder:"
                .to_string(),
        ];
        fix.extend(c.secrets.iter().cloned());
        out.push(check(
            "secrets",
            Status::Warn,
            "these names usually hold a password, key or token. The first commit would take them, and every task's copy would have them",
            fix,
        ));
    }
    out
}

/// The checks that read `dir` as a git repository. Each task is a branch and a worktree from the commit checked out,
/// so what is not in that commit is not in the copy, and what the agent leaves is committed unless it is ignored.
fn repository(dir: &Path, kinds: &[&Kind]) -> Vec<Check> {
    let repo = match worktree::inspect(dir) {
        Ok(r) => r,
        Err(e) => return vec![check("repository", Status::Fail, e, vec![])],
    };
    let mut out = vec![check(
        "repository",
        Status::Pass,
        format!(
            "git, branch {} at {}. Each task gets a branch and a copy of its own from here",
            repo.branch,
            &repo.head[..repo.head.len().min(10)]
        ),
        vec![],
    )];
    out.push(match worktree::uncommitted(dir) {
        Ok(0) => check(
            "uncommitted",
            Status::Pass,
            "nothing: a task's copy is the folder as it is",
            vec![],
        ),
        Ok(n) => check(
            "uncommitted",
            Status::Warn,
            format!(
                "{n} {} not committed. Tasks start from your last commit, so {} not in a task's copy",
                if n == 1 { "change is" } else { "changes are" },
                if n == 1 { "it is" } else { "they are" },
            ),
            vec!["Commit what the agent should see before you start a task.".into()],
        ),
        Err(e) => check("uncommitted", Status::Warn, e, vec![]),
    });
    // Build output the last commit already holds: a task commits its changes there like any other file's, so they
    // come to the base branch with its Finish, and clash with the same files changed by the person's own runs.
    let tracked = worktree::tracked_build_output(dir).unwrap_or_default();
    let wanted: Vec<(&str, &str)> = kinds
        .iter()
        .flat_map(|k| k.output.iter().map(move |o| (k.name, *o)))
        .collect();
    // Each kind's output folders the ignore rules miss, but for the ones committed already, whose lines come with
    // taking them out.
    let missing: Vec<&str> = wanted
        .iter()
        .filter(|(_, o)| !worktree::ignores(dir, &format!("{o}x")))
        .filter(|(_, o)| {
            !tracked
                .iter()
                .any(|(f, _)| f.rsplit('/').next() == Some(o.trim_end_matches('/')))
        })
        .map(|(_, o)| *o)
        .collect();
    if !tracked.is_empty() {
        let folders: Vec<String> = tracked.iter().map(|(f, _)| format!("{f}/")).collect();
        let files: usize = tracked.iter().map(|(_, n)| n).sum();
        let mut lines: Vec<String> = tracked
            .iter()
            .map(|(f, _)| worktree::ignore_line(f.rsplit('/').next().unwrap_or(f)))
            .collect();
        lines.sort();
        lines.dedup();
        // Only the lines the ignore rules do not have yet.
        lines.retain(|l| {
            !tracked.iter().any(|(f, _)| {
                f.rsplit('/').next() == Some(l.trim_matches('/'))
                    && worktree::ignores(dir, &format!("{f}/x"))
            })
        });
        // Another kind's output that is not committed, and that nothing leaves out either, is told with it.
        lines.extend(missing.iter().map(|o| o.to_string()));
        let mut fix =
            vec!["Take them out of git, keeping the files on disk, in this folder:".to_string()];
        fix.extend(
            tracked
                .iter()
                .map(|(f, _)| format!("git rm -r --cached -- {}", worktree::shell_word(f))),
        );
        if lines.is_empty() {
            fix.push("Then commit.".to_string());
        } else {
            fix.push("Add these lines to .gitignore, then commit both:".to_string());
            fix.extend(lines);
        }
        out.push(check(
            "build output",
            Status::Warn,
            format!(
                "{} {} committed already ({files} {}). A task commits its changes to {} like any other file's, so they come with its Finish, and a Finish is refused while your own runs have changed the same files here{}",
                list(&folders),
                if folders.len() == 1 { "is" } else { "are" },
                if files == 1 { "file" } else { "files" },
                if files == 1 { "it" } else { "them" },
                if missing.is_empty() {
                    String::new()
                } else {
                    format!(". The ignore rules do not leave out {} either", list(&missing))
                },
            ),
            fix,
        ));
    } else if !wanted.is_empty() {
        let shown = |v: &[&str]| list(v);
        out.push(if missing.is_empty() {
            let all: Vec<&str> = wanted.iter().map(|(_, o)| *o).collect();
            check(
                "build output",
                Status::Pass,
                format!("{} left out by the ignore rules", shown(&all)),
                vec![],
            )
        } else {
            let mut fix = vec!["Add these lines to .gitignore and commit it:".to_string()];
            fix.extend(missing.iter().map(|s| s.to_string()));
            check(
                "build output",
                Status::Warn,
                format!(
                    "The ignore rules do not leave out {}. A task leaves it out of its commits while nothing in it is committed, but your own commits and tools do not",
                    shown(&missing)
                ),
                fix,
            )
        });
    }
    out.push(match worktree::committed_size(dir) {
        Ok((files, bytes)) => check(
            "size",
            if bytes > LARGE {
                Status::Warn
            } else {
                Status::Pass
            },
            format!(
                "{files} {}, {}. Each task copies them once",
                if files == 1 { "file" } else { "files" },
                size(bytes)
            ),
            vec![],
        ),
        Err(e) => check("size", Status::Warn, e, vec![]),
    });
    out.extend(synced(dir, false));
    // Workroom passes the project's instruction files to the agent as the task's copy has them: only committed ones.
    for name in crate::engine::PROJECT_NOTE_FILES {
        let committed = worktree::file_at(dir, "HEAD", name, 1 << 20);
        let here = dir.join(name).is_file();
        match (committed, here) {
            (Some(text), _) => out.push(check(
                name,
                Status::Pass,
                format!(
                    "{} lines, committed: it is in the copy, and the agent is given it",
                    text.lines().count()
                ),
                vec![],
            )),
            (None, true) => out.push(check(
                name,
                Status::Warn,
                "there is one, but it is not committed, so it is not in the copy",
                vec!["Commit it if the agent should read it.".into()],
            )),
            (None, false) => {}
        }
    }
    out
}

/// The sync program whose folder `dir` is in, by the folder names those programs make: Dropbox, iCloud Drive, OneDrive,
/// Google Drive, or any folder macOS keeps under Library/CloudStorage. None elsewhere. A guess from the path: a synced
/// folder under another name is not seen.
fn synced_by(dir: &Path) -> Option<&'static str> {
    let path = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let parts: Vec<String> = path
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let after_cloud = parts
        .windows(2)
        .find(|w| w[0] == "CloudStorage")
        .map(|w| w[1].clone());
    let named = |p: &str| -> Option<&'static str> {
        if p.starts_with("Dropbox") {
            Some("Dropbox")
        } else if p == "Mobile Documents" || p == "iCloud Drive" || p.starts_with("iCloud") {
            Some("iCloud Drive")
        } else if p.starts_with("OneDrive") {
            Some("OneDrive")
        } else if p.starts_with("Google Drive") || p.starts_with("GoogleDrive") || p == "My Drive" {
            Some("Google Drive")
        } else {
            None
        }
    };
    parts
        .iter()
        .find_map(|p| named(p))
        .or_else(|| after_cloud.map(|p| named(&p).unwrap_or("a cloud storage program")))
}

/// A folder a sync program keeps in step with other machines: git's own folder (.git) in it is synced too. Said before
/// git starts tracking it (`first`), and for a repository already there.
fn synced(dir: &Path, first: bool) -> Option<Check> {
    let by = synced_by(dir)?;
    let words = if first {
        format!("this folder is kept in sync by {by}. Starting to track it puts git's own folder, .git, in it, which {by} syncs too: a sync while git writes can damage it, and your other machines get it as well. Tasks work in copies outside it (in Workroom's data folder); only a first commit and each Finish write here")
    } else {
        format!("this repository is kept in sync by {by}, its .git folder too: a sync while git writes (a Finish here, say) can damage it. Tasks work in copies outside it, in Workroom's data folder")
    };
    Some(check(
        "sync",
        Status::Warn,
        words,
        vec![format!("If you can, keep the project outside the folder {by} syncs, or tell {by} not to sync its .git folder. Adding it here works; this is a risk to know, not a fault.")],
    ))
}

fn size(bytes: u64) -> String {
    const MB: f64 = (1 << 20) as f64;
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else if mb >= 1.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

/// A task's check gets the commit's files, so packages an agent installs (ignored, in no commit) are not in it unless the
/// project names their folder for the check to carry in.
fn check_packages(kinds: &[&Kind]) -> Vec<Check> {
    let with: Vec<&&Kind> = kinds.iter().filter(|k| !k.installed.is_empty()).collect();
    if with.is_empty() {
        return vec![];
    }
    let names: Vec<String> = with.iter().map(|k| k.name.to_string()).collect();
    let folders: Vec<String> = with
        .iter()
        .flat_map(|k| k.installed.iter().map(|f| f.to_string()))
        .collect();
    vec![check(
        "check packages",
        Status::Pass,
        format!(
            "A task's check gets the files of its commit only, with no network. If it needs the {} packages an agent installs, name {} as folders the check carries in, beside the check command",
            list(&names),
            list(&folders)
        ),
        vec![],
    )]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    use testdir::TestDir as Temp;

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("/usr/bin/git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // Inside a Workroom task GIT_DIR points nowhere on purpose; these repositories are the tests' own.
            .env_remove("GIT_DIR")
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    /// A repository with the given files, all committed.
    fn repo(name: &str, files: &[(&str, &str)]) -> Temp {
        let dir = Temp::new("workroom-first-project", name);
        git(&dir, &["init", "-q", "-b", "main"]);
        for (f, body) in files {
            std::fs::write(dir.join(f), body).unwrap();
        }
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "first"]);
        dir
    }

    fn find<'a>(checks: &'a [Check], name: &str) -> Option<&'a Check> {
        checks.iter().find(|c| c.name == name)
    }

    #[test]
    fn a_python_project_without_a_gitignore_is_told_its_build_output_would_be_committed() {
        let t = repo("py", &[("app.py", "print(1)\n")]);
        let checks = checks(t.path(), &Ok(()));
        let out = find(&checks, "build output").expect("a Python project gets the check");
        assert_eq!(out.status, Status::Warn);
        assert!(out.words.contains("__pycache__/"), "{}", out.words);
        assert!(out.fix.iter().any(|l| l == "__pycache__/"));
        // Packages an agent installs are not in a check unless the project names their folder.
        let pk = find(&checks, "check packages").expect("a Python project is told about its check");
        assert!(
            pk.words.contains(".venv") && pk.words.contains("carries in"),
            "{}",
            pk.words
        );
        // Ignored, it passes.
        std::fs::write(t.join(".gitignore"), "__pycache__/\n").unwrap();
        let checks = super::checks(t.path(), &Ok(()));
        assert_eq!(find(&checks, "build output").unwrap().status, Status::Pass);
        // The new .gitignore is not committed yet, and that is said too.
        let unc = find(&checks, "uncommitted").unwrap();
        assert_eq!(unc.status, Status::Warn);
        assert!(
            unc.words.starts_with("1 change is not committed"),
            "{}",
            unc.words
        );
    }

    #[test]
    fn build_output_that_is_committed_already_is_said_with_how_to_take_it_out() {
        let t = repo("py-tracked", &[("app.py", "print(1)\n")]);
        for d in ["__pycache__", "tests/__pycache__"] {
            std::fs::create_dir_all(t.join(d)).unwrap();
            std::fs::write(t.join(d).join("app.cpython-312.pyc"), "x").unwrap();
        }
        std::fs::write(t.join("tests/__pycache__/more.pyc"), "x").unwrap();
        git(t.path(), &["add", "-A"]);
        git(t.path(), &["commit", "-q", "-m", "with pyc"]);
        let checks = checks(t.path(), &Ok(()));
        let out = find(&checks, "build output").unwrap();
        assert_eq!(out.status, Status::Warn);
        assert!(
            out.words.starts_with("__pycache__/ and tests/__pycache__/ are committed already (3 files). A task commits its changes to them like any other file's"),
            "{}",
            out.words
        );
        assert!(!out.words.contains("anyway"), "{}", out.words);
        assert_eq!(
            out.fix,
            vec![
                "Take them out of git, keeping the files on disk, in this folder:",
                "git rm -r --cached -- __pycache__",
                "git rm -r --cached -- tests/__pycache__",
                "Add these lines to .gitignore, then commit both:",
                "__pycache__/",
            ]
        );
        // With the ignore rules already leaving them out, only the commit is left to do.
        std::fs::write(t.join(".gitignore"), "__pycache__/\n").unwrap();
        let checks = super::checks(t.path(), &Ok(()));
        let out = find(&checks, "build output").unwrap();
        assert_eq!(out.status, Status::Warn, "{}", out.words);
        assert_eq!(out.fix.last().unwrap(), "Then commit.");
        // Taken out as it says, the check passes.
        git(
            t.path(),
            &[
                "rm",
                "-r",
                "-q",
                "--cached",
                "__pycache__",
                "tests/__pycache__",
            ],
        );
        git(t.path(), &["add", ".gitignore"]);
        git(t.path(), &["commit", "-q", "-m", "no pyc"]);
        let checks = super::checks(t.path(), &Ok(()));
        assert_eq!(find(&checks, "build output").unwrap().status, Status::Pass);
    }

    #[test]
    fn committed_build_output_does_not_hide_another_kind_s_output_the_ignore_rules_miss() {
        let t = repo(
            "py-and-node",
            &[("app.py", "print(1)\n"), ("package.json", "{}\n")],
        );
        std::fs::create_dir_all(t.join("__pycache__")).unwrap();
        std::fs::write(t.join("__pycache__/app.cpython-312.pyc"), "x").unwrap();
        git(t.path(), &["add", "-A"]);
        git(t.path(), &["commit", "-q", "-m", "with pyc"]);
        let checks = checks(t.path(), &Ok(()));
        let out = find(&checks, "build output").unwrap();
        assert_eq!(out.status, Status::Warn);
        assert!(
            out.words.starts_with("__pycache__/ is committed already"),
            "{}",
            out.words
        );
        // node_modules/ is not committed, but nothing leaves it out either: that is said with it.
        assert!(
            out.words
                .ends_with("The ignore rules do not leave out node_modules/ either"),
            "{}",
            out.words
        );
        assert_eq!(
            out.fix[out.fix.len() - 3..],
            [
                "Add these lines to .gitignore, then commit both:",
                "__pycache__/",
                "node_modules/"
            ]
        );
        // With node_modules/ ignored, only the committed output is left to tell.
        std::fs::write(t.join(".gitignore"), "node_modules/\n").unwrap();
        let checks = super::checks(t.path(), &Ok(()));
        let out = find(&checks, "build output").unwrap();
        assert!(!out.words.contains("node_modules"), "{}", out.words);
        assert_eq!(out.fix.last().unwrap(), "__pycache__/");
        assert_eq!(
            checks.iter().filter(|c| c.name == "build output").count(),
            1
        );
    }

    #[test]
    fn the_commands_to_take_committed_build_output_out_work_on_a_folder_whose_name_starts_with_a_dash(
    ) {
        let t = repo("py-dash", &[("app.py", "print(1)\n")]);
        let d = t.join("-odd dir/__pycache__");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("m.pyc"), "x").unwrap();
        git(t.path(), &["add", "-A"]);
        git(t.path(), &["commit", "-q", "-m", "with pyc"]);
        let checks = checks(t.path(), &Ok(()));
        let out = find(&checks, "build output").unwrap();
        let commands: Vec<&String> = out.fix.iter().filter(|l| l.starts_with("git ")).collect();
        assert_eq!(commands.len(), 1, "{:?}", out.fix);
        // Run as the person would paste it: without `--` git reads the name as an option.
        let ran = std::process::Command::new("sh")
            .args(["-c", commands[0]])
            .current_dir(t.path())
            .output()
            .unwrap();
        assert!(
            ran.status.success(),
            "{}: {}",
            commands[0],
            String::from_utf8_lossy(&ran.stderr)
        );
        assert!(d.join("m.pyc").is_file(), "the files stay on disk");
    }

    #[test]
    fn the_promise_about_build_output_is_what_a_task_commit_does() {
        // Not ignored and not committed: a task's commit leaves it out, as the check says.
        let t = repo("py-promise", &[("app.py", "print(1)\n")]);
        let said = find(&checks(t.path(), &Ok(())), "build output")
            .unwrap()
            .words
            .clone();
        assert!(
            said.contains("A task leaves it out of its commits while nothing in it is committed"),
            "{said}"
        );
        std::fs::create_dir(t.join("__pycache__")).unwrap();
        std::fs::write(t.join("__pycache__/app.pyc"), "x").unwrap();
        std::fs::write(t.join("app.py"), "print(2)\n").unwrap();
        let done = worktree::commit_work(t.path(), "work", "agent").unwrap();
        assert_eq!(done.left_out, vec!["__pycache__".to_string()]);
    }

    #[test]
    fn a_plain_folder_is_offered_tracking_with_what_its_first_commit_would_take() {
        let t = Temp::new("workroom-first-project", "plain");
        std::fs::write(t.join("chapter1.md"), "It was a dark night.\n").unwrap();
        std::fs::write(t.join(".env"), "KEY=1\n").unwrap();
        let checks = checks(t.path(), &Ok(()));
        let repo = find(&checks, "repository").unwrap();
        assert_eq!(repo.status, Status::Warn);
        assert!(repo.words.contains("starts tracking"), "{}", repo.words);
        let files = find(&checks, "files").unwrap();
        assert!(files.words.starts_with("2 files"), "{}", files.words);
        assert_eq!(find(&checks, "secrets").unwrap().fix[1], ".env");
        // Nothing of git is asked of it yet.
        assert!(find(&checks, "uncommitted").is_none());
        assert!(find(&checks, "size").is_none());
        assert!(!t.join(".git").exists(), "checking changes nothing");
        // Where Workroom will not start tracking, it cannot be added, and the reason is the fix.
        let refused = super::checks(t.path(), &Err("it is your home folder".into()));
        let repo = find(&refused, "repository").unwrap();
        assert_eq!(repo.status, Status::Fail);
        assert!(repo.fix[0].contains("home folder"), "{:?}", repo.fix);
        assert!(find(&refused, "files").is_none());
    }

    #[test]
    fn a_synced_folder_is_named_before_git_starts_tracking_it_and_large_files_are_listed() {
        let t = Temp::new("workroom-first-project", "synced");
        let notes = t.join("Dropbox (Personal)/notes");
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::write(notes.join("chapter.md"), "words\n").unwrap();
        std::fs::write(notes.join(".DS_Store"), "x").unwrap();
        std::fs::write(notes.join("~$draft.docx"), "x").unwrap();
        let big = std::fs::File::create(notes.join("interview.mov")).unwrap();
        big.set_len(crate::folders::BIG_FILE).unwrap();
        let checks = checks(&notes, &Ok(()));
        let sync = find(&checks, "sync").expect("a folder in Dropbox is named");
        assert_eq!(sync.status, Status::Warn);
        assert!(
            sync.words.contains("kept in sync by Dropbox") && sync.words.contains(".git"),
            "{}",
            sync.words
        );
        let files = find(&checks, "files").unwrap();
        assert!(
            files.words.starts_with("2 files"),
            "the leftovers are not counted: {}",
            files.words
        );
        let large = find(&checks, "large files").expect("the video is named");
        assert_eq!(large.fix[1], "interview.mov (50 MB)");
        assert_eq!(
            synced_by(Path::new(
                "/srv/someone/Library/CloudStorage/GoogleDrive-me/My Drive/x"
            )),
            Some("Google Drive")
        );
        assert_eq!(
            synced_by(Path::new(
                "/srv/someone/Library/Mobile Documents/com~apple~CloudDocs/x"
            )),
            Some("iCloud Drive")
        );
        assert_eq!(
            synced_by(Path::new("/srv/someone/OneDrive - Work/x")),
            Some("OneDrive")
        );
        assert_eq!(
            synced_by(Path::new("/srv/someone/Library/CloudStorage/Box-Box/x")),
            Some("a cloud storage program")
        );
        assert_eq!(synced_by(Path::new("/srv/someone/work/notes")), None);
    }

    #[test]
    fn size_and_claude_md_are_read_from_the_commit() {
        let t = repo(
            "size",
            &[
                ("README", "hello\n"),
                ("CLAUDE.md", "one\ntwo\n"),
                ("AGENTS.md", "three\n"),
            ],
        );
        let checks = checks(t.path(), &Ok(()));
        let size = find(&checks, "size").unwrap();
        assert!(size.words.starts_with("3 files, 1 KB"), "{}", size.words);
        let md = find(&checks, "CLAUDE.md").unwrap();
        assert_eq!(md.status, Status::Pass);
        assert!(md.words.starts_with("2 lines"), "{}", md.words);
        let agents = find(&checks, "AGENTS.md").unwrap();
        assert_eq!(agents.status, Status::Pass);
        assert!(agents.words.starts_with("1 line"), "{}", agents.words);
        // No language seen: no build output row.
        assert!(find(&checks, "build output").is_none());
    }
}
