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

fn run(args: &[String]) -> Result<bool, String> {
    let (mut accept, mut home) = (None, None);
    let mut it = args.iter();
    while let Some(w) = it.next() {
        match w.as_str() {
            "--accept" => {
                accept = Some(
                    it.next()
                        .cloned()
                        .ok_or("--accept needs the text's version")?,
                )
            }
            "--home" => home = Some(it.next().cloned().ok_or("--home needs a folder")?),
            other => {
                return Err(format!(
                    "unknown word {other}; usage: workroom setup [--accept VERSION] [--home DIR]"
                ))
            }
        }
    }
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
    println!(
        "  network         {}",
        shown(&settings, "agent.egress", "api.anthropic.com:443")
    );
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
    println!("\nStart Workroom with: workroom start");
    Ok(true)
}

/// `workroom setup`.
pub fn main(args: &[String]) -> ExitCode {
    match run(args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(why) => {
            eprintln!("workroom setup: {why}");
            ExitCode::FAILURE
        }
    }
}
