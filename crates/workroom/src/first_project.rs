//! The checks a folder gets before it becomes a project: what a task's copy will hold, and what will go wrong in it
//! before it does. They read the folder and change nothing.
//!
//! The checks of the folder alone (the tools and packages its files call for) are apart from the checks of it as a git
//! repository (the commit a task starts from, what is not committed, what the ignore rules leave out), which are all in
//! `repository`. A folder git does not track yet gets `untracked` in its place: what a first commit of it would take,
//! since adding it starts tracking it (each task's copy is made with git, whatever the work is).

use std::path::{Path, PathBuf};

use crate::doctor::{check, Check, Level};

/// What a task's copy starts from, seen from a kind of project: the files that say it is one, the build output a task
/// would commit unless it is ignored, the programs its commands need, and where its packages come from.
struct Kind {
    name: &'static str,
    /// A file at the top of the folder that says it is this kind; `*.py` means any file with that ending.
    markers: &'static [&'static str],
    /// Folders its tools write and nobody means to commit, as `.gitignore` lines.
    output: &'static [&'static str],
    programs: &'static [&'static str],
    /// The hosts its packages are downloaded from, and the files that list packages.
    registries: &'static [&'static str],
    lists: &'static [&'static str],
    /// Where its packages are usually installed: ignored, so in no commit and not in a check unless carried in.
    installed: &'static [&'static str],
}

const KINDS: [Kind; 5] = [
    Kind {
        name: "Python",
        markers: &["pyproject.toml", "setup.py", "requirements.txt", "*.py"],
        output: &["__pycache__/"],
        programs: &["python3"],
        registries: &["pypi.org", "files.pythonhosted.org"],
        lists: &["requirements.txt", "pyproject.toml"],
        installed: &[".venv"],
    },
    Kind {
        name: "Node.js",
        markers: &["package.json"],
        output: &["node_modules/"],
        programs: &["node"],
        registries: &["registry.npmjs.org"],
        lists: &["package.json"],
        installed: &["node_modules"],
    },
    Kind {
        name: "Rust",
        markers: &["Cargo.toml"],
        output: &["target/"],
        programs: &["cargo"],
        registries: &["index.crates.io", "static.crates.io"],
        lists: &["Cargo.toml"],
        installed: &[],
    },
    Kind {
        name: "Go",
        markers: &["go.mod"],
        output: &[],
        programs: &["go"],
        registries: &["proxy.golang.org"],
        lists: &["go.mod"],
        installed: &[],
    },
    Kind {
        name: "Ruby",
        markers: &["Gemfile"],
        output: &[],
        programs: &["ruby"],
        registries: &["rubygems.org"],
        lists: &["Gemfile"],
        installed: &["vendor/bundle"],
    },
];

/// Above this, the size of a task's copy is worth a warning.
const LARGE: u64 = 1 << 30;

/// What a task's agent gets: the tool folders shown to it, and the places it may reach.
pub struct Reach<'a> {
    pub tools: &'a [PathBuf],
    pub egress: &'a [(String, u16)],
    /// Where to look for a program the agent lacks, to name its folder: this program's own `PATH`.
    pub host_path: Option<std::ffi::OsString>,
}

