//! `workroom config`: the command line that reads and changes the settings file, its projects, accounts, schedules,
//! hooks, workflows and organizations.

use super::*;

pub(super) fn usage() -> ExitCode {
    eprintln!("usage: workroom config path | list | get KEY | set KEY VALUE | unset KEY");
    eprintln!("       workroom config project DIR list | get KEY | set KEY VALUE | unset KEY");
    eprintln!("       workroom config project DIR get org | set org ID | unset org");
    eprintln!("       workroom config orgs");
    eprintln!("       workroom config project DIR get workflow | set workflow ID | unset workflow");
    eprintln!("       workroom config workflows");
    eprintln!("       workroom config project DIR get intake | set intake WORD | unset intake");
    eprintln!("       workroom config schedules");
    eprintln!("       workroom config hooks");
    eprintln!("settings:");
    for Setting { key, var, what, .. } in SETTINGS {
        eprintln!("  {key:<18} {what}\n  {:<18} (environment: {var})", "");
    }
    eprintln!(
        "a project's own settings, used in place of these for its agents: {}",
        PROJECT_KEYS.join(", ")
    );
    eprintln!("       workroom config account ID list | get KEY | set KEY VALUE | unset KEY");
    eprintln!("       workroom config account ID key | key remove | key status   [--home DIR]");
    eprintln!(
        "accounts are tables of the file, [accounts.ID] with {}: change one that is there with \
         `workroom config account ID set KEY VALUE`; make a new one from the page or in a text editor",
        ACCOUNT_KEYS.join(", ")
    );
    eprintln!(
        "webhooks are tables of the file, [hooks.ID] with {}: make them from the page's API (POST /api/hooks), which also makes each one's key",
        HOOK_KEYS.join(", ")
    );
    eprintln!(
        "a key account's key is never in the file: `workroom config account ID key` reads it from standard input"
    );
    eprintln!(
        "organizations are folders of files beside the settings file (orgs/ID/org.md, orgs/ID/agents/): `workroom config orgs` reads and checks them"
    );
    ExitCode::from(crate::cmdline::CALLED_WRONGLY)
}

pub(super) fn shown(v: &str) -> String {
    if v.is_empty() {
        "(empty)".into()
    } else {
        v.to_string()
    }
}

