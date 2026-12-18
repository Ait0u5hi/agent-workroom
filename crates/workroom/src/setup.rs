//! `workroom setup`: the first run in a terminal. The checks, then the settings, then "Before you start". It can be
//! run again at any time: it keeps what is set and asks only what it cannot find out.
//!
//!   workroom setup [--accept VERSION] [--home DIR]
//!
//! It never runs `sudo` and never changes the system: a fix is printed for a person to run, and the checks run again
//! the next time. It never asks for the agent's sign-in: it can start the agent program itself, in this terminal,
//! for the person to sign in there.

use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use crate::checks::Status;
use crate::consent;
use crate::doctor;
use crate::settings::{self, Settings, Source};

fn ask(question: &str) -> Option<String> {
    print!("{question} ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line.trim().to_string()),
    }
}

fn yes(answer: Option<String>) -> bool {
    answer.is_some_and(|a| ["y", "yes"].contains(&a.to_lowercase().as_str()))
}

fn shown(settings: &Settings, key: &str, default: &str) -> String {
    match settings.get(key) {
        Some((v, Source::Environment)) => format!(
            "{}   (from the environment)",
            if v.is_empty() { "(empty)" } else { &v }
        ),
        Some((v, Source::File)) => {
            if v.is_empty() {
                "(empty)".into()
            } else {
                v
            }
        }
        None => default.to_string(),
    }
}

/// What new work runs as when nobody chooses, and the accounts of the file it could be, in the settings' list. The
/// page's setup has a step for them, with a form that adds one; here they are said, with the command that picks one.
/// Only an account `agent.kinds` offers can be the default (`workroom config set agent.default` refuses another), so
/// the others are said apart, to be offered first.
fn accounts_lines(settings: &Settings) -> String {
    let accounts = settings.account_ids();
    let new_work = shown(settings, settings::AGENT_DEFAULT, "the agent program above");
    let kinds = settings
        .get("agent.kinds")
        .map(|(v, _)| v)
        .unwrap_or_default();
    let offered: Vec<&str> = kinds.split(',').map(str::trim).collect();
    let (can, first): (Vec<String>, Vec<String>) = accounts
        .into_iter()
        .partition(|id| offered.contains(&id.as_str()));
    let listed = match (can.is_empty(), first.is_empty()) {
        (true, true) => {
            "none besides the programs' own logins: add a login, API key or model server on the page (Accounts)"
                .to_string()
        }
        (false, true) => format!(
            "{}; pick one with: workroom config set agent.default ID",
            can.join(", ")
        ),
        (false, false) => format!(
            "{}; pick one with: workroom config set agent.default ID; offer it first (agent.kinds): {}",
            can.join(", "),
            first.join(", ")
        ),
        (true, false) => format!(
            "none offered for new work; offer one first (agent.kinds), then pick it with: workroom config set \
             agent.default ID: {}",
            first.join(", ")
        ),
    };
    format!("  new work as     {new_work}\n  accounts        {listed}\n")
}

/// Where new work reaches, when it runs as another account than the default login (`agent.default`): its own places,
/// as its sandbox is made (`AgentEntry::reaches`), since the network list above is the default login's.
fn new_work_reach(settings: &Settings, data: &Path) -> Option<String> {
    let agents = settings::Agents::of(settings, crate::paths::user_home().as_deref(), data).ok()?;
    let word = agents.default_word("");
    let agent = agents.of_kind("", &word).filter(|_| !word.is_empty())?;
    let places = agent.reaches();
    Some(format!(
        "  new work        reaches {}, as the account {word}; the network list above is the default login's",
        if places.is_empty() {
            "nothing".to_string()
        } else {
            format!("{} only", places.join(", "))
        }
    ))
}

