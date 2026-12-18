//! `workroom doctor`: what this machine needs for Workroom, checked one by one, with the fix for each failure.
//! It changes nothing and runs nothing as another user: a fix that needs `sudo` is printed for a person to run.
//!
//!   workroom doctor [--json] [--home DIR] [--port N]
//!
//! `workroom start` runs the checks of the machine (the ones that do not depend on settings) and will not start
//! while one of them fails.

use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

use fence::bwrap::{Caps, DEFAULT_BWRAP, SYSTEMD_RUN};
use fence::session::{Outcome, Session, Start, SYSTEMCTL};
use fence::Backend;

use crate::settings::{self, Settings};

/// The programs and files the checks look at. Always the system's own: the fence runs these by their paths and
/// never looks on PATH. A test names stand-ins.
pub struct Places {
    pub git: PathBuf,
    pub bwrap: PathBuf,
    /// Inside the sandbox only the system's own `/usr` is shown, so this is the one the bridge to the proxy uses.
    pub socat: PathBuf,
    pub systemctl: PathBuf,
    pub systemd_run: PathBuf,
    pub userns_switch: PathBuf,
    /// Where the sandbox trial makes its folder. Not under /tmp: the sandbox puts an empty /tmp of its own.
    pub trial_base: PathBuf,
}

impl Places {
    pub fn system() -> Places {
        Places {
            git: "/usr/bin/git".into(),
            bwrap: DEFAULT_BWRAP.into(),
            socat: "/usr/bin/socat".into(),
            systemctl: SYSTEMCTL.into(),
            systemd_run: SYSTEMD_RUN.into(),
            userns_switch: "/proc/sys/kernel/apparmor_restrict_unprivileged_userns".into(),
            trial_base: std::env::var_os("TMPDIR")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute() && !p.starts_with("/tmp"))
                .unwrap_or_else(|| PathBuf::from("/var/tmp")),
        }
    }
}
/// Below this much free space in the data folder, a task's copy may not fit.
pub(crate) const LOW_SPACE: u64 = 2 << 30;

pub use crate::checks::{blocking, check, Check, Status};

/// Run a program with no input and read the first line it prints, waiting at most `wait`.
fn first_line(program: &Path, args: &[&str], wait: Duration) -> Result<String, String> {
    let crate::ask::Printed {
        status,
        stdout,
        stderr,
    } = crate::ask::ask(program, args, wait, &[], None)?;
    let mut out = stdout;
    out.push_str(&stderr);
    let line = out
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_string();
    if status.success() {
        Ok(line)
    } else {
        Err(if line.is_empty() {
            format!("it ended with {status}")
        } else {
            line
        })
    }
}

/// Which package tool this Linux uses, from `/etc/os-release`.
fn package_tool() -> Option<&'static str> {
    let text = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let field = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(&format!("{name}=")))
            .map(|v| v.trim_matches('"').to_string())
            .unwrap_or_default()
    };
    let ids = format!("{} {}", field("ID"), field("ID_LIKE"));
    let has = |w: &str| ids.split_whitespace().any(|x| x == w);
    if has("debian") || has("ubuntu") {
        Some("sudo apt-get install")
    } else if has("fedora") || has("rhel") || has("centos") {
        Some("sudo dnf install")
    } else if has("arch") {
        Some("sudo pacman -S")
    } else if has("suse") || has("opensuse") {
        Some("sudo zypper install")
    } else if has("alpine") {
        Some("sudo apk add")
    } else {
        None
    }
}

fn install_line(package: &str) -> String {
    match package_tool() {
        Some(tool) => format!("{tool} {package}"),
        None => format!("install the package `{package}` with your system's package manager"),
    }
}

/// The AppArmor profile that lets only the system's bubblewrap make user namespaces. Ubuntu documents this way of
/// lifting its restriction for one program; it lasts across reboots.
pub const BWRAP_PROFILE: &str = "abi <abi/4.0>,
include <tunables/global>

profile bwrap /usr/bin/bwrap flags=(unconfined) {
  userns,
  include if exists <local/bwrap>
}
";

/// Is Ubuntu's restriction on unprivileged user namespaces switched on?
fn userns_restricted(switch: &Path) -> bool {
    std::fs::read_to_string(switch).is_ok_and(|t| t.trim() == "1")
}

/// The fixes for a bubblewrap that cannot make a user namespace while the restriction is on: the narrow one first.
fn apparmor_fix() -> Vec<String> {
    let mut lines = vec![
        "Ubuntu's AppArmor restriction on user namespaces is on, and bubblewrap needs one."
            .to_string(),
        "The narrow fix lets only /usr/bin/bwrap make them, and lasts across reboots:".to_string(),
        "  sudo tee /etc/apparmor.d/bwrap > /dev/null <<'EOF'".to_string(),
    ];
    lines.extend(BWRAP_PROFILE.lines().map(|l| format!("  {l}")));
    lines.push("  EOF".to_string());
    lines.push("  sudo systemctl reload apparmor".to_string());
    lines.push("The broad fix lets every program make them, until the next reboot:".to_string());
    lines.push("  sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0".to_string());
    lines.push(
        "More: https://ubuntu.com/blog/ubuntu-23-10-restricted-unprivileged-user-namespaces"
            .to_string(),
    );
    lines
}

