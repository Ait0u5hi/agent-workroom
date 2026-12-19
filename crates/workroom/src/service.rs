//! `workroom service`: Workroom as a systemd user service, so the page is there after a login or a reboot and comes
//! back by itself when the program ends with a fault.
//!
//!   workroom service install [--name NAME] [--dry-run]
//!   workroom service uninstall | status | start | stop | restart [--name NAME]
//!   workroom service logs [-f] [--name NAME]
//!
//! It writes one unit file, `~/.config/systemd/user/NAME.service` (NAME is `workroom` unless given), that runs this
//! very program with `start`, and asks this user's systemd to start it at login. Nothing runs as root and no system
//! setting changes: keeping it running while nobody is logged in needs `loginctl enable-linger`, which is printed for
//! the person to run, as `doctor` prints its fixes.
//!
//! A user unit does not see the login shell's environment, so the unit carries what `start` would have read from it:
//! the PATH (where the agent programs are found) and every Workroom setting given as an environment variable.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use fence::session::SYSTEMCTL;

use crate::doctor::{self, Status};
use crate::settings::{self, Settings};

const JOURNALCTL: &str = "/usr/bin/journalctl";
const LOGINCTL: &str = "/usr/bin/loginctl";
/// How long `install` waits for the page to answer before it shows the log.
const READY_WAIT: Duration = Duration::from_secs(30);
const DOCS: &str = "https://github.com/BitmancyLabs/agent-workroom#run-it-as-a-service";

/// Variables a person may set for Workroom besides the settings: where the settings file is, and more certificate
/// authorities for key accounts.
const MORE_VARS: [&str; 2] = ["WORKROOM_CONFIG", "WORKROOM_EXTRA_ROOTS"];

/// The folder of this user's own units: `$XDG_CONFIG_HOME/systemd/user`, else `~/.config/systemd/user`.
pub fn unit_dir() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    set("XDG_CONFIG_HOME")
        .map(|d| PathBuf::from(d).join("systemd/user"))
        .or_else(|| set("HOME").map(|h| PathBuf::from(h).join(".config/systemd/user")))
}

/// A unit name of letters, digits, `-`, `_` and `.`, starting with a letter, digit or `_`, so that it is one file and
/// one word to systemctl, and never read as an option.
fn check_name(name: &str) -> Result<(), String> {
    let ok = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok && !name.ends_with(".service") {
        Ok(())
    } else {
        Err(format!(
            "{name:?} cannot be a service's name: use letters, digits, - and _, starting with a letter or digit (without .service)"
        ))
    }
}

/// A word for a unit file, in double quotes: systemd reads `%` as the start of a specifier, `\\` and `"` as quoting,
/// and, in a command line only (`command`), `$` as a variable; each is written so that it stands for itself.
fn quoted(word: &str, command: bool) -> String {
    let mut out = String::from("\"");
    for c in word.chars() {
        match c {
            '%' => out.push_str("%%"),
            '$' if command => out.push_str("$$"),
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The unit file that runs `program start`, with `env` (name, value) set for it.
pub fn unit_text(program: &Path, env: &[(String, String)]) -> String {
    let mut text = String::new();
    text.push_str(
        "# Written by `workroom service install`; it writes this file again each time it is run.\n",
    );
    text.push_str("# The environment below is the one it was run in. `workroom service uninstall` removes this file.\n");
    text.push_str("[Unit]\n");
    text.push_str("Description=Workroom: coding agents run from a page in your browser\n");
    text.push_str(&format!("Documentation={DOCS}\n"));
    // A start that keeps failing (a check of the machine that fails, a port someone else took) stops being retried
    // after five tries in two minutes, and `workroom service status` says so, in place of retrying forever.
    text.push_str("StartLimitIntervalSec=120\nStartLimitBurst=5\n\n");
    text.push_str("[Service]\n");
    text.push_str("Type=exec\n");
    text.push_str(&format!(
        "ExecStart={} start\n",
        quoted(&program.to_string_lossy(), true)
    ));
    for (name, value) in env {
        text.push_str(&format!(
            "Environment={}\n",
            quoted(&format!("{name}={value}"), false)
        ));
    }
    text.push_str("Restart=on-failure\nRestartSec=5\n");
    // Agents run in sandboxes of their own, which end with the program; a stop gives it time to say so.
    text.push_str("TimeoutStopSec=30\n\n");
    text.push_str("[Install]\nWantedBy=default.target\n");
    text
}

/// The environment the unit carries: PATH, and each Workroom variable that is set here.
fn carried_env(get: &dyn Fn(&str) -> Option<String>) -> Vec<(String, String)> {
    let mut env = Vec::new();
    if let Some(path) = get("PATH").filter(|p| !p.is_empty()) {
        env.push(("PATH".to_string(), path));
    }
    let names = settings::SETTINGS.iter().map(|s| s.var).chain(MORE_VARS);
    for name in names {
        if let Some(v) = get(name).filter(|v| !v.is_empty()) {
            env.push((name.to_string(), v));
        }
    }
    env
}

/// The `workroom` that PATH finds, by its real path.
pub fn on_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join("workroom"))
        .find(|p| p.is_file())
        .map(|p| std::fs::canonicalize(&p).unwrap_or(p))
}

/// How a person types this program: `workroom` when PATH finds this very one, else its path.
pub fn this_command() -> String {
    let this = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::canonicalize(p).ok());
    match (this, on_path()) {
        (Some(t), Some(p)) if t == p => "workroom".into(),
        (Some(t), _) => t.display().to_string(),
        (None, _) => "workroom".into(),
    }
}