/// The words of `workroom setup`: the version of "Before you start" to accept, and the data folder.
fn parse(args: &[String]) -> Result<(Option<String>, Option<String>), String> {
    let (mut accept, mut home) = (None, None);
    let mut words = crate::cmdline::Words::new(args);
    while let Some(w) = words.next() {
        match w {
            "--accept" => accept = Some(words.value_or("--accept needs the text's version")?),
            "--home" => home = Some(words.value_or("--home needs a folder")?),
            other => {
                return Err(format!(
                    "unknown word {other}; usage: workroom setup [--accept VERSION] [--home DIR]"
                ))
            }
        }
    }
    Ok((accept, home))
}

fn run(args: &[String]) -> Result<bool, String> {
    let (accept, home) = parse(args)?;
    let talk = std::io::stdin().is_terminal();
    let mut settings = Settings::load()?;

    println!("1. This machine\n");
    let checks = doctor::all(&settings, home.as_deref().map(Path::new), None)?;
    print!("{}", doctor::render(&checks));
    let n = doctor::blocking(&checks);
    if n > 0 {
        println!(
            "\n{n} {} first, then run `workroom setup` again. Nothing was changed.",
            if n == 1 {
                "problem needs fixing"
            } else {
                "problems need fixing"
            }
        );
        return Ok(false);
    }

    println!(
        "\n2. Settings ({})\n",
        settings
            .path
            .as_deref()
            .unwrap_or(Path::new("no settings file"))
            .display()
    );
    let data = settings::home_folder(home.clone(), &settings).unwrap_or_default();
    println!("  data folder     {}", data.display());
    println!(
        "  page            127.0.0.1:{}",
        settings::port(None, &settings)?
    );
    println!(
        "  agent program   {}",
        shown(&settings, "agent.program", "`claude` found on PATH")
    );
    print!("{}", accounts_lines(&settings));
    println!(
        "  network         {}",
        shown(&settings, "agent.egress", "api.anthropic.com:443")
    );
    if let Some(line) = new_work_reach(&settings, &data) {
        println!("{line}");
    }
    println!(
        "  tool folders    {}",
        shown(
            &settings,
            "agent.tools",
            "none: agents get the programs in /usr/bin only"
        )
    );
    if talk && settings.get("agent.tools").is_none() {
        let answer = ask("\nDoes your project need tools from outside /usr/bin, such as Node.js or Rust? Give their folders\n(DIR:DIR), or press Enter for none:");
        if let Some(dirs) = answer.filter(|a| !a.is_empty()) {
            settings.put("agent.tools", Some(&dirs));
            match settings::check_all(&settings, Some("agent.tools")).and_then(|_| settings.save())
            {
                Ok(path) => println!("  saved agent.tools in {}", path.display()),
                Err(why) => {
                    println!("  not saved: {why}\n  Set it later with: workroom config set agent.tools DIR:DIR");
                }
            }
        }
    }
    if checks
        .iter()
        .any(|c| c.name == "sign-in" && c.status == Status::Warn)
        && talk
    {
        let program = consent::facts_here(home.clone())
            .ok()
            .map(|(_, f)| PathBuf::from(f.program));
        if let Some(program) = program.filter(|p| p.is_file()) {
            if yes(ask(&format!(
                "\nNo sign-in for the agent program was found. Start {} now, here, to sign in? [y/N]",
                program.display()
            ))) {
                println!("Sign in, then leave the program (Ctrl-D twice, or /exit) to come back here.\n");
                let _ = Command::new(&program).status();
            }
        }
    }

    println!("\n3. Before you start\n");
    let (home, facts) = consent::facts_here(home)?;
    let file = crate::paths::record_file(&home);
    if consent::is_accepted(&file, &facts)? {
        println!("  Accepted already, as it reads now. `workroom consent show` prints it.");
    } else {
        print!("{}", consent::render(&facts));
        let accepted = match accept {
            Some(version) => {
                consent::accept_here(&home, &facts, &version, "terminal")?;
                true
            }
            None if talk
                && yes(ask(
                    "\nType yes to accept, or press Enter to leave it for the page:",
                )) =>
            {
                consent::accept_here(&home, &facts, &consent::VERSION.to_string(), "terminal")?;
                true
            }
            None => false,
        };
        if accepted {
            println!("\n  Accepted. It is in the record.");
        } else {
            println!(
                "\n  Not accepted yet. The page will ask, or run: workroom consent accept {}",
                consent::VERSION
            );
        }
    }
    println!(
        "\nStart Workroom with: {} start",
        crate::service::this_command()
    );
    println!(
        "Or keep it running in the background, also after a restart: {} service install",
        crate::service::this_command()
    );
    Ok(true)
}