/// Start a fenced `true`, with no network, as a task's agent would be started, and say how it ended.
fn sandbox_trial(fence_bin: &Path, bwrap: &Path, base: &Path) -> Result<(), String> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = base.join(format!("workroom-doctor-{}-{n}", std::process::id()));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(|e| {
            format!(
                "cannot make a folder for the trial in {}: {e}",
                base.display()
            )
        })?;
    let dir = std::fs::canonicalize(&dir).map_err(|e| e.to_string())?;
    let result = (|| {
        let mut start = Start::new(Backend::Bwrap, "doctor", &dir, fence_bin);
        start.bwrap = Some(bwrap.to_path_buf());
        let mut session = Session::start(start).map_err(|e| e.to_string())?;
        let mut run = session
            .command(&["/usr/bin/true".into()], crate::engine::now())
            .map_err(|e| e.to_string())?;
        let out = run
            .command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("the fence program could not be started: {e}"))?;
        let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let outcome = session.outcome(&run, out.status);
        let _ = session.discard();
        match outcome {
            Outcome::Program(0) => Ok(()),
            Outcome::Program(code) => Err(format!("the fenced program ended with {code}: {said}")),
            Outcome::Fence(why) => Err(if said.is_empty() {
                why
            } else {
                format!("{why}: {said}")
            }),
            Outcome::Killed(sig) => Err(format!("the sandbox was ended by signal {sig}")),
            Outcome::Unrecorded(code) => Err(format!("the sandbox ended with {code}: {said}")),
        }
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// The checks of the machine: what every agent needs, whatever the settings. `fence_bin` is the sandbox program.
pub fn machine(fence_bin: &Path, at: &Places) -> Vec<Check> {
    let mut out = Vec::new();
    out.push(if cfg!(target_os = "linux") {
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
        check(
            "linux",
            Status::Pass,
            format!("Linux, kernel {}", kernel.trim()),
            vec![],
        )
    } else {
        check(
            "linux",
            Status::Fail,
            "this is not Linux: the sandbox is built on Linux namespaces",
            vec![],
        )
    });
    out.push(
        match first_line(&at.git, &["--version"], Duration::from_secs(10)) {
            Ok(v) => check("git", Status::Pass, v, vec![]),
            Err(e) => check(
                "git",
                Status::Fail,
                format!("{} cannot be run: {e}", at.git.display()),
                vec![install_line("git")],
            ),
        },
    );
    let bwrap = at.bwrap.as_path();
    let have_bwrap = match Caps::read(bwrap, &[]) {
        Ok(caps) => {
            let version =
                first_line(bwrap, &["--version"], Duration::from_secs(10)).unwrap_or_default();
            out.push(if caps.disable_userns {
                check("bubblewrap", Status::Pass, version, vec![])
            } else {
                check(
                    "bubblewrap",
                    Status::Warn,
                    format!("{version}: it cannot keep a sandboxed program from making user namespaces of its own (0.8.0 and later can)"),
                    vec!["A known gap, not a stop. A newer bubblewrap closes it.".into()],
                )
            });
            true
        }
        Err(_) if !bwrap.exists() => {
            out.push(check(
                "bubblewrap",
                Status::Fail,
                format!(
                    "bubblewrap is not installed ({} is missing)",
                    bwrap.display()
                ),
                vec![install_line("bubblewrap")],
            ));
            false
        }
        Err(e) => {
            out.push(check(
                "bubblewrap",
                Status::Fail,
                e.to_string(),
                vec![install_line("bubblewrap")],
            ));
            false
        }
    };
    out.push(if !fence_bin.is_file() {
        check(
            "sandbox",
            Status::Fail,
            format!("the sandbox program is missing: {}", fence_bin.display()),
            vec![
                "workroom-fence must be in the same folder as workroom. An install puts both there (scripts/install.sh);".into(),
                "a build from source makes both: cargo build --workspace".into(),
            ],
        )
    } else if !have_bwrap {
        check(
            "sandbox",
            Status::Fail,
            "not tried: bubblewrap is needed first",
            vec![],
        )
    } else {
        match sandbox_trial(fence_bin, bwrap, &at.trial_base) {
            Ok(()) => check(
                "sandbox",
                Status::Pass,
                "a sandboxed program started and ended",
                vec![],
            ),
            Err(why) => check(
                "sandbox",
                Status::Fail,
                format!("a sandboxed program could not start: {why}"),
                if userns_restricted(&at.userns_switch) {
                    apparmor_fix()
                } else {
                    vec![]
                },
            ),
        }
    });
    out.push(if at.socat.is_file() {
        let v = Command::new(&at.socat)
            .arg("-V")
            .stdin(Stdio::null())
            .output()
            .ok()
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .find_map(|l| l.split_once("socat version").map(|(_, v)| v))
                    .map(|v| format!("socat {}", v.split(" on ").next().unwrap_or("").trim()))
            })
            .unwrap_or_else(|| "socat".into());
        check("socat", Status::Pass, v, vec![])
    } else {
        check(
            "socat",
            Status::Fail,
            format!(
                "socat is not installed ({} is missing): an agent's one way to the network needs it",
                at.socat.display()
            ),
            vec![install_line("socat")],
        )
    });
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").is_some();
    out.push(if !runtime || !at.systemd_run.exists() {
        check(
            "systemd",
            Status::Warn,
            "no systemd user session: agents run without a scope of their own, so no memory or process limit holds them",
            vec!["Log in through a session that starts systemd's user manager (a desktop or an SSH login).".into()],
        )
    } else {
        match first_line(&at.systemctl, &["--user", "is-system-running"], Duration::from_secs(10)) {
            Ok(state) => check("systemd", Status::Pass, format!("systemd user manager: {state}"), vec![]),
            // `degraded` and others end with a non-zero code but still answer.
            Err(state) if ["degraded", "starting", "maintenance"].contains(&state.as_str()) => {
                check("systemd", Status::Pass, format!("systemd user manager: {state}"), vec![])
            }
            Err(e) => check(
                "systemd",
                Status::Fail,
                format!("XDG_RUNTIME_DIR is set but the systemd user manager does not answer ({e}): agents would be started in scopes that cannot be made"),
                vec![
                    "Log in again so the user manager starts, or keep it running:".into(),
                    "  sudo loginctl enable-linger $USER".into(),
                ],
            ),
        }
    });
    out
}