/// Does this user's systemd manager answer?
fn manager_answers() -> Result<(), String> {
    if std::env::var_os("XDG_RUNTIME_DIR").is_none() || !Path::new(SYSTEMCTL).exists() {
        return Err("there is no systemd user session here (XDG_RUNTIME_DIR is not set, or there is no systemctl)".into());
    }
    match crate::ask::ask(
        Path::new(SYSTEMCTL),
        &["--user", "is-system-running"],
        Duration::from_secs(10),
        &[],
        None,
    ) {
        Ok(p) => {
            let state = p.stdout.trim().to_string();
            if p.status.success()
                || ["degraded", "starting", "maintenance"].contains(&state.as_str())
            {
                Ok(())
            } else if state.is_empty() {
                Err(format!(
                    "this user's systemd manager does not answer: {}",
                    p.stderr.trim()
                ))
            } else {
                Err(format!("this user's systemd manager is {state}"))
            }
        }
        Err(e) => Err(format!("systemctl --user could not be asked: {e}")),
    }
}

/// `systemctl --user WORDS`, its output passed through.
fn systemctl(words: &[&str]) -> Result<(), String> {
    let status = Command::new(SYSTEMCTL)
        .arg("--user")
        .args(words)
        .stdin(Stdio::null())
        .status()
        .map_err(|e| format!("systemctl could not be started: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "systemctl --user {} ended with {status}",
            words.join(" ")
        ))
    }
}

/// One word from `systemctl --user VERB UNIT` (is-active, is-enabled), whatever its exit code.
fn state_of(verb: &str, unit: &str) -> String {
    crate::ask::ask(
        Path::new(SYSTEMCTL),
        &["--user", verb, "--", unit],
        Duration::from_secs(10),
        &[],
        None,
    )
    .map(|p| p.stdout.trim().to_string())
    .unwrap_or_default()
}

/// Is lingering on for this user, so that the user's systemd, and the service, runs while nobody is logged in?
/// logind keeps a file of that name for each user it is on for.
pub fn lingers(user: &str) -> bool {
    Path::new("/var/lib/systemd/linger").join(user).exists()
}

fn user_name() -> Option<String> {
    std::env::var("USER")
        .ok()
        .filter(|u| !u.is_empty())
        .or_else(|| std::env::var("LOGNAME").ok().filter(|u| !u.is_empty()))
}

/// What to say about lingering, when it is off.
pub fn linger_lines() -> Vec<String> {
    vec![
        "Lingering is off for you, so the service stops when you log out and starts at your next login.".into(),
        "To keep it running while you are logged out, and start it at boot:".into(),
        format!(
            "  sudo {LOGINCTL} enable-linger {}",
            user_name().unwrap_or_else(|| "$USER".into())
        ),
    ]
}

/// Where the page answers: its address and port as `start` will take them from the settings.
fn page_place(settings: &Settings) -> Result<(IpAddr, u16), String> {
    let host = settings::host(None, settings)?;
    let port = settings::port(None, settings)?;
    // Listening on every address includes this machine's own.
    let ask_at = if host.is_unspecified() {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    } else {
        host
    };
    Ok((ask_at, port))
}