/// `workroom config`.
pub fn main(args: &[String]) -> ExitCode {
    let mut settings = match Settings::load() {
        Ok(s) => s,
        Err(why) => return crate::cmdline::failed("config", why),
    };
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let known = |key: &str| env_of_key(key).is_some();
    match words.as_slice() {
        ["path"] => {
            match &settings.path {
                Some(p) => {
                    println!("{}", p.display());
                    ExitCode::SUCCESS
                }
                None => {
                    eprintln!("workroom config: no place for the settings file: set HOME or WORKROOM_CONFIG");
                    ExitCode::FAILURE
                }
            }
        }
        ["list"] => {
            for Setting { key, var, .. } in SETTINGS {
                match settings.get(key) {
                    Some((v, Source::Environment)) => {
                        println!("{key} = {}   (from {var})", shown(&v))
                    }
                    Some((v, Source::File)) => println!("{key} = {}", shown(&v)),
                    None => println!("{key}   (not set: the default)"),
                }
            }
            ExitCode::SUCCESS
        }
        ["get", key] if known(key) => match settings.get(key) {
            Some((v, _)) => {
                println!("{v}");
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        },
        ["orgs"] => orgs_main(&settings),
        ["workflows"] => workflows_main(),
        ["schedules"] => schedules_main(&settings),
        ["hooks"] => hooks_main(&settings),
        ["project", dir, rest @ ..] => project_main(&mut settings, dir, rest),
        ["account", id, rest @ ..] => match account_field(&mut settings, id, rest) {
            Some(code) => code,
            None => match crate::keys_cli::main(&settings, id, rest) {
                Some(code) => code,
                None => usage(),
            },
        },
        ["set", key, v] if known(key) => change(&mut settings, key, Some(v)),
        ["unset", key] if known(key) => change(&mut settings, key, None),
        [_, key, ..] if !known(key) => {
            eprintln!("workroom config: there is no setting {key}");
            usage()
        }
        _ => usage(),
    }
}

/// A project folder as the program keeps it: its real path, when it is there.
pub fn project_dir(dir: &str) -> Result<String, String> {
    let path = Path::new(dir);
    if !path.is_absolute() {
        return Err(format!(
            "a project is named by its absolute folder (got {dir})"
        ));
    }
    Ok(std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned())
}

/// `workroom config project DIR ...`.
pub(super) fn project_main(settings: &mut Settings, dir: &str, words: &[&str]) -> ExitCode {
    let dir = match project_dir(dir) {
        Ok(d) => d,
        Err(why) => {
            eprintln!("workroom config: {why}");
            return ExitCode::from(crate::cmdline::CALLED_WRONGLY);
        }
    };
    let known = |key: &str| PROJECT_KEYS.contains(&key);
    match words {
        ["get", PROJECT_ORG] => {
            println!("{}", settings.project_org(&dir));
            ExitCode::SUCCESS
        }
        ["set", PROJECT_ORG, id] => change_project_org(settings, &dir, Some(id)),
        ["unset", PROJECT_ORG] => change_project_org(settings, &dir, None),
        ["get", PROJECT_WORKFLOW] => match settings.project_workflow(&dir) {
            Some(id) => {
                println!("{id}");
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        },
        ["set", PROJECT_WORKFLOW, id] => change_project_workflow(settings, &dir, Some(id)),
        ["unset", PROJECT_WORKFLOW] => change_project_workflow(settings, &dir, None),
        ["get", PROJECT_INTAKE] => match settings.project_intakes().get(&dir) {
            Some(word) => {
                println!("{word}");
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        },
        ["set", PROJECT_INTAKE, word] => change_project_intake(settings, &dir, Some(word)),
        ["unset", PROJECT_INTAKE] => change_project_intake(settings, &dir, None),
        ["list"] => {
            println!("{PROJECT_ORG} = {}", settings.project_org(&dir));
            match settings.project_intakes().get(&dir) {
                Some(word) => println!("{PROJECT_INTAKE} = {word}"),
                None => println!("{PROJECT_INTAKE}   (not set: no schedule names this project)"),
            }
            match settings.project_workflow(&dir) {
                Some(id) => println!("{PROJECT_WORKFLOW} = {id}"),
                None => println!("{PROJECT_WORKFLOW}   (not set: its organization's default)"),
            }
            for key in PROJECT_KEYS {
                match settings.project_value(&dir, key) {
                    Some(v) => println!("{key} = {}", shown(&v)),
                    None => {
                        let every = settings.get(key).map(|(v, _)| shown(&v));
                        println!(
                            "{key}   (not set: as every project, {})",
                            every.unwrap_or_else(|| "the default".into())
                        )
                    }
                }
            }
            ExitCode::SUCCESS
        }
        ["get", key] if known(key) => match settings.project_value(&dir, key) {
            Some(v) => {
                println!("{v}");
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        },
        ["set", key, v] if known(key) => change_project(settings, &dir, key, Some(v)),
        ["unset", key] if known(key) => change_project(settings, &dir, key, None),
        [_, key, ..] if !known(key) => {
            eprintln!(
                "workroom config: {key} is not a setting a project can have ({})",
                PROJECT_KEYS.join(", ")
            );
            usage()
        }
        _ => usage(),
    }
}

/// What a running Workroom does with a saved change of what agents run with.
pub(super) const LIVE_NOTE: &str = "A running Workroom uses it from the next turn of an agent, with no restart. If it lets agents \
                         do more than you accepted, \"Before you start\" will ask you again first.";

/// `workroom config project DIR set org ID`: the organization must be one whose files can be used, so a typing
/// mistake does not leave the project with no agents to offer.
pub(super) fn change_project_org(
    settings: &mut Settings,
    dir: &str,
    new: Option<&str>,
) -> ExitCode {
    if let Some(id) = new {
        let found = crate::orgs::root()
            .ok_or_else(|| "no place for organizations: set HOME or WORKROOM_CONFIG".to_string())
            .and_then(|root| crate::orgs::load(&root, id));
        if let Err(why) = found {
            eprintln!("workroom config: not saved: {why}");
            return ExitCode::FAILURE;
        }
    }
    // The workflow the project names for its new tasks must be one of the organization it goes to, or no task
    // of it could be made.
    let to = new.unwrap_or(crate::orgs::DEFAULT);
    if let Err(why) = workflow_goes_with(settings, dir, to) {
        eprintln!("workroom config: not saved: {why}");
        return ExitCode::FAILURE;
    }
    // The built-in organization is the one a project is in without the key.
    settings.put_project_org(dir, new.filter(|id| *id != crate::orgs::DEFAULT));
    let saved = check_all(settings, None).and_then(|()| settings.save());
    match saved {
        Ok(path) => {
            println!(
                "the project {dir} is in the organization {}, in {}",
                settings.project_org(dir),
                path.display()
            );
            println!("A running Workroom uses it for the next task made on the project. Tasks made before keep the organization they were made in.");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: not saved: {why}");
            ExitCode::FAILURE
        }
    }
}

/// Whether the workflow the project in `dir` names for its new tasks, when it names one, is one the organization
/// `org` has and can use: a project is not put in an organization where no task of it could be made.
pub(crate) fn workflow_goes_with(settings: &Settings, dir: &str, org: &str) -> Result<(), String> {
    let Some(id) = settings.project_workflow(dir) else {
        return Ok(());
    };
    let Some(root) = crate::orgs::root() else {
        return Ok(());
    };
    crate::workflows::named_usable(&root, org, &id).map_err(|why| {
        format!(
            "the project names the workflow {id:?} for its new tasks, and {why}. Name one of that organization's workflows first (workroom config project DIR set workflow ID), or none (unset workflow)"
        )
    })
}

/// `workroom config project DIR set workflow ID`: the workflow must be one of the project's organization that
/// can be used, so a typing mistake does not leave the project with no task that can be made.
pub(super) fn change_project_workflow(
    settings: &mut Settings,
    dir: &str,
    new: Option<&str>,
) -> ExitCode {
    if let Some(id) = new {
        let org = settings.project_org(dir);
        let found = crate::orgs::root()
            .ok_or_else(|| "no place for workflows: set HOME or WORKROOM_CONFIG".to_string())
            .and_then(|root| {
                crate::orgs::load(&root, &org)?;
                match crate::workflows::load(&root, &org, id) {
                    None => Err(format!(
                        "the organization {org:?} has no workflow {id:?} ({} has no {id}.yaml)",
                        crate::workflows::folder_of(&root, &org).display()
                    )),
                    Some(l) => l
                        .usable()
                        .map(|_| ())
                        .map_err(|why| format!("the workflow {id:?} cannot be used: {why}")),
                }
            });
        if let Err(why) = found {
            eprintln!("workroom config: not saved: {why}");
            return ExitCode::FAILURE;
        }
    }
    settings.put_project_workflow(dir, new);
    let saved = check_all(settings, None).and_then(|()| settings.save());
    match saved {
        Ok(path) => {
            match settings.project_workflow(dir) {
                Some(id) => println!(
                    "new tasks of the project {dir} get the workflow {id}, in {}",
                    path.display()
                ),
                None => println!(
                    "new tasks of the project {dir} get their organization's default workflow, in {}",
                    path.display()
                ),
            }
            println!("A running Workroom uses it for the next task made on the project. Tasks made before keep the workflow they were made with.");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: not saved: {why}");
            ExitCode::FAILURE
        }
    }
}

/// `workroom config project DIR set intake WORD`: the word a workflow's schedule names this project by.
pub(super) fn change_project_intake(
    settings: &mut Settings,
    dir: &str,
    new: Option<&str>,
) -> ExitCode {
    if let Some(word) = new.filter(|w| !crate::workflows::word_ok(w)) {
        eprintln!("workroom config: not saved: {word:?} is not a word: a lower-case letter, then lower-case letters, digits and dashes");
        return ExitCode::FAILURE;
    }
    settings.put_project_intake(dir, new);
    let saved = check_all(settings, None).and_then(|()| settings.save());
    match saved {
        Ok(path) => {
            match new {
                Some(word) => println!(
                    "a schedule of this project's organization that says `project: {word}` makes its items in {dir}, in {}",
                    path.display()
                ),
                None => println!("no schedule names the project {dir}, in {}", path.display()),
            }
            println!("Schedules fire only while intake.schedules is on. A running Workroom uses this at once.");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: not saved: {why}");
            ExitCode::FAILURE
        }
    }
}

/// `workroom config schedules`: every schedule of every workflow as the files are now, with when it fires next
/// and the project it makes its items in on this machine. Ends with 1 when one would make nothing.
pub(super) fn schedules_main(settings: &Settings) -> ExitCode {
    let Some(root) = crate::orgs::root() else {
        eprintln!("workroom config: no place for workflows: set HOME or WORKROOM_CONFIG");
        return ExitCode::FAILURE;
    };
    let on = settings.schedules_on();
    println!(
        "intake.schedules is {}",
        if on {
            "on: schedules fire while Workroom runs"
        } else {
            "off: no schedule fires (workroom config set intake.schedules on)"
        }
    );
    let now = ledger::record::now_ts() as i64;
    let intakes = settings.project_intakes();
    let mut wrong = 0;
    for org in crate::orgs::list(&root) {
        if org.org.is_err() {
            continue;
        }
        for l in crate::workflows::list(&root, &org.id) {
            let Ok(w) = l.usable() else {
                continue;
            };
            for s in &w.schedules {
                let dirs: Vec<&String> = intakes
                    .iter()
                    .filter(|(dir, word)| {
                        **word == s.project && settings.project_org(dir) == org.id
                    })
                    .map(|(dir, _)| dir)
                    .collect();
                let next = crate::cron::zone(&s.tz).and_then(|tz| {
                    crate::cron::Cron::parse(&s.cron)?
                        .next_after(now, &tz)
                        .map(crate::cron::utc_text)
                        .ok_or_else(|| "its cron line names no time".to_string())
                });
                let place = match dirs.as_slice() {
                    [dir] => Ok(dir.to_string()),
                    [] => Err(format!(
                        "no project of {} carries the word {:?} (workroom config project DIR set intake {})",
                        org.id, s.project, s.project
                    )),
                    more => Err(format!(
                        "{} projects carry the word {:?}: only one may",
                        more.len(),
                        s.project
                    )),
                };
                let tz = if s.tz.is_empty() { "UTC" } else { &s.tz };
                match (next, place) {
                    (Ok(next), Ok(dir)) => println!(
                        "{}/{}/{}   {} ({tz})   next {next}   in {dir}   overlap: {}",
                        org.id, l.id, s.id, s.cron, s.overlap
                    ),
                    (next, place) => {
                        wrong += 1;
                        println!(
                            "{}/{}/{}   {} ({tz})   MAKES NOTHING: {}",
                            org.id,
                            l.id,
                            s.id,
                            s.cron,
                            next.err().or(place.err()).unwrap_or_default()
                        );
                    }
                }
            }
        }
    }
    if wrong == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `workroom config hooks`: every webhook of the settings file, and whether it has a key. Never the key.
pub(super) fn hooks_main(settings: &Settings) -> ExitCode {
    let home = home_folder(None, settings);
    println!(
        "intake.hooks_start is {}",
        if settings.hooks_run() {
            "run: an item a hook makes runs its first step by itself"
        } else {
            "wait: an item a hook makes waits for you"
        }
    );
    let mut wrong = 0;
    for (id, hook) in settings.hooks() {
        let has_key = home
            .as_deref()
            .is_some_and(|home| crate::hooks::read_key(home, &id).is_some());
        if !has_key {
            wrong += 1;
        }
        println!(
            "{id}   POST /hooks/{id}   in {}{}{}   {}",
            hook.project,
            if hook.workflow.is_empty() {
                String::new()
            } else {
                format!("   workflow {}", hook.workflow)
            },
            if hook.title.is_empty() {
                String::new()
            } else {
                format!("   title {}", hook.title)
            },
            if has_key {
                "key: kept"
            } else {
                "TAKES NOTHING: no key yet (POST /api/hooks/ID/secret makes one)"
            }
        );
    }
    if wrong == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `workroom config workflows`: every workflow of every organization as its files are now, with what is wrong
/// with any file. Ends with 1 when a file cannot be used, so a person who edits the files by hand can check them.
pub(super) fn workflows_main() -> ExitCode {
    let Some(root) = crate::orgs::root() else {
        eprintln!("workroom config: no place for workflows: set HOME or WORKROOM_CONFIG");
        return ExitCode::FAILURE;
    };
    let mut wrong = 0;
    for org in crate::orgs::list(&root) {
        // `orgs/default` is not the built-in organization, and has no workflows of its own.
        if org.id == crate::orgs::DEFAULT && org.folder != root {
            continue;
        }
        let default = crate::workflows::default_of(&root, &org.id);
        println!(
            "{}   {}",
            org.id,
            crate::workflows::folder_of(&root, &org.id).display()
        );
        for l in crate::workflows::list(&root, &org.id) {
            let marks = format!(
                "{}{}",
                if l.builtin() { "   (built in)" } else { "" },
                if l.id == default && (l.builtin() || l.read.is_ok()) {
                    "   (new tasks get this one)"
                } else {
                    ""
                }
            );
            match &l.read {
                Ok(p) => {
                    println!(
                        "  workflow {}   {} ({} steps){marks}",
                        l.id,
                        p.workflow.name,
                        p.workflow.steps.len()
                    );
                    for w in &p.warnings {
                        println!("    note: {}", w.line_text());
                    }
                }
                Err(said) => {
                    wrong += 1;
                    println!("  workflow {}   NOT USED{marks}", l.id);
                    for s in said {
                        println!("    {}", s.line_text());
                    }
                }
            }
        }
    }
    if wrong == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `workroom config orgs`: every organization as its files are now, with its named agents and what is wrong with
/// any file. Ends with 1 when a file cannot be used, so a person who edits the files by hand can check them.
pub(super) fn orgs_main(settings: &Settings) -> ExitCode {
    let Some(root) = crate::orgs::root() else {
        eprintln!("workroom config: no place for organizations: set HOME or WORKROOM_CONFIG");
        return ExitCode::FAILURE;
    };
    let user_home = crate::paths::user_home();
    let accounts = home_folder(None, settings)
        .ok_or_else(|| "no data folder: set home".to_string())
        .and_then(|data| {
            let accounts = accounts_of(settings, user_home.as_deref(), &data, &[])?;
            let kept = kept_places(&accounts, &|name| settings.var(name));
            let tools = mcp_of(settings, user_home.as_deref(), &data, &kept)?;
            Ok((accounts, tools))
        });
    let (accounts, tools) = match accounts {
        Ok(a) => a,
        Err(why) => {
            eprintln!("workroom config: {why}");
            return ExitCode::FAILURE;
        }
    };
    let mut wrong = 0;
    for l in crate::orgs::list(&root) {
        match &l.org {
            Ok(org) => println!("{}   {}   {}", l.id, org.name, l.folder.display()),
            Err(why) => {
                wrong += 1;
                println!("{}   NOT USED: {why}   {}", l.id, l.folder.display());
            }
        }
        for a in &l.agents {
            let read = a
                .agent
                .clone()
                .and_then(|x| x.check_account(&accounts).map(|()| x))
                .and_then(|x| x.check_tools(&tools).map(|()| x));
            match read {
                Ok(x) => println!("  agent {}   {} ({})", a.id, x.name, x.runs_as()),
                Err(why) => {
                    wrong += 1;
                    println!("  agent {}   NOT USED: {why}", a.id);
                }
            }
        }
    }
    if wrong == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

pub(super) fn change_project(
    settings: &mut Settings,
    dir: &str,
    key: &str,
    new: Option<&str>,
) -> ExitCode {
    settings.put_project(dir, key, new);
    if let Err(why) = check_all(settings, None) {
        eprintln!("workroom config: not saved: {why}");
        return ExitCode::FAILURE;
    }
    match settings.save() {
        Ok(path) => {
            match new {
                Some(v) => println!(
                    "{key} = {} for the project {dir}, in {}",
                    shown(v),
                    path.display()
                ),
                None => println!("{key} of the project {dir} removed from {}", path.display()),
            }
            println!("{LIVE_NOTE}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: {why}");
            ExitCode::FAILURE
        }
    }
}

pub(super) fn change(settings: &mut Settings, key: &str, new: Option<&str>) -> ExitCode {
    settings.put(key, new);
    // Checked as `start` would check it, before anything is written: a typo is caught now, not at the next start.
    if let Err(why) = check_all(settings, Some(key)) {
        eprintln!("workroom config: not saved: {why}");
        return ExitCode::FAILURE;
    }
    match settings.save() {
        Ok(path) => {
            match new {
                Some(v) => println!("{key} = {} in {}", shown(v), path.display()),
                None => println!("{key} removed from {}", path.display()),
            }
            if let Some(var) = env_of_key(key)
                .filter(|_| matches!(settings.get(key), Some((_, Source::Environment))))
            {
                println!("note: {var} is set in this environment, and it wins over the file");
            }
            if setting(key).is_some_and(|s| s.at_start) {
                println!("A running Workroom uses it from its next start.");
            } else {
                println!("{LIVE_NOTE}");
            }
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: {why}");
            ExitCode::FAILURE
        }
    }
}

/// Why a key is refused in an account's table: it is not one of an account's, or it is a key, which is never
/// written in the file. None: it is one of the account's keys.
pub(super) fn account_key_refused(id: &str, key: &str) -> Option<String> {
    if NOT_IN_THE_FILE.contains(&key.to_ascii_lowercase().as_str()) {
        return Some(format!(
            "{key} in [{ACCOUNTS}.{id}]: a key is never written in the settings file. Give it to \
             `workroom config account {id} key`, which keeps it outside every sandbox"
        ));
    }
    if !ACCOUNT_KEYS.contains(&key) {
        return Some(format!(
            "{key} in [{ACCOUNTS}.{id}] is not something an account has ({})",
            ACCOUNT_KEYS.join(", ")
        ));
    }
    None
}

/// `workroom config account ID list | get KEY | set KEY VALUE | unset KEY`: the keys of an account's table in the
/// file, read and changed one at a time. The account must be in the file already (the page and the API make new
/// ones), and a change is saved only when the whole file passes the checks it is read with, as [`change`] does for
/// a setting: a value they refuse leaves the file as it was. None: the words are not one of these, and a `key`
/// command is [`crate::keys_cli`]'s. These touch the settings file only, so they take no `--home`.
pub(super) fn account_field(settings: &mut Settings, id: &str, words: &[&str]) -> Option<ExitCode> {
    let text = || {
        let found = settings.account_text(id);
        if found.is_none() {
            eprintln!("workroom config: there is no account {id} in the settings file");
        }
        found
    };
    match words {
        ["list"] => {
            let Some(text) = text() else {
                return Some(ExitCode::FAILURE);
            };
            let set: Vec<_> = text
                .pairs()
                .into_iter()
                .filter(|(_, v)| !v.is_empty())
                .collect();
            if set.is_empty() {
                println!("the account {id} has nothing set");
            }
            for (key, v) in set {
                println!("{key} = {v}");
            }
            Some(ExitCode::SUCCESS)
        }
        ["get", key] => {
            if let Some(why) = account_key_refused(id, key) {
                eprintln!("workroom config: {why}");
                return Some(ExitCode::FAILURE);
            }
            let Some(text) = text() else {
                return Some(ExitCode::FAILURE);
            };
            // Not set: nothing said, and it ends with 1, as `workroom config get` does.
            let found = text
                .pairs()
                .into_iter()
                .find(|(k, v)| k == key && !v.is_empty())
                .map(|(_, v)| v.to_string());
            match found {
                Some(v) => {
                    println!("{v}");
                    Some(ExitCode::SUCCESS)
                }
                None => Some(ExitCode::from(1)),
            }
        }
        ["set", key, v] => Some(change_account(settings, id, key, Some(v))),
        ["unset", key] => Some(change_account(settings, id, key, None)),
        _ => None,
    }
}

/// `workroom config account ID set KEY VALUE` and `unset KEY`: one key of an account's table changed, the rest of
/// the account kept as it is, and the file written only when the checks pass. An empty value takes the key out, as
/// [`Settings::put_account`] reads it.
pub(super) fn change_account(
    settings: &mut Settings,
    id: &str,
    key: &str,
    value: Option<&str>,
) -> ExitCode {
    if let Some(why) = account_key_refused(id, key) {
        eprintln!("workroom config: {why}");
        return ExitCode::FAILURE;
    }
    let Some(mut text) = settings.account_text(id) else {
        eprintln!("workroom config: there is no account {id} in the settings file");
        return ExitCode::FAILURE;
    };
    let v = value.unwrap_or("").to_string();
    match key {
        "kind" => text.kind = v,
        "label" => text.label = v,
        "login_dir" => text.login_dir = v,
        "program" => text.program = v,
        "base_url" => text.base_url = v,
        "model" => text.model = v,
        "api" => text.api = v,
        "key_header" => text.key_header = v,
        CONTEXT_TOKENS => text.context_tokens = v,
        _ => {
            eprintln!("workroom config: {key} cannot be changed here");
            return ExitCode::FAILURE;
        }
    }
    settings.put_account(id, Some(&text));
    // Checked as `start` would check the file, before anything is written: a value the checks refuse leaves the
    // file as it was.
    if let Err(why) = check_all(settings, None) {
        eprintln!("workroom config: not saved: {why}");
        return ExitCode::FAILURE;
    }
    match settings.save() {
        Ok(path) => {
            match value {
                Some(v) => println!(
                    "[{ACCOUNTS}.{id}] {key} = {} in {}",
                    shown(v),
                    path.display()
                ),
                None => println!("[{ACCOUNTS}.{id}] {key} removed from {}", path.display()),
            }
            println!("{LIVE_NOTE}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: {why}");
            ExitCode::FAILURE
        }
    }
}