pub(crate) fn free_bytes(dir: &Path) -> Option<u64> {
    let mut at = dir;
    while !at.exists() {
        at = at.parent()?;
    }
    rustix::fs::statvfs(at)
        .ok()
        .map(|s| s.f_bavail.saturating_mul(s.f_frsize))
}

fn gigabytes(n: u64) -> String {
    format!("{:.1} GB", n as f64 / (1u64 << 30) as f64)
}

/// What doctor says of the agent program's sign-in file. `set` is what the settings say of it
/// (`agent.login_file`, or WORKROOM_AGENT_LOGIN_FILE), when they say anything. A person who set `none` meant it
/// (an agent on a model server of their own, or with an API key, needs no sign-in): that is no warning. Nor is a
/// sign-in that is not there when new work runs as an account that needs none (`no_sign_in_needed`, its id): a
/// model server of the person's own or an API key.
fn sign_in_check(
    login_file: Option<&Path>,
    set: Option<&str>,
    no_sign_in_needed: Option<&str>,
) -> Check {
    let meant_none = set.is_some_and(|s| s.trim() == "none");
    match login_file {
        Some(f) if !f.exists() => check(
            "sign-in",
            Status::Warn,
            format!("the sign-in file {} is not there, so none is shown to the agent", f.display()),
            vec!["Check the setting agent.login_file, or run `claude` once and sign in.".into()],
        ),
        Some(f) => check(
            "sign-in",
            Status::Pass,
            format!("the agent program's sign-in file is there ({}); Workroom does not open it", f.display()),
            vec![],
        ),
        None if meant_none => check(
            "sign-in",
            Status::Pass,
            "none is shown to the agent, as your settings say (agent.login_file is none). A task on an account \
             with a model server of your own or an API key needs none",
            vec![],
        ),
        None => match no_sign_in_needed {
            Some(id) => check(
                "sign-in",
                Status::Pass,
                format!(
                    "no sign-in file for the agent program was found, and none is needed: new work runs as the \
                     account {id}, on a model server of your own or with an API key"
                ),
                vec![],
            ),
            // Either of two ways will do, and the second needs no sign-in at all: the page's setup has a step for it
            // right after this one.
            None => check(
                "sign-in",
                Status::Warn,
                "no sign-in file for the agent program was found",
                vec![
                    "Either sign in: run `claude` once in a terminal. Workroom never asks for your sign-in and never reads it.".into(),
                    "Or add an account that needs no sign-in, a model server of your own or an API key, and run new work as it: on the page, setup's step Your accounts, or Accounts.".into(),
                    "If the agent signs in another way, this is not a problem. To say that no sign-in is meant: workroom config set agent.login_file none".into(),
                ],
            ),
        },
    }
}