/// Ask the page for its health, as a monitor on this machine would. Some(status word) when it answered.
pub fn health(at: IpAddr, port: u16) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&(at, port).into(), Duration::from_secs(2)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let host = match at {
        IpAddr::V6(a) => format!("[{a}]:{port}"),
        IpAddr::V4(a) => format!("{a}:{port}"),
    };
    write!(
        s,
        "GET /api/health HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut text = String::new();
    let _ = s.take(256 << 10).read_to_string(&mut text);
    if !text.starts_with("HTTP/1.") {
        return None;
    }
    let body = text.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
    Some(match serde_json::from_str::<serde_json::Value>(body) {
        Ok(v) if v["status"].is_string() => health_words(&v),
        _ => text.lines().next().unwrap_or("").to_string(),
    })
}

/// A health answer in words: its status, and what each check that did not pass said.
fn health_words(v: &serde_json::Value) -> String {
    let status = v["status"].as_str().unwrap_or("?");
    let notes: Vec<&str> = v["checks"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .filter_map(|c| c.as_array()?.first())
        .filter(|c| c["status"].as_str() != Some("pass"))
        .filter_map(|c| c["output"].as_str())
        .collect();
    if notes.is_empty() {
        status.to_string()
    } else {
        format!("{status}: {}", notes.join("; "))
    }
}

fn page_url(at: IpAddr, port: u16) -> String {
    match at {
        IpAddr::V6(a) => format!("http://[{a}]:{port}/"),
        IpAddr::V4(a) => format!("http://{a}:{port}/"),
    }
}

/// The last lines of the service's log, for a start that did not come up.
fn recent_log(unit: &str) {
    let _ = Command::new(JOURNALCTL)
        .args(["--user", "-u", unit, "-n", "30", "--no-pager", "-o", "cat"])
        .stdin(Stdio::null())
        .status();
}

struct Words {
    name: String,
    dry_run: bool,
    follow: bool,
}

fn parse(verb: &str, args: &[String]) -> Result<Words, String> {
    let mut w = Words {
        name: "workroom".into(),
        dry_run: false,
        follow: false,
    };
    let mut words = crate::cmdline::Words::new(args);
    while let Some(a) = words.next() {
        match a {
            "--name" => {
                w.name = words.value_or("--name needs a name")?;
                check_name(&w.name)?;
            }
            "--dry-run" if verb == "install" => w.dry_run = true,
            "-f" | "--follow" if verb == "logs" => w.follow = true,
            other => return Err(format!("unknown word {other}")),
        }
    }
    Ok(w)
}

const USAGE: &str = "usage: workroom service install [--name NAME] [--dry-run] | uninstall | status | start | stop | restart | logs [-f]  (each takes --name NAME)";

/// `workroom service`.
pub fn main(args: &[String]) -> ExitCode {
    let Some(verb) = args.first().map(String::as_str) else {
        return crate::cmdline::usage(USAGE);
    };
    let words = match parse(verb, &args[1..]) {
        Ok(w) => w,
        Err(why) => return crate::cmdline::usage(&format!("workroom service: {why}\n{USAGE}")),
    };
    let done = match verb {
        "install" => install(&words),
        "uninstall" => uninstall(&words),
        "status" => status(&words),
        "start" | "stop" | "restart" => pass_on(verb, &words),
        "logs" => logs(&words),
        _ => return crate::cmdline::usage(USAGE),
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(why) => crate::cmdline::failed(&format!("service {verb}"), why),
    }
}

fn unit_file(name: &str) -> Result<PathBuf, String> {
    Ok(unit_dir()
        .ok_or("HOME is not set, so there is no folder for user units")?
        .join(format!("{name}.service")))
}

/// Is this program a build inside a cargo `target` folder, which the next build replaces?
fn in_build_folder(program: &Path) -> bool {
    let parts: Vec<_> = program
        .components()
        .map(|c| c.as_os_str().to_owned())
        .collect();
    parts
        .windows(2)
        .any(|w| w[0] == "target" && (w[1] == "release" || w[1] == "debug"))
}

fn install(w: &Words) -> Result<bool, String> {
    let program = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|e| format!("cannot find this program's own path: {e}"))?;
    let file = unit_file(&w.name)?;
    let unit = format!("{}.service", w.name);
    let env = carried_env(&|n| std::env::var(n).ok());
    let text = unit_text(&program, &env);
    if w.dry_run {
        println!("Would write {}:\n", file.display());
        print!("{text}");
        println!("\nthen: systemctl --user daemon-reload; systemctl --user enable {unit}; systemctl --user restart {unit}");
        return Ok(true);
    }
    manager_answers().map_err(|why| {
        format!(
            "{why}.\n  A service needs systemd's user manager, which a container or WSL often does not have.\n  \
             Run Workroom in a terminal instead (workroom start), or in tmux or screen to keep it after you leave."
        )
    })?;
    // The same checks `start` makes. A service that cannot start would only be restarted and fail again.
    let settings = Settings::load()?;
    let mut checks = doctor::all(&settings, None, None)?;
    let (at, port) = page_place(&settings)?;
    // On an address other machines reach, with no page password yet, `start` prints a one-time link that chooses it.
    // Printed by a service, it would go to the journal, where its readers could use it first and you would not see it.
    let host = settings::host(None, &settings)?;
    if !host.is_loopback() && !crate::password::is_set(settings.path.as_deref()) {
        return Err(format!(
            "not installed: the page would listen on {host}, and there is no page password yet. A service would \
             print the one-time link that chooses it into the journal, where you would not see it.\n  Choose one \
             first, then run this again: workroom password set"
        ));
    }
    let ours_running = state_of("is-active", &unit) == "active";
    // The port check is a warning in `doctor`; for a service it decides, unless it is this service that holds it.
    if ours_running {
        checks.retain(|c| c.name != "port");
    }
    let blocking: Vec<_> = checks
        .iter()
        .filter(|c| c.status == Status::Fail || (c.name == "port" && c.status == Status::Warn))
        .cloned()
        .collect();
    if !blocking.is_empty() {
        eprint!("{}", doctor::render(&blocking));
        return Err(
            "not installed: the service would not start. Fix the above and run this again".into(),
        );
    }
    let dir = file.parent().expect("a unit file is in a folder");
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let before = std::fs::read_to_string(&file).ok();
    let tmp = file.with_extension("service.new");
    std::fs::write(&tmp, &text)
        .and_then(|_| std::fs::rename(&tmp, &file))
        .map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    println!(
        "{} {}",
        match &before {
            None => "Wrote",
            Some(b) if *b == text => "Kept",
            Some(_) => "Updated",
        },
        file.display()
    );
    println!("  runs:  {} start", program.display());
    let named: Vec<&str> = env.iter().map(|(n, _)| n.as_str()).collect();
    println!("  with:  {} (as set here now)", named.join(", "));
    if in_build_folder(&program) {
        println!(
            "  note:  this is a build in a cargo target folder, which the next build replaces under the service.\n          \
             `make install` or scripts/install.sh puts a copy of its own in ~/.local/bin; run `service install` from there."
        );
    }
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", "--quiet", "--", &unit])?;
    // A restart, not a start: one that already runs then takes the program and unit as they are now.
    systemctl(&["restart", "--", &unit])?;
    let started = Instant::now();
    let mut answer = None;
    while started.elapsed() < READY_WAIT {
        answer = health(at, port);
        if answer.is_some() || state_of("is-active", &unit) == "failed" {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    match answer {
        Some(state) => {
            println!(
                "\nWorkroom runs as the service {unit}, at {}",
                page_url(at, port)
            );
            println!("  health: {state} (GET /api/health)");
        }
        None => {
            eprintln!(
                "\nThe service did not answer at {} within {} seconds. Its log:\n",
                page_url(at, port),
                READY_WAIT.as_secs()
            );
            recent_log(&unit);
            return Ok(false);
        }
    }
    if !user_name().is_some_and(|u| lingers(&u)) {
        println!();
        for l in linger_lines() {
            println!("{l}");
        }
    }
    println!(
        "\n  workroom service status   whether it runs\n  workroom service logs -f  what it prints\n  workroom service restart  after an update (it ends any agent at work)\n  workroom service uninstall"
    );
    Ok(true)
}

fn uninstall(w: &Words) -> Result<bool, String> {
    let file = unit_file(&w.name)?;
    let unit = format!("{}.service", w.name);
    if !file.exists() {
        println!("There is no {} : nothing to take out.", file.display());
        return Ok(true);
    }
    if manager_answers().is_ok() {
        systemctl(&["disable", "--now", "--quiet", "--", &unit])?;
    }
    std::fs::remove_file(&file).map_err(|e| format!("cannot remove {}: {e}", file.display()))?;
    if manager_answers().is_ok() {
        systemctl(&["daemon-reload"])?;
    }
    println!(
        "Stopped {unit} and removed {}. Your data and settings are kept.",
        file.display()
    );
    Ok(true)
}

/// What `status` and `doctor` say of the service: None when there is no unit file.
pub fn summary(name: &str) -> Option<doctor::Check> {
    let file = unit_file(name).ok()?;
    if !file.exists() {
        return None;
    }
    let unit = format!("{name}.service");
    let reach = manager_answers();
    let (active, enabled) = match &reach {
        Ok(()) => (state_of("is-active", &unit), state_of("is-enabled", &unit)),
        Err(_) => (String::new(), String::new()),
    };
    let lingering = user_name().is_some_and(|u| lingers(&u));
    let said = format!(
        "{unit}: {}{}{}",
        if active.is_empty() {
            "state unknown"
        } else {
            &active
        },
        if enabled.is_empty() {
            String::new()
        } else {
            format!(", {enabled}")
        },
        if lingering { ", lingering" } else { "" }
    );
    Some(match (&reach, active.as_str()) {
        (Err(why), _) => doctor::check(
            "service",
            Status::Warn,
            format!("{unit} is installed, but {why}"),
            vec![],
        ),
        (_, "active") if !lingering && enabled == "enabled" => {
            doctor::check("service", Status::Warn, said, linger_lines())
        }
        (_, "active" | "activating" | "reloading") => {
            doctor::check("service", Status::Pass, said, vec![])
        }
        _ => doctor::check(
            "service",
            Status::Warn,
            said,
            vec![
                format!("See why: workroom service logs{}", name_flag(name)),
                format!("Start it: workroom service start{}", name_flag(name)),
            ],
        ),
    })
}

fn name_flag(name: &str) -> String {
    if name == "workroom" {
        String::new()
    } else {
        format!(" --name {name}")
    }
}

fn status(w: &Words) -> Result<bool, String> {
    let Some(check) = summary(&w.name) else {
        println!(
            "There is no service {}: Workroom runs only when you start it.\n  To run it as one: workroom service install{}",
            w.name,
            name_flag(&w.name)
        );
        return Ok(false);
    };
    print!("{}", doctor::render(std::slice::from_ref(&check)));
    if let Ok(settings) = Settings::load() {
        if let Ok((at, port)) = page_place(&settings) {
            match health(at, port) {
                Some(state) => println!("  page: {} (health: {state})", page_url(at, port)),
                None => println!("  page: nothing answers at {}", page_url(at, port)),
            }
        }
    }
    Ok(check.status == Status::Pass)
}

fn pass_on(verb: &str, w: &Words) -> Result<bool, String> {
    let file = unit_file(&w.name)?;
    if !file.exists() {
        return Err(format!(
            "there is no service {} (no {}): install it with workroom service install{}",
            w.name,
            file.display(),
            name_flag(&w.name)
        ));
    }
    manager_answers()?;
    systemctl(&[verb, "--", &format!("{}.service", w.name)])?;
    Ok(true)
}

fn logs(w: &Words) -> Result<bool, String> {
    let unit = format!("{}.service", w.name);
    let mut args = vec!["--user", "-u", &unit, "--no-pager", "-o", "short-iso"];
    if w.follow {
        args.extend(["-f", "-n", "50"]);
    } else {
        args.extend(["-n", "200"]);
    }
    let status = Command::new(JOURNALCTL)
        .args(&args)
        .status()
        .map_err(|e| format!("journalctl could not be started: {e}"))?;
    Ok(status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_verb_takes_only_its_own_options() {
        let read = |verb: &str, words: &[&str]| {
            parse(
                verb,
                &words.iter().map(|w| w.to_string()).collect::<Vec<_>>(),
            )
        };
        let w = read("install", &["--name", "wr-2", "--dry-run"]).unwrap();
        assert_eq!(
            (w.name.as_str(), w.dry_run, w.follow),
            ("wr-2", true, false)
        );
        assert!(read("logs", &["-f"]).unwrap().follow);
        assert_eq!(read("status", &[]).unwrap().name, "workroom");
        assert_eq!(
            read("status", &["--name"]).err().unwrap(),
            "--name needs a name"
        );
        assert_eq!(
            read("logs", &["--dry-run"]).err().unwrap(),
            "unknown word --dry-run"
        );
        assert_eq!(read("install", &["-f"]).err().unwrap(), "unknown word -f");
    }

    #[test]
    fn the_unit_runs_this_program_with_the_environment_it_was_given() {
        let env = vec![
            ("PATH".to_string(), "/opt/a/.local/bin:/usr/bin".to_string()),
            ("WORKROOM_PORT".to_string(), "7481".to_string()),
        ];
        let text = unit_text(Path::new("/opt/a/.local/bin/workroom"), &env);
        assert!(
            text.contains("ExecStart=\"/opt/a/.local/bin/workroom\" start\n"),
            "{text}"
        );
        assert!(
            text.contains("Environment=\"PATH=/opt/a/.local/bin:/usr/bin\"\n"),
            "{text}"
        );
        assert!(
            text.contains("Environment=\"WORKROOM_PORT=7481\"\n"),
            "{text}"
        );
        assert!(text.contains("Restart=on-failure\n"), "{text}");
        assert!(text.contains("WantedBy=default.target\n"), "{text}");
        // Retrying stops after a few failed starts in a row, so a start that cannot work does not loop for ever.
        assert!(text.contains("StartLimitBurst=5\n"), "{text}");
    }

    #[test]
    fn what_systemd_would_read_as_a_specifier_or_a_variable_stands_for_itself() {
        assert_eq!(quoted("/opt/100%/bin", true), "\"/opt/100%%/bin\"");
        assert_eq!(quoted("a$HOME", true), "\"a$$HOME\"");
        // In Environment= a `$` means nothing to systemd, so it is written as it is.
        assert_eq!(quoted("PATH=/opt/a$b", false), "\"PATH=/opt/a$b\"");
        assert_eq!(quoted("100%", false), "\"100%%\"");
        assert_eq!(quoted("say \"hi\"\\", true), "\"say \\\"hi\\\"\\\\\"");
        assert_eq!(
            quoted("/my folder/workroom", true),
            "\"/my folder/workroom\""
        );
    }

    #[test]
    fn the_unit_carries_path_and_the_workroom_variables_and_nothing_else() {
        let env = carried_env(&|n| match n {
            "PATH" => Some("/usr/local/bin:/usr/bin".into()),
            "WORKROOM_HOME" => Some("/srv/wr".into()),
            "WORKROOM_CONFIG" => Some("/srv/wr.toml".into()),
            "WORKROOM_AGENT_PROGRAM" => Some("".into()),
            "ANTHROPIC_API_KEY" | "HOME" | "SSH_AUTH_SOCK" => Some("not for the unit".into()),
            _ => None,
        });
        let names: Vec<&str> = env.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["PATH", "WORKROOM_HOME", "WORKROOM_CONFIG"]);
    }

    #[test]
    fn health_says_why_it_is_not_a_pass() {
        let v = serde_json::json!({"status": "warn", "checks": {
            "consent:accepted": [{"status": "warn", "output": "not accepted"}],
            "database:responsive": [{"status": "pass"}],
        }});
        assert_eq!(health_words(&v), "warn: not accepted");
        assert_eq!(
            health_words(&serde_json::json!({"status": "pass", "checks": {}})),
            "pass"
        );
    }

    #[test]
    fn a_name_is_one_plain_word() {
        assert!(check_name("workroom").is_ok());
        assert!(check_name("workroom-test_2").is_ok());
        for bad in [
            "",
            "../x",
            "a b",
            "x.service",
            ".hidden",
            "a/b",
            "a;b",
            "-Hhost",
            "--user",
            "-x",
        ] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_cargo_build_is_told_apart_from_an_installed_copy() {
        assert!(in_build_folder(Path::new(
            "/src/wr/target/release/workroom"
        )));
        assert!(in_build_folder(Path::new("/src/wr/target/debug/workroom")));
        assert!(!in_build_folder(Path::new("/opt/a/.local/bin/workroom")));
        assert!(!in_build_folder(Path::new("/opt/target/workroom")));
    }

    #[test]
    fn the_linger_fix_is_for_a_person_to_run() {
        let lines = linger_lines().join("\n");
        assert!(lines.contains("loginctl enable-linger"), "{lines}");
        assert!(lines.contains("sudo "), "{lines}");
    }
}