/// `workroom setup`.
pub fn main(args: &[String]) -> ExitCode {
    match run(args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(why) => crate::cmdline::failed("setup", why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_reads_its_options_and_says_what_is_wrong_with_them() {
        let read = |words: &[&str]| parse(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>());
        assert_eq!(
            read(&["--home", "d", "--accept", "3"]),
            Ok((Some("3".into()), Some("d".into())))
        );
        assert_eq!(read(&[]), Ok((None, None)));
        assert_eq!(read(&["--home"]), Err("--home needs a folder".into()));
        assert_eq!(
            read(&["--accept"]),
            Err("--accept needs the text's version".into())
        );
        assert_eq!(
            read(&["x"]),
            Err("unknown word x; usage: workroom setup [--accept VERSION] [--home DIR]".into())
        );
    }

    #[test]
    fn says_what_new_work_runs_as_and_the_accounts_to_pick_from() {
        let dir = std::env::temp_dir().join(format!("workroom-setup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.toml");
        std::fs::write(&file, "").unwrap();
        let none = accounts_lines(&Settings::load_from(Some(file.clone())).unwrap());
        assert!(
            none.contains("new work as     the agent program above"),
            "{none}"
        );
        assert!(
            none.contains("add a login, API key or model server on the page"),
            "{none}"
        );
        std::fs::write(
            &file,
            "[agent]\nkinds = \"local\"\ndefault = \"local\"\n\n[accounts.local]\nkind = \"claude\"\n\
             base_url = \"http://127.0.0.1:8010\"\nmodel = \"qwen\"\n\n[accounts.work]\nkind = \"claude\"\n",
        )
        .unwrap();
        let two = accounts_lines(&Settings::load_from(Some(file.clone())).unwrap());
        // Where new work reaches: its server only, which is not the default login's network list.
        std::fs::write(
            &file,
            "[agent]\nprogram = \"/bin/sh\"\nlogin_file = \"none\"\nkinds = \"local\"\ndefault = \"local\"\n\n\
             [accounts.local]\nkind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"qwen\"\n",
        )
        .unwrap();
        let reach = new_work_reach(
            &Settings::load_from(Some(file.clone())).unwrap(),
            &dir.join("data"),
        );
        std::fs::write(
            &file,
            "[agent]\nprogram = \"/bin/sh\"\nlogin_file = \"none\"\n",
        )
        .unwrap();
        let own = new_work_reach(
            &Settings::load_from(Some(file.clone())).unwrap(),
            &dir.join("data"),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            reach.as_deref(),
            Some("  new work        reaches 127.0.0.1:8010 only, as the account local; the network list above is the default login's")
        );
        assert_eq!(
            own, None,
            "new work as the default login reaches the list above"
        );
        assert!(two.contains("new work as     local\n"), "{two}");
        // Only an offered account can be picked: the others are said apart, to be offered first.
        assert!(
            two.contains(
                "accounts        local; pick one with: workroom config set agent.default ID; offer it first \
                 (agent.kinds): work\n"
            ),
            "{two}"
        );
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, "[accounts.work]\nkind = \"claude\"\n").unwrap();
        let unoffered = accounts_lines(&Settings::load_from(Some(file.clone())).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            unoffered.contains(
                "accounts        none offered for new work; offer one first (agent.kinds)"
            ),
            "{unoffered}"
        );
    }
}