/// The checks that depend on the settings: the agent program, its sign-in, the data folder and the port.
pub fn configured(settings: &Settings, home: Option<&Path>, port: Option<u16>) -> Vec<Check> {
    let mut out = Vec::new();
    let user_home = crate::paths::user_home();
    let shown_home = home
        .map(Path::to_path_buf)
        .or_else(|| settings::home_folder(None, settings));
    match &shown_home {
        None => out.push(check(
            "data folder",
            Status::Fail,
            crate::paths::NO_DATA_FOLDER,
            vec![],
        )),
        Some(dir) => {
            let mut at = dir.as_path();
            while !at.exists() {
                match at.parent() {
                    Some(p) => at = p,
                    None => break,
                }
            }
            let writable = rustix::fs::access(at, rustix::fs::Access::WRITE_OK).is_ok();
            let space = free_bytes(dir);
            let made = if dir.exists() { "" } else { " (will be made)" };
            out.push(match (writable, space) {
                (false, _) => check(
                    "data folder",
                    Status::Fail,
                    format!("{} cannot be written by this user", at.display()),
                    vec!["Pick another: workroom config set home /some/folder".into()],
                ),
                (true, Some(n)) if n < LOW_SPACE => check(
                    "data folder",
                    Status::Warn,
                    format!(
                        "{}{made}: only {} free; each task copies its project",
                        dir.display(),
                        gigabytes(n)
                    ),
                    vec![],
                ),
                (true, Some(n)) => check(
                    "data folder",
                    Status::Pass,
                    format!("{}{made}, {} free", dir.display(), gigabytes(n)),
                    vec![],
                ),
                (true, None) => check(
                    "data folder",
                    Status::Pass,
                    format!("{}{made}", dir.display()),
                    vec![],
                ),
            });
        }
    }
    let data = shown_home.unwrap_or_else(|| PathBuf::from("/nonexistent"));
    // The accounts' sign-ins, which no tool folder may meet. A fault in the accounts themselves is told below, with
    // the agents a task may choose.
    let accounts =
        settings::accounts_of(settings, user_home.as_deref(), &data, &[]).unwrap_or_default();
    let kept = settings::kept_places(&accounts, &|name| settings.var(name));
    // New work runs as an account that needs no sign-in: a model server of the person's own, or an API key.
    let no_sign_in_needed = settings::Agents::of(settings, user_home.as_deref(), &data)
        .ok()
        .and_then(|agents| new_work_needs_no_sign_in(&agents, &settings.project_dirs()));
    let mut entry = None;
    match agent::entry::agent_from_lookup(
        user_home.as_deref(),
        &data,
        &|name| settings.var(name),
        &kept,
    ) {
        Err(why) => out.push(check(
            "agent program",
            Status::Fail,
            why,
            vec![
                "Install Claude Code (https://code.claude.com/docs/en/quickstart):".into(),
                "  curl -fsSL https://claude.ai/install.sh | bash".into(),
            ],
        )),
        Ok(agent) => {
            out.push(
                match first_line(&agent.program, &["--version"], Duration::from_secs(20)) {
                    Ok(v) => check(
                        "agent program",
                        Status::Pass,
                        format!(
                            "{} ({})",
                            agent.program.display(),
                            if v.is_empty() { "no version said" } else { &v }
                        ),
                        vec![],
                    ),
                    Err(e) => check(
                        "agent program",
                        Status::Fail,
                        format!("{} does not answer --version: {e}", agent.program.display()),
                        vec![],
                    ),
                },
            );
            let set = settings.var("WORKROOM_AGENT_LOGIN_FILE");
            out.push(sign_in_check(
                agent.login_file.as_deref(),
                set.as_deref(),
                no_sign_in_needed.as_deref(),
            ));
            entry = Some(agent);
        }
    }
    out.extend(key_accounts(settings, user_home.as_deref(), &data));
    // The agents a task may choose (agent.kinds): one whose program is not found is left out, not a failure.
    let mut other_kinds = entry
        .as_ref()
        .is_some_and(|a| a.kind != agent::kinds::AgentKind::Claude);
    match settings::task_agents(settings, user_home.as_deref(), &data) {
        Err(why) => out.push(check("more agents", Status::Fail, why, vec![])),
        Ok((_, left_out)) if !left_out.is_empty() => out.push(check(
            "more agents",
            Status::Warn,
            left_out.join("; "),
            vec!["Install the program, or take its name out of agent.kinds.".into()],
        )),
        Ok((choices, _)) if !choices.is_empty() => {
            let mut kinds: Vec<&str> = choices.keys().map(|(_, k)| k.as_str()).collect();
            other_kinds |= kinds
                .iter()
                .any(|k| *k != agent::kinds::AgentKind::Claude.word());
            kinds.sort_unstable();
            kinds.dedup();
            out.push(check(
                "more agents",
                Status::Pass,
                format!("a task may also choose {}", kinds.join(", ")),
                vec![],
            ))
        }
        Ok(_) => {}
    }
    if let (Some(agent), Some(home)) = (&entry, user_home.as_deref()) {
        out.extend(sandbox_tools_checks(settings, agent, home, &data, None));
        if other_kinds {
            out.extend(crate::sandbox_tools::home_note(&agent.extra_ro));
        }
    }
    out.extend(budget_checks(settings, user_home.as_deref(), &data));
    match settings::port(port, settings) {
        Err(why) => out.push(check("port", Status::Fail, why, vec![])),
        Ok(p) => out.push(match TcpListener::bind((Ipv4Addr::LOCALHOST, p)) {
            Ok(_) => check(
                "port",
                Status::Pass,
                format!("127.0.0.1:{p} is free"),
                vec![],
            ),
            Err(e) => check(
                "port",
                Status::Warn,
                format!("127.0.0.1:{p} is taken ({e}); a Workroom may be running there already"),
                vec![format!(
                    "Pick another: workroom start --port N, or workroom config set port N"
                )],
            ),
        }),
    }
    out
}

/// The tools and package caches found on this machine that agents are not shown yet, with the settings that show
/// them (`sandbox_tools`). An offer the agent's own rules would refuse is not made.
/// `kinds` keeps what is for those kinds of project only (the first-project checks).
pub fn sandbox_tools_checks(
    settings: &Settings,
    agent: &agent::entry::AgentEntry,
    home: &Path,
    data: &Path,
    kinds: Option<&[&str]>,
) -> Vec<Check> {
    use crate::sandbox_tools::{checks, look, Machine, Shown};
    let accounts = settings::accounts_of(settings, Some(home), data, &[]).unwrap_or_default();
    let kept = settings::kept_places(&accounts, &|name| settings.var(name));
    let var = |name: &str| std::env::var(name).ok();
    let found = look(&Machine { home, var: &var });
    let allowed = |var: &str, value: &str| {
        agent::entry::agent_from_lookup(
            Some(home),
            data,
            &|name| {
                if name == var {
                    Some(value.to_string())
                } else {
                    settings.var(name)
                }
            },
            &kept,
        )
        .map(|_| ())
    };
    let shown = Shown {
        tools: &agent.tools,
        extra_ro: &agent.extra_ro,
    };
    checks(&found, &shown, kinds, &allowed, "workroom config set")
}