/// Every check of `dir`, the repository's first. `track` says whether Workroom would start tracking it, were it no
/// repository yet, and why not.
pub fn checks(dir: &Path, reach: &Reach, track: &Result<(), String>) -> Vec<Check> {
    let kinds = kinds(dir);
    let mut out = match worktree::inspect(dir) {
        Err(e) => untracked(dir, e, track),
        Ok(_) => repository(dir, &kinds),
    };
    out.extend(tools(&kinds, reach));
    out.extend(packages(dir, &kinds, reach));
    out.extend(check_packages(&kinds));
    out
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

fn list(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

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
        return vec![check("repository", Level::Fail, why, fix)];
    }
    let mut out = vec![check(
        "repository",
        Level::Warn,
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
            Level::Warn
        } else {
            Level::Ok
        },
        format!("{counted} go into the first commit, and each task copies them once. Build output such as node_modules/ is left out"),
        vec![],
    ));
    if !c.secrets.is_empty() {
        let mut fix = vec![
            "Move them out, or list them in a .gitignore here, before you add the folder:"
                .to_string(),
        ];
        fix.extend(c.secrets.iter().cloned());
        out.push(check(
            "secrets",
            Level::Warn,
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
        Err(e) => return vec![check("repository", Level::Fail, e, vec![])],
    };
    let mut out = vec![check(
        "repository",
        Level::Ok,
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
            Level::Ok,
            "nothing: a task's copy is the folder as it is",
            vec![],
        ),
        Ok(n) => check(
            "uncommitted",
            Level::Warn,
            format!(
                "{n} {} not committed. Tasks start from your last commit, so {} not in a task's copy",
                if n == 1 { "change is" } else { "changes are" },
                if n == 1 { "it is" } else { "they are" },
            ),
            vec!["Commit what the agent should see before you start a task.".into()],
        ),
        Err(e) => check("uncommitted", Level::Warn, e, vec![]),
    });
    let wanted: Vec<(&str, &str)> = kinds
        .iter()
        .flat_map(|k| k.output.iter().map(move |o| (k.name, *o)))
        .collect();
    if !wanted.is_empty() {
        let missing: Vec<&str> = wanted
            .iter()
            .filter(|(_, o)| !worktree::ignores(dir, &format!("{o}x")))
            .map(|(_, o)| *o)
            .collect();
        let shown = |v: &[&str]| list(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        out.push(if missing.is_empty() {
            let all: Vec<&str> = wanted.iter().map(|(_, o)| *o).collect();
            check(
                "build output",
                Level::Ok,
                format!("{} left out by the ignore rules", shown(&all)),
                vec![],
            )
        } else {
            let mut fix = vec!["Add these lines to .gitignore and commit it:".to_string()];
            fix.extend(missing.iter().map(|s| s.to_string()));
            check(
                "build output",
                Level::Warn,
                format!(
                    "The ignore rules do not leave out {}. A task leaves it out of its commits anyway, but your own commits and tools do not",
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
                Level::Warn
            } else {
                Level::Ok
            },
            format!(
                "{files} {}, {}. Each task copies them once",
                if files == 1 { "file" } else { "files" },
                size(bytes)
            ),
            vec![],
        ),
        Err(e) => check("size", Level::Warn, e, vec![]),
    });
    // Claude Code reads CLAUDE.md in the folder it starts in: the copy, so only a committed one.
    let committed = worktree::file_at(dir, "HEAD", "CLAUDE.md", 1 << 20);
    let here = dir.join("CLAUDE.md").is_file();
    match (committed, here) {
        (Some(text), _) => out.push(check(
            "CLAUDE.md",
            Level::Ok,
            format!(
                "{} lines, committed: it is in the copy, and the agent reads it",
                text.lines().count()
            ),
            vec![],
        )),
        (None, true) => out.push(check(
            "CLAUDE.md",
            Level::Warn,
            "there is one, but it is not committed, so it is not in the copy",
            vec!["Commit it if the agent should read it.".into()],
        )),
        (None, false) => {}
    }
    out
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

/// Whether the agent can run `program`: in the system's `/usr/bin`, or where one of the tool folders shown to it keeps
/// its programs (its `bin`, or the folder itself when it has none: the same places the agent's PATH holds).
fn reachable(program: &str, tools: &[PathBuf]) -> Option<PathBuf> {
    std::iter::once(PathBuf::from("/usr/bin"))
        .chain(tools.iter().map(|t| agent::entry::programs_of(t)))
        .find(|d| d.join(program).is_file())
}

fn tools(kinds: &[&Kind], reach: &Reach) -> Vec<Check> {
    let mut out = Vec::new();
    for program in kinds.iter().flat_map(|k| k.programs.iter()) {
        let c = match reachable(program, reach.tools) {
            Some(dir) => check(
                "tools",
                Level::Ok,
                format!("{program}: the agent has it, from {}", dir.display()),
                vec![],
            ),
            None => {
                let on_host = reach.host_path.as_ref().and_then(|p| {
                    std::env::split_paths(p)
                        .filter(|d| d.is_absolute())
                        .find(|d| d.join(program).is_file())
                });
                let fix = match on_host {
                    Some(d) => vec![format!(
                        "It is in {} on this machine. Add that folder to agent.tools in Settings, then start Workroom again.",
                        d.display()
                    )],
                    None => vec![format!(
                        "Install it, or add the folder that holds it to agent.tools in Settings."
                    )],
                };
                check(
                    "tools",
                    Level::Warn,
                    format!(
                        "{program}: the agent sees /usr/bin and its tool folders only, and {program} is in neither"
                    ),
                    fix,
                )
            }
        };
        out.push(c);
    }
    out
}

fn packages(dir: &Path, kinds: &[&Kind], reach: &Reach) -> Vec<Check> {
    let listed: Vec<&Kind> = kinds
        .iter()
        .copied()
        .filter(|k| k.lists.iter().any(|f| dir.join(f).is_file()))
        .collect();
    if listed.is_empty() {
        return vec![];
    }
    let reachable: Vec<String> = reach
        .egress
        .iter()
        .map(|(h, p)| format!("{h}:{p}"))
        .collect();
    let blocked: Vec<&Kind> = listed
        .iter()
        .copied()
        .filter(|k| {
            !k.registries
                .iter()
                .all(|r| reach.egress.iter().any(|(h, _)| h == r))
        })
        .collect();
    if blocked.is_empty() {
        let names: Vec<String> = listed.iter().map(|k| k.name.to_string()).collect();
        return vec![check(
            "packages",
            Level::Ok,
            format!(
                "the agent may reach the {} package registries",
                list(&names)
            ),
            vec![],
        )];
    }
    let names: Vec<String> = blocked.iter().map(|k| k.name.to_string()).collect();
    let hosts: Vec<String> = blocked
        .iter()
        .flat_map(|k| k.registries.iter().map(|r| format!("{r}:443")))
        .collect();
    let reach_words = if reachable.is_empty() {
        "nowhere".to_string()
    } else {
        format!("only {}", list(&reachable))
    };
    vec![check(
        "packages",
        Level::Warn,
        format!(
            "the agent's commands reach {reach_words}, so they cannot download {} packages. Packages that are not in the repository are not in the copy",
            list(&names)
        ),
        vec![format!(
            "To let them, add {} to agent.egress in Settings. That gives agents more reach, so \"Before you start\" asks again.",
            list(&hosts)
        )],
    )]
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
        Level::Ok,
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

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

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
        let dir = std::env::temp_dir().join(format!(
            "workroom-first-project-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        for (f, body) in files {
            std::fs::write(dir.join(f), body).unwrap();
        }
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "first"]);
        Temp(dir)
    }

    fn find<'a>(checks: &'a [Check], name: &str) -> Option<&'a Check> {
        checks.iter().find(|c| c.name == name)
    }

    fn nothing() -> Reach<'static> {
        Reach {
            tools: &[],
            egress: &[],
            host_path: None,
        }
    }

    #[test]
    fn a_python_project_without_a_gitignore_is_told_its_build_output_would_be_committed() {
        let t = repo("py", &[("app.py", "print(1)\n")]);
        let checks = checks(&t.0, &nothing(), &Ok(()));
        let out = find(&checks, "build output").expect("a Python project gets the check");
        assert_eq!(out.level, Level::Warn);
        assert!(out.said.contains("__pycache__/"), "{}", out.said);
        assert!(out.fix.iter().any(|l| l == "__pycache__/"));
        // Packages an agent installs are not in a check unless the project names their folder.
        let pk = find(&checks, "check packages").expect("a Python project is told about its check");
        assert!(
            pk.said.contains(".venv") && pk.said.contains("carries in"),
            "{}",
            pk.said
        );
        // Ignored, it passes.
        std::fs::write(t.0.join(".gitignore"), "__pycache__/\n").unwrap();
        let checks = super::checks(&t.0, &nothing(), &Ok(()));
        assert_eq!(find(&checks, "build output").unwrap().level, Level::Ok);
        // The new .gitignore is not committed yet, and that is said too.
        let unc = find(&checks, "uncommitted").unwrap();
        assert_eq!(unc.level, Level::Warn);
        assert!(
            unc.said.starts_with("1 change is not committed"),
            "{}",
            unc.said
        );
    }

    #[test]
    fn a_plain_folder_is_offered_tracking_with_what_its_first_commit_would_take() {
        let dir = std::env::temp_dir().join(format!(
            "workroom-first-project-plain-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let t = Temp(dir);
        std::fs::write(t.0.join("chapter1.md"), "It was a dark night.\n").unwrap();
        std::fs::write(t.0.join(".env"), "KEY=1\n").unwrap();
        let checks = checks(&t.0, &nothing(), &Ok(()));
        let repo = find(&checks, "repository").unwrap();
        assert_eq!(repo.level, Level::Warn);
        assert!(repo.said.contains("starts tracking"), "{}", repo.said);
        let files = find(&checks, "files").unwrap();
        assert!(files.said.starts_with("2 files"), "{}", files.said);
        assert_eq!(find(&checks, "secrets").unwrap().fix[1], ".env");
        // Nothing of git is asked of it yet.
        assert!(find(&checks, "uncommitted").is_none());
        assert!(find(&checks, "size").is_none());
        assert!(!t.0.join(".git").exists(), "checking changes nothing");
        // Where Workroom will not start tracking, it cannot be added, and the reason is the fix.
        let refused = super::checks(&t.0, &nothing(), &Err("it is your home folder".into()));
        let repo = find(&refused, "repository").unwrap();
        assert_eq!(repo.level, Level::Fail);
        assert!(repo.fix[0].contains("home folder"), "{:?}", repo.fix);
        assert!(find(&refused, "files").is_none());
    }

    #[test]
    fn size_and_claude_md_are_read_from_the_commit() {
        let t = repo(
            "size",
            &[("README", "hello\n"), ("CLAUDE.md", "one\ntwo\n")],
        );
        let checks = checks(&t.0, &nothing(), &Ok(()));
        let size = find(&checks, "size").unwrap();
        assert!(size.said.starts_with("2 files, 1 KB"), "{}", size.said);
        let md = find(&checks, "CLAUDE.md").unwrap();
        assert_eq!(md.level, Level::Ok);
        assert!(md.said.starts_with("2 lines"), "{}", md.said);
        // No language seen: no build output, tools or packages rows.
        for name in ["build output", "tools", "packages"] {
            assert!(find(&checks, name).is_none(), "{name}");
        }
    }

    #[test]
    fn a_tool_the_agent_lacks_is_named_with_the_folder_that_has_it() {
        let t = repo("tools", &[("Cargo.toml", "[package]\nname = \"x\"\n")]);
        let host = t.0.join("host-bin");
        std::fs::create_dir(&host).unwrap();
        std::fs::write(host.join("cargo"), "").unwrap();
        let reach = Reach {
            tools: &[],
            egress: &[],
            host_path: Some(host.clone().into_os_string()),
        };
        let checks = checks(&t.0, &reach, &Ok(()));
        let tool = find(&checks, "tools").unwrap();
        if Path::new("/usr/bin/cargo").is_file() {
            assert_eq!(tool.level, Level::Ok);
        } else {
            assert_eq!(tool.level, Level::Warn);
            assert!(tool.fix[0].contains(&host.display().to_string()));
        }
        // Shown to the agent as a tool folder, it is there.
        let tools = [host.clone()];
        let reach = Reach {
            tools: &tools,
            egress: &[],
            host_path: None,
        };
        assert_eq!(
            find(&super::checks(&t.0, &reach, &Ok(())), "tools")
                .unwrap()
                .level,
            Level::Ok
        );
    }

    #[test]
    fn a_program_in_the_bin_of_a_tool_folder_is_reachable() {
        let t = repo("tools-bin", &[("README", "x\n")]);
        let folder = t.0.join("toolchain");
        std::fs::create_dir_all(folder.join("bin")).unwrap();
        let program = "workroom-test-only-tool";
        std::fs::write(folder.join("bin").join(program), "").unwrap();
        let found =
            reachable(program, std::slice::from_ref(&folder)).expect("found in the folder's bin");
        assert_eq!(found, std::fs::canonicalize(folder.join("bin")).unwrap());
        // A folder without a bin keeps its programs at its top, as before.
        let flat = t.0.join("flat");
        std::fs::create_dir_all(&flat).unwrap();
        std::fs::write(flat.join(program), "").unwrap();
        assert!(reachable(program, &[flat]).is_some());
    }

    #[test]
    fn a_tool_in_the_bin_of_a_tool_folder_is_not_reported_missing() {
        let t = repo(
            "tools-bin-check",
            &[("Cargo.toml", "[package]\nname = \"x\"\n")],
        );
        let folder = t.0.join("toolchain");
        std::fs::create_dir_all(folder.join("bin")).unwrap();
        std::fs::write(folder.join("bin/cargo"), "").unwrap();
        let tools = [folder.clone()];
        let reach = Reach {
            tools: &tools,
            egress: &[],
            host_path: None,
        };
        let checks = checks(&t.0, &reach, &Ok(()));
        let tool = find(&checks, "tools").unwrap();
        assert_eq!(tool.level, Level::Ok, "{}", tool.said);
    }

    #[test]
    fn packages_need_their_registry_on_the_network_list() {
        let t = repo("pkgs", &[("package.json", "{}\n")]);
        let only_model = [("api.anthropic.com".to_string(), 443)];
        let reach = Reach {
            tools: &[],
            egress: &only_model,
            host_path: None,
        };
        let p = find(&checks(&t.0, &reach, &Ok(())), "packages")
            .unwrap()
            .clone();
        assert_eq!(p.level, Level::Warn);
        assert!(
            p.said.contains("reach only api.anthropic.com:443"),
            "{}",
            p.said
        );
        assert!(p.fix[0].contains("registry.npmjs.org:443"));
        let with = [
            ("api.anthropic.com".to_string(), 443),
            ("registry.npmjs.org".to_string(), 443),
        ];
        let reach = Reach {
            tools: &[],
            egress: &with,
            host_path: None,
        };
        assert_eq!(
            find(&checks(&t.0, &reach, &Ok(())), "packages")
                .unwrap()
                .level,
            Level::Ok
        );
    }
}