/// The budgets of the settings file, one line each: what it limits, and, for one in `usd` or `tokens` on an
/// account whose program does not report that, that it cannot be measured and stops nothing.
fn budget_checks(settings: &Settings, user_home: Option<&Path>, data: &Path) -> Vec<Check> {
    use crate::budgets::{Measure, Scope};
    use agent::kinds::{AgentKind, Protocol};
    let budgets = match settings.budgets() {
        Ok(b) => b,
        Err(why) => return vec![check("budgets", Status::Fail, why, vec![])],
    };
    let accounts = settings::accounts_of(settings, user_home, data, &[]).unwrap_or_default();
    budgets
        .iter()
        .map(|b| {
            let name = "budget";
            let words = format!("{}: {}", b.id, b.in_words());
            let Scope::Account(id) = &b.scope else {
                return check(name, Status::Pass, words, vec![]);
            };
            let account = accounts.iter().find(|a| a.id == *id);
            let kind = account
                .map(|a| a.kind)
                .or_else(|| AgentKind::of_default_login(id));
            let Some(kind) = kind else {
                return check(
                    name,
                    Status::Warn,
                    format!("{words}: there is no account {id}, so it counts nothing"),
                    vec![format!("Name an account of the settings file, or a program's own login: {}", AgentKind::ALL.into_iter().filter_map(|k| AgentKind::of_default_login(k.word())).map(|k| k.word()).collect::<Vec<_>>().join(", "))],
                );
            };
            let own_server = account.is_some_and(|a| a.server.is_some());
            let cannot = match (b.measure, kind.protocol()) {
                (Measure::Turns, _) => None,
                (Measure::Usd, Protocol::Acp) => Some(format!(
                    "{} reports a cost only if it chooses to (over the Agent Client Protocol it is optional)",
                    kind.name()
                )),
                (Measure::Tokens, Protocol::Acp) => Some(format!("{} reports no tokens for a turn", kind.name())),
                (Measure::Usd, _) if own_server => Some(
                    "its model runs on a server of your own, for which no program reports a cost".to_string(),
                ),
                _ => None,
            };
            match cannot {
                None => check(name, Status::Pass, words, vec![]),
                Some(why) => check(
                    name,
                    Status::Warn,
                    format!(
                        "{words}: it may not be measurable, and then it stops nothing: {why}. Workroom works out no price of its own"
                    ),
                    vec!["A budget with measure = \"turns\" can always be counted.".into()],
                ),
            }
        })
        .collect()
}

/// Key accounts: whether each has its key, and which certificate authorities a key's place is checked against.
/// Nothing is said on a machine with no key account and no more authorities named. No key is read into this.
fn key_accounts(settings: &Settings, user_home: Option<&Path>, data: &Path) -> Vec<Check> {
    use crate::keys::{extra_roots, EXTRA_ROOTS};
    let mut out = Vec::new();
    let keyed: Vec<(String, crate::keys::Bound)> =
        settings::accounts_of(settings, user_home, data, &[])
            .unwrap_or_default()
            .iter()
            .filter_map(|a| Some((a.id.clone(), crate::keys::Bound::of(a.server.as_ref()?)?)))
            .collect();
    let more = extra_roots();
    let moved: Vec<(&str, String)> = STORE_VARS
        .iter()
        .filter_map(|name| {
            let value = std::env::var_os(name).filter(|v| !v.is_empty())?;
            Some((*name, value.to_string_lossy().into_owned()))
        })
        .collect();
    if keyed.is_empty() && more.is_none() && moved.is_empty() {
        return out;
    }
    for (id, bound) in &keyed {
        let set = format!("Set it: workroom config account {id} key");
        out.push(match crate::keys::status(data, id) {
            Ok(Some(held)) if held.bound == *bound => check(
                "account key",
                Status::Pass,
                format!(
                    "{id}: a key is kept for {}, outside every sandbox",
                    bound.words()
                ),
                vec![],
            ),
            Ok(Some(held)) => check(
                "account key",
                Status::Warn,
                format!(
                    "{id}: its key was set for {}, and the account now names {}; it is not used",
                    held.bound.words(),
                    bound.words()
                ),
                vec![set],
            ),
            Ok(None) => check(
                "account key",
                Status::Warn,
                format!(
                    "{id}: no key is set for {}; a task of it does not start",
                    bound.words()
                ),
                vec![set],
            ),
            Err(why) => check(
                "account key",
                Status::Warn,
                format!("{id}: {why}"),
                vec![set],
            ),
        });
    }
    out.push(match (proxy::tls_config(more.as_deref()), &more) {
        (Ok((_, roots)), None) => check(
            "certificate authorities",
            Status::Pass,
            format!(
                "a key's place is checked against this machine's {} certificate authorities",
                roots.system
            ),
            vec![],
        ),
        // Said every time: whoever sets it decides which servers a key is trusted to.
        (Ok((_, roots)), Some(file)) => check(
            "certificate authorities",
            Status::Warn,
            format!(
                "{EXTRA_ROOTS} is set: {} more certificate authorities from {} are trusted beside this machine's \
                 {}. A server one of them signed for is taken as a key's place",
                roots.added,
                file.display(),
                roots.system
            ),
            vec![format!(
                "If you did not set it for a gateway of your own, start Workroom without {EXTRA_ROOTS}."
            )],
        ),
        (Err(why), _) => check(
            "certificate authorities",
            // A warning, not a failure: it stops a key account's tasks and nothing else.
            Status::Warn,
            format!("a key's place cannot be checked, so no key is sent: {why}"),
            vec![],
        ),
    });
    out.extend(store_moved(&moved));
    out
}

/// The variables that move the machine's own store of certificate authorities: the key's place is checked against
/// what they name in place of the system's store (they are read as OpenSSL reads them).
const STORE_VARS: [&str; 2] = ["SSL_CERT_FILE", "SSL_CERT_DIR"];

/// A warning when the system's store of certificate authorities is taken from elsewhere: whoever sets the variable
/// decides which servers a key is sent to, and it does not only add, as `WORKROOM_EXTRA_ROOTS` does.
fn store_moved(set: &[(&str, String)]) -> Option<Check> {
    if set.is_empty() {
        return None;
    }
    let named: Vec<String> = set.iter().map(|(n, v)| format!("{n}={v}")).collect();
    Some(check(
        "certificate store",
        Status::Warn,
        format!(
            "{} is set: a key's place is checked against the certificate authorities there, in place of this \
             machine's own store",
            named.join(" and ")
        ),
        vec![format!(
            "If you did not set it on purpose, start Workroom without {}.",
            set.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(" and ")
        )],
    ))
}

/// The checks as lines for a terminal.
pub fn render(checks: &[Check]) -> String {
    let mut text = String::new();
    // The names in one column, as wide as the longest of them.
    let width = checks
        .iter()
        .map(|c| c.name.len())
        .max()
        .unwrap_or(0)
        .max(14);
    for c in checks {
        let word = match c.status {
            Status::Pass => "ok  ",
            Status::Warn => "warn",
            Status::Fail => "FAIL",
        };
        text.push_str(&format!("  {word}  {:<width$} {}\n", c.name, c.words));
        for line in &c.fix {
            text.push_str(&format!("          {line}\n"));
        }
    }
    text
}

/// The sandbox program, beside this one.
pub fn fence_bin() -> Result<PathBuf, String> {
    let exe =
        std::env::current_exe().map_err(|e| format!("cannot find this program's own path: {e}"))?;
    Ok(exe.with_file_name("workroom-fence"))
}

/// Every check, for `doctor` and `setup`.
pub fn all(
    settings: &Settings,
    home: Option<&Path>,
    port: Option<u16>,
) -> Result<Vec<Check>, String> {
    let mut checks = machine(&fence_bin()?, &Places::system());
    checks.extend(configured(settings, home, port));
    Ok(checks)
}

/// How Workroom itself is installed, for `doctor` only: whether `workroom` on PATH is this program, and the service.
/// A port that is taken is said again when the service is what holds it. Never a failure: it runs either way.
fn install_checks(checks: &[Check]) -> Vec<Check> {
    let mut out = Vec::new();
    let this = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::canonicalize(p).ok());
    if let Some(this) = &this {
        let dir = this
            .parent()
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        match crate::service::on_path() {
            Some(p) if p == *this => {}
            Some(p) => out.push(check(
                "install",
                Status::Warn,
                format!("`workroom` on PATH is {}, not this one ({})", p.display(), this.display()),
                vec!["Two copies can differ in version; keep one, or call this one by its path.".into()],
            )),
            None => out.push(check(
                "install",
                Status::Warn,
                format!("{dir} is not on PATH, so `workroom` alone is not found"),
                vec![
                    format!("Add it: export PATH=\"{dir}:$PATH\"  (and the same line in ~/.profile)"),
                    "Or install a copy of its own in ~/.local/bin: scripts/install.sh, or make install in a clone".into(),
                ],
            )),
        }
    }
    let service = crate::service::summary("workroom");
    if let Some(s) = &service {
        let ours = s.words.contains(": active");
        if ours
            && checks
                .iter()
                .any(|c| c.name == "port" && c.status == Status::Warn)
        {
            out.push(check(
                "port",
                Status::Pass,
                "taken by the Workroom service, as it should be",
                vec![],
            ));
        }
    }
    out.extend(service);
    out
}

/// `workroom doctor`.
pub fn main(args: &[String]) -> ExitCode {
    let (mut json_out, mut home, mut port) = (false, None, None);
    let usage = || {
        eprintln!("usage: workroom doctor [--json] [--home DIR] [--port N]");
        ExitCode::from(2)
    };
    let mut it = args.iter();
    while let Some(w) = it.next() {
        match w.as_str() {
            "--json" => json_out = true,
            "--home" => match it.next() {
                Some(d) => home = Some(PathBuf::from(d)),
                None => return usage(),
            },
            "--port" => match it.next().map(|p| p.parse::<u16>()) {
                Some(Ok(p)) => port = Some(p),
                Some(Err(_)) => {
                    eprintln!("workroom doctor: --port takes a port number, 0 to 65535");
                    return ExitCode::from(2);
                }
                None => return usage(),
            },
            _ => return usage(),
        }
    }
    let checks = Settings::load().and_then(|s| all(&s, home.as_deref(), port));
    let mut checks = match checks {
        Ok(c) => c,
        Err(why) => {
            eprintln!("workroom doctor: {why}");
            return ExitCode::FAILURE;
        }
    };
    let more = install_checks(&checks);
    if more.iter().any(|c| c.name == "port") {
        checks.retain(|c| c.name != "port");
    }
    checks.extend(more);
    let n = blocking(&checks);
    if json_out {
        println!("{:#}", crate::checks::list_json(&checks));
    } else {
        println!("workroom doctor\n");
        print!("{}", render(&checks));
        println!();
        match n {
            0 => println!("Nothing blocks Workroom on this machine."),
            1 => println!("1 problem blocks Workroom. Fix it and run `workroom doctor` again."),
            n => println!("{n} problems block Workroom. Fix them and run `workroom doctor` again."),
        }
    }
    if n == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The account new work runs as when nobody chooses, where that needs no sign-in (a model server of the person's own,
/// or an API key) wherever new work is made: with the settings of every project and with each project's own
/// (`dirs`). None where any of them runs as a sign-in, or its default is not offered there now (its program is not
/// found, or the project's own `agent.kinds` leaves it out): there a missing sign-in fails a turn.
fn new_work_needs_no_sign_in(agents: &settings::Agents, dirs: &[String]) -> Option<String> {
    let runs_as = |dir: &str| -> Option<String> {
        let word = agents.default_for(dir).ok()?;
        let agent = agents.of_kind(dir, &word)?;
        agent.server.as_ref()?;
        Some(agent.id.clone())
    };
    let id = runs_as("")?;
    dirs.iter().all(|d| runs_as(d).is_some()).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_script::script;

    #[test]
    fn the_narrow_fix_comes_first_and_names_the_system_bubblewrap() {
        let fix = apparmor_fix().join("\n");
        let narrow = fix.find("/etc/apparmor.d/bwrap").unwrap();
        let broad = fix.find("sysctl").unwrap();
        assert!(narrow < broad, "{fix}");
        assert!(fix.contains("profile bwrap /usr/bin/bwrap"), "{fix}");
        assert!(
            !fix.contains("sudo -n"),
            "the program never runs sudo itself: {fix}"
        );
    }

    #[test]
    fn no_sign_in_is_needed_only_where_all_new_work_runs_as_a_server_account() {
        let dir = std::env::temp_dir().join(format!("workroom-doctor-new-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.toml");
        let base = "[agent]\nprogram = \"/bin/sh\"\nlogin_file = \"none\"\nkinds = \"local\"\ndefault = \"local\"\n\n\
                    [accounts.local]\nkind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"qwen\"\n";
        let asked = |text: &str| {
            std::fs::write(&file, text).unwrap();
            let s = Settings::load_from(Some(file.clone())).unwrap();
            let agents = settings::Agents::of(&s, None, &dir.join("data")).unwrap();
            new_work_needs_no_sign_in(&agents, &s.project_dirs())
        };
        let everywhere = asked(base);
        // A project that runs its own agent runs it with a sign-in, whatever agent.default says.
        let one_project = asked(&format!(
            "{base}\n[projects.\"/srv/x\"]\nagent.kind = \"claude\"\n"
        ));
        // A default that is not offered where new work runs is not what runs there.
        let not_offered = asked(&base.replace("kinds = \"local\"\n", ""));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(everywhere.as_deref(), Some("local"));
        assert_eq!(one_project, None);
        assert_eq!(not_offered, None);
    }

    #[test]
    fn a_sign_in_that_is_none_on_purpose_is_no_warning() {
        let meant = sign_in_check(None, Some("none"), None);
        assert!(
            meant.status == Status::Pass && meant.words.contains("as your settings say"),
            "{}",
            meant.words
        );
        // Nothing set and nothing found is still worth a word, and so is a file that was named and is gone.
        assert!(sign_in_check(None, None, None).status == Status::Warn);
        assert!(sign_in_check(None, Some(""), None).status == Status::Warn);
        let gone = sign_in_check(
            Some(Path::new("/nonexistent/sign-in.json")),
            Some("/nonexistent/sign-in.json"),
            None,
        );
        assert!(
            gone.status == Status::Warn && gone.words.contains("is not there"),
            "{}",
            gone.words
        );
    }

    /// A person who will run new work on a model server of their own is not told only to sign in to Claude: an
    /// account that needs no sign-in will do too, and once new work runs as one, nothing is missing.
    #[test]
    fn no_sign_in_says_an_account_without_one_will_do() {
        let warn = sign_in_check(None, None, None);
        let fix = warn.fix.join("\n");
        assert!(
            warn.status == Status::Warn
                && fix.contains("Either sign in")
                && fix.contains("Or add an account that needs no sign-in, a model server of your own or an API key"),
            "{fix}"
        );
        let local = sign_in_check(None, None, Some("local"));
        assert!(
            local.status == Status::Pass
                && local.words.contains("new work runs as the account local")
                && local.fix.is_empty(),
            "{}",
            local.words
        );
    }

    #[test]
    fn a_store_of_certificate_authorities_taken_from_elsewhere_is_said() {
        assert!(store_moved(&[]).is_none());
        let said = store_moved(&[("SSL_CERT_FILE", "/etc/other/roots.pem".into())]).unwrap();
        assert!(
            said.status == Status::Warn
                && said
                    .words
                    .contains("SSL_CERT_FILE=/etc/other/roots.pem is set")
                && said.words.contains("in place of this machine's own store")
                && said.fix[0].contains("without SSL_CERT_FILE"),
            "{said:?}"
        );
    }

    #[test]
    fn a_failure_is_shown_with_its_fix_and_counted() {
        let checks = vec![
            check("git", Status::Pass, "git version 2.43.0", vec![]),
            check(
                "socat",
                Status::Fail,
                "socat is not installed",
                vec!["sudo apt-get install socat".into()],
            ),
            check("systemd", Status::Warn, "no systemd user session", vec![]),
        ];
        assert_eq!(blocking(&checks), 1);
        let text = render(&checks);
        assert!(text.contains("FAIL  socat"), "{text}");
        assert!(
            text.contains("          sudo apt-get install socat"),
            "{text}"
        );
        assert!(text.contains("warn  systemd"), "{text}");
        let j = crate::checks::list_json(&checks);
        assert_eq!(j["ok"], false);
        assert_eq!(j["checks"][1]["status"], "fail");
    }

    fn scratch(name: &str) -> testdir::TestDir {
        testdir::TestDir::new("workroom-doctor-test", name)
    }

    fn find<'a>(checks: &'a [Check], name: &str) -> &'a Check {
        checks.iter().find(|c| c.name == name).unwrap()
    }

    #[test]
    fn a_machine_without_bubblewrap_socat_or_git_is_told_what_to_install() {
        let dir = scratch("missing");
        let at = Places {
            git: dir.join("git"),
            bwrap: dir.join("bwrap"),
            socat: dir.join("socat"),
            ..Places::system()
        };
        let checks = machine(&dir.join("workroom-fence"), &at);
        for name in ["git", "bubblewrap", "socat", "sandbox"] {
            assert_eq!(
                find(&checks, name).status,
                Status::Fail,
                "{name}: {}",
                render(&checks)
            );
        }
        let text = render(&checks);
        assert!(text.contains("bubblewrap is not installed"), "{text}");
        assert!(
            text.contains("bubblewrap") && text.contains("socat") && text.contains("git"),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_bubblewrap_that_cannot_make_a_namespace_under_the_restriction_gets_the_apparmor_fix() {
        let dir = scratch("userns");
        // It offers every option the profile needs, then fails as Ubuntu's restriction makes it fail.
        let help: String = fence::bwrap::NEEDED
            .iter()
            .map(|o| format!("{o}\n"))
            .collect();
        script(
            &dir.join("bwrap"),
            &format!(
                "case \"$1\" in --help) printf '%s' '{help}'; exit 0;; --version) echo 'bubblewrap 0.9.0'; exit 0;; esac\n\
                 echo 'bwrap: setting up uid map: Permission denied' >&2; exit 1\n"
            ),
        );
        std::fs::write(dir.join("switch"), "1\n").unwrap();
        let at = Places {
            bwrap: dir.join("bwrap"),
            userns_switch: dir.join("switch"),
            // The trial's folder goes in this test's own scratch folder, so the test does not need /var/tmp (a
            // task's check sandbox has none).
            trial_base: dir.to_path_buf(),
            ..Places::system()
        };
        let fence = fence_bin_for_tests();
        let checks = machine(&fence, &at);
        let sandbox = find(&checks, "sandbox");
        if fence.is_file() {
            assert_eq!(sandbox.status, Status::Fail, "{}", render(&checks));
            assert!(sandbox.words.contains("uid map"), "{}", sandbox.words);
            assert!(
                sandbox.fix.join("\n").contains("/etc/apparmor.d/bwrap"),
                "{:?}",
                sandbox.fix
            );
        }
        // Without the restriction the failure is told, with no AppArmor advice.
        std::fs::write(dir.join("switch"), "0\n").unwrap();
        let checks = machine(&fence, &at);
        assert!(find(&checks, "sandbox").fix.is_empty() || !fence.is_file());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The sandbox program cargo built beside the test binary, when it is there.
    fn fence_bin_for_tests() -> PathBuf {
        let exe = std::env::current_exe().unwrap();
        exe.parent()
            .and_then(Path::parent)
            .map(|d| d.join("workroom-fence"))
            .unwrap_or_default()
    }

    #[test]
    fn a_program_that_is_not_there_is_a_failure_with_words() {
        let e = first_line(
            Path::new("/nonexistent/program"),
            &[],
            Duration::from_secs(1),
        )
        .unwrap_err();
        assert!(!e.is_empty());
        let e = first_line(
            Path::new("/bin/sh"),
            &["-c", "echo nope >&2; exit 3"],
            Duration::from_secs(5),
        )
        .unwrap_err();
        assert_eq!(e, "nope");
        let e = first_line(
            Path::new("/bin/sh"),
            &["-c", "sleep 5"],
            Duration::from_millis(200),
        )
        .unwrap_err();
        assert!(e.contains("did not answer"), "{e}");
    }
}
