//! The reader of a workflow file: what it accepts, what it fills in and what it refuses.

use super::*;

/// The reading of one file: what is wrong is gathered, not stopped at, so a person sees all of it at once.
struct Reader {
    wrong: Vec<Said>,
    step: String,
}

impl Reader {
    fn no(&mut self, line: usize, text: impl Into<String>) {
        self.wrong.push(Said {
            line,
            step: self.step.clone(),
            text: text.into(),
        });
    }

    fn map<'a>(&mut self, item: &'a Item, what: &str) -> Option<&'a [Entry]> {
        match &item.node {
            Node::Map(entries) => Some(entries),
            other => {
                self.no(
                    item.line,
                    format!("{what} must be a map of keys, not {}", other.kind()),
                );
                None
            }
        }
    }

    fn list<'a>(&mut self, item: &'a Item, what: &str) -> Option<&'a [Item]> {
        match &item.node {
            Node::Seq(items) if items.len() <= MAX_LIST.max(MAX_STEPS) => Some(items),
            Node::Seq(_) => {
                self.no(item.line, format!("{what} is too long a list"));
                None
            }
            other => {
                self.no(
                    item.line,
                    format!("{what} must be a list, not {}", other.kind()),
                );
                None
            }
        }
    }

    fn text(&mut self, item: &Item, what: &str) -> Option<String> {
        match &item.node {
            Node::Str(s) => Some(s.clone()),
            Node::Int(_) | Node::Float(_) | Node::Bool(_) => {
                self.no(
                    item.line,
                    format!(
                        "{what} must be text, not {}: put it in quotes",
                        item.node.kind()
                    ),
                );
                None
            }
            other => {
                self.no(
                    item.line,
                    format!("{what} must be text, not {}", other.kind()),
                );
                None
            }
        }
    }

    /// One line of plain text, no longer than `max`.
    fn line(&mut self, item: &Item, what: &str, max: usize) -> Option<String> {
        let text = self.text(item, what)?;
        match agent_files::plain(what, &text, max) {
            Ok(()) => Some(text),
            Err(why) => {
                self.no(item.line, why);
                None
            }
        }
    }

    /// A fixed word.
    fn word(&mut self, item: &Item, what: &str) -> Option<String> {
        let text = self.text(item, what)?;
        if word_ok(&text) {
            Some(text)
        } else {
            self.no(item.line, format!("{what} {text:?} must be {WORD_RULE}"));
            None
        }
    }

    fn whole(&mut self, item: &Item, what: &str, min: i64, max: i64) -> Option<i64> {
        match item.node {
            Node::Int(n) if (min..=max).contains(&n) => Some(n),
            _ => {
                self.no(
                    item.line,
                    format!("{what} must be a whole number from {min} to {max}"),
                );
                None
            }
        }
    }

    /// Refuse each key that is not one of `known`.
    fn keys(&mut self, entries: &[Entry], known: &[&str], what: &str) {
        for e in entries {
            if !known.contains(&e.key.as_str()) {
                self.no(
                    e.line,
                    format!("{:?} is not a key {what} has ({})", e.key, known.join(", ")),
                );
            }
        }
    }

    fn action(&mut self, item: &Item) -> Option<Action> {
        let entries = match &item.node {
            Node::Str(word) => {
                return match word.as_str() {
                    "start_agent" => Some(Action::StartAgent),
                    "use_outcome" => Some(Action::UseOutcome),
                    "wait_for_person" => Some(Action::WaitForPerson),
                    w if VALUE_ACTIONS.contains(&w) => {
                        self.no(item.line, format!("{w} needs a value ({w}: ...)"));
                        None
                    }
                    other => {
                        self.no(
                            item.line,
                            format!(
                                "{other:?} is not an action ({}, {})",
                                PLAIN_ACTIONS.join(", "),
                                VALUE_ACTIONS.join(", ")
                            ),
                        );
                        None
                    }
                }
            }
            Node::Map(entries) => entries,
            other => {
                self.no(
                    item.line,
                    format!(
                        "an action is a word or a map of one key, not {}",
                        other.kind()
                    ),
                );
                return None;
            }
        };
        let [one] = entries.as_slice() else {
            self.no(
                item.line,
                "an action is one key with its value: write each action as its own item of the list",
            );
            return None;
        };
        match one.key.as_str() {
            "move_to" => self.word(&one.value, "move_to").map(Action::MoveTo),
            "run_command" => self.run_command(&one.value),
            "create_items" => self.create_items(&one.value),
            w if PLAIN_ACTIONS.contains(&w) => {
                self.no(
                    one.line,
                    format!("{w} takes no value: write the word alone"),
                );
                None
            }
            other => {
                self.no(
                    one.line,
                    format!(
                        "{other:?} is not an action ({}, {})",
                        PLAIN_ACTIONS.join(", "),
                        VALUE_ACTIONS.join(", ")
                    ),
                );
                None
            }
        }
    }

    fn run_command(&mut self, item: &Item) -> Option<Action> {
        if matches!(item.node, Node::Str(_) | Node::Seq(_)) {
            self.no(
                item.line,
                "run_command is a map: run_command: {run: [\"make\", \"test\"], timeout: 600}",
            );
            return None;
        }
        let entries = self.map(item, "run_command")?;
        self.keys(entries, &["run", "timeout"], "run_command");
        let mut run = None;
        let mut timeout = Some(DEFAULT_TIMEOUT);
        for e in entries {
            match e.key.as_str() {
                "run" => {
                    run = match &e.value.node {
                        Node::Str(_) => {
                            self.no(
                                e.value.line,
                                "run is a list of words, the program first ([\"make\", \"test\"]), never one line for a shell",
                            );
                            None
                        }
                        _ => self.list(&e.value, "run").and_then(|words| {
                            let read: Vec<Option<String>> = words
                                .iter()
                                .map(|w| {
                                    let text = self.text(w, "a word of run")?;
                                    if text.len() > MAX_ARG || text.contains('\0') {
                                        self.no(
                                            w.line,
                                            "a word of run is too long, or holds a NUL",
                                        );
                                        return None;
                                    }
                                    Some(text)
                                })
                                .collect();
                            let words: Vec<String> = read.into_iter().collect::<Option<_>>()?;
                            if words.first().is_none_or(|p| p.trim().is_empty()) {
                                self.no(e.value.line, "run must name a program as its first word");
                                return None;
                            }
                            Some(words)
                        }),
                    }
                }
                "timeout" => timeout = self.whole(&e.value, "timeout", 1, MAX_TIMEOUT),
                _ => {}
            }
        }
        if !entries.iter().any(|e| e.key == "run") {
            self.no(item.line, "run_command needs run, a list of words");
        }
        Some(Action::RunCommand {
            run: run?,
            timeout: timeout?,
        })
    }

    fn create_items(&mut self, item: &Item) -> Option<Action> {
        let items = self.list(item, "create_items")?;
        if items.is_empty() {
            self.no(item.line, "create_items needs at least one item");
            return None;
        }
        let mut out = Vec::new();
        let mut whole = true;
        for it in items {
            let Some(entries) = self.map(it, "an item of create_items") else {
                whole = false;
                continue;
            };
            self.keys(
                entries,
                &["title", "prompt", "workflow"],
                "an item of create_items",
            );
            let mut new = NewItem {
                title: String::new(),
                prompt: String::new(),
                workflow: String::new(),
            };
            for e in entries {
                let read = match e.key.as_str() {
                    "title" => self.line(&e.value, "title", 200).map(|t| new.title = t),
                    "prompt" => self.text(&e.value, "prompt").map(|t| {
                        if t.len() > agent_files::MAX_INSTRUCTIONS {
                            self.no(e.value.line, "an item's prompt is too long");
                        }
                        new.prompt = t
                    }),
                    "workflow" => self.word(&e.value, "workflow").map(|t| new.workflow = t),
                    _ => Some(()),
                };
                whole &= read.is_some();
            }
            if new.title.trim().is_empty() {
                self.no(it.line, "an item of create_items needs a title");
                whole = false;
            }
            out.push(new);
        }
        whole.then_some(Action::CreateItems(out))
    }

    fn schedule(&mut self, item: &Item) -> Option<Schedule> {
        let entries = self.map(item, "a schedule")?;
        self.keys(entries, &SCHEDULE_KEYS, "a schedule");
        let mut s = Schedule {
            overlap: OVERLAPS[0].into(),
            line: item.line,
            ..Schedule::default()
        };
        let mut whole = true;
        for e in entries {
            let v = &e.value;
            let read = match e.key.as_str() {
                "id" => self.word(v, "a schedule's id").map(|t| s.id = t),
                "cron" => self.text(v, "cron").and_then(|t| {
                    match crate::cron::Cron::parse(&t) {
                        Ok(_) => {
                            s.cron = t;
                            Some(())
                        }
                        Err(why) => {
                            self.no(v.line, format!("cron: {why}"));
                            None
                        }
                    }
                }),
                "tz" => self.text(v, "tz").and_then(|t| {
                    if crate::cron::zone_name_ok(&t) {
                        s.tz = if t == "UTC" { String::new() } else { t };
                        Some(())
                    } else {
                        self.no(v.line, format!("tz {t:?} is not a time zone's name (such as Europe/Berlin, or UTC)"));
                        None
                    }
                }),
                "title" => self.line(v, "title", 200).map(|t| s.title = t),
                "prompt" => self.text(v, "prompt").map(|t| {
                    if t.len() > agent_files::MAX_INSTRUCTIONS {
                        self.no(v.line, "a schedule's prompt is too long");
                    }
                    s.prompt = t
                }),
                "project" => self
                    .text(v, "project")
                    .and_then(|t| {
                        if word_ok(&t) {
                            s.project = t;
                            Some(())
                        } else {
                            self.no(
                                v.line,
                                format!("project {t:?} must be {WORD_RULE}: the word a project carries in the settings of the machine (intake = \"WORD\"), never a folder"),
                            );
                            None
                        }
                    }),
                "agent" => self.word(v, "agent").map(|t| s.agent = t),
                "step" => self.word(v, "a schedule's step").map(|t| s.step = t),
                "overlap" => self.text(v, "overlap").and_then(|t| {
                    if OVERLAPS.contains(&t.as_str()) {
                        s.overlap = t;
                        Some(())
                    } else {
                        self.no(v.line, format!("overlap is {}, not {t:?}", OVERLAPS.join(" or ")));
                        None
                    }
                }),
                _ => Some(()),
            };
            whole &= read.is_some();
        }
        for (what, empty) in [
            ("an id", s.id.is_empty()),
            ("a cron line (cron: \"0 9 * * 1-5\")", s.cron.is_empty()),
            ("a title", s.title.trim().is_empty()),
            (
                "a project (the word a project carries in the settings of the machine)",
                s.project.is_empty(),
            ),
        ] {
            // What could not be read is said already.
            if empty && whole {
                self.no(item.line, format!("a schedule needs {what}"));
                whole = false;
            }
        }
        whole.then_some(s)
    }

    fn step(&mut self, item: &Item) -> Option<Step> {
        let entries = self.map(item, "a step")?;
        let mut step = Step {
            max_visits: DEFAULT_MAX_VISITS,
            manual: true,
            access: ACCESS[0].to_string(),
            line: item.line,
            ..Step::default()
        };
        // The id first, so everything else that is wrong is said with the step it is in.
        if let Some(e) = entries.iter().find(|e| e.key == "id") {
            step.id = self.word(&e.value, "a step's id").unwrap_or_default();
        } else {
            self.no(item.line, "a step needs an id");
        }
        self.step = step.id.clone();
        self.keys(entries, &STEP_KEYS, "a step");
        for e in entries {
            let v = &e.value;
            match e.key.as_str() {
                "name" => step.name = self.line(v, "name", MAX_NAME).unwrap_or_default(),
                "category" => match self.text(v, "category") {
                    Some(c) if CATEGORIES.contains(&c.as_str()) => step.category = c,
                    Some(c) => self.no(
                        v.line,
                        format!("category {c:?} is not one of {}", CATEGORIES.join(", ")),
                    ),
                    None => {}
                },
                "agent" => match self.text(v, "agent") {
                    Some(a) if agent_files::id_ok(&a) => step.agent = a,
                    Some(a) => self.no(
                        v.line,
                        format!("agent {a:?} must be the id of a named agent of this organization: lower-case letters, digits and dashes"),
                    ),
                    None => {}
                },
                "prompt" => {
                    if let Some(p) = self.text(v, "prompt") {
                        match prompt_path_ok(&p) {
                            Ok(()) => step.prompt = p,
                            Err(why) => self.no(v.line, why),
                        }
                    }
                }
                "access" => match self.text(v, "access") {
                    Some(a) if ACCESS.contains(&a.as_str()) => step.access = a,
                    Some(a) => self.no(
                        v.line,
                        format!("access {a:?} is not one of {}", ACCESS.join(", ")),
                    ),
                    None => {}
                },
                "show" => {
                    let Some(words) = self.list(v, "show") else {
                        continue;
                    };
                    for w in words {
                        match self.text(w, "a word of show") {
                            Some(t) if !SHOWS.contains(&t.as_str()) => self.no(
                                w.line,
                                format!("show {t:?} is not one of {}", SHOWS.join(", ")),
                            ),
                            Some(t) if step.show.contains(&t) => {
                                self.no(w.line, format!("show has {t:?} twice"))
                            }
                            Some(t) => step.show.push(t),
                            None => {}
                        }
                    }
                }
                "max_visits" => {
                    step.max_visits = self
                        .whole(v, "max_visits", 1, MAX_VISITS)
                        .unwrap_or(DEFAULT_MAX_VISITS)
                }
                "on_cap" => step.on_cap = self.word(v, "on_cap").unwrap_or_default(),
                "manual" => match v.node {
                    Node::Bool(b) => step.manual = b,
                    _ => self.no(v.line, "manual must be true or false"),
                },
                "on" => {
                    let Some(triggers) = self.map(v, "on") else {
                        continue;
                    };
                    for t in triggers {
                        if !TRIGGERS.contains(&t.key.as_str()) {
                            self.no(
                                t.line,
                                format!("{:?} is not a trigger ({})", t.key, TRIGGERS.join(", ")),
                            );
                            continue;
                        }
                        let Some(actions) = self.list(&t.value, &format!("on.{}", t.key)) else {
                            continue;
                        };
                        if actions.len() > MAX_LIST {
                            self.no(t.line, format!("on.{} has too many actions", t.key));
                            continue;
                        }
                        let read: Vec<Action> =
                            actions.iter().filter_map(|a| self.action(a)).collect();
                        step.on.push((t.key.clone(), read));
                    }
                }
                "outcomes" => {
                    let Some(words) = self.map(v, "outcomes") else {
                        continue;
                    };
                    if words.len() > MAX_LIST {
                        self.no(v.line, "outcomes has too many words");
                        continue;
                    }
                    for w in words {
                        if !word_ok(&w.key) {
                            self.no(
                                w.line,
                                format!("the outcome word {:?} must be {WORD_RULE}", w.key),
                            );
                            continue;
                        }
                        if let Some(to) = self.word(&w.value, "an outcome's step") {
                            step.outcomes.push((w.key.clone(), to));
                        }
                    }
                }
                _ => {}
            }
        }
        if step.name.trim().is_empty() && entries.iter().all(|e| e.key != "name") {
            self.no(item.line, "a step needs a name");
        } else if step.name.trim().is_empty()
            && !self.wrong.iter().any(|w| w.text.starts_with("name"))
        {
            self.no(item.line, "a step's name is empty");
        }
        if entries.iter().all(|e| e.key != "category") {
            self.no(
                item.line,
                format!("a step needs a category ({})", CATEGORIES.join(", ")),
            );
        }
        self.step.clear();
        Some(step)
    }
}

/// A workflow that was read, and what is worth a word about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub workflow: Workflow,
    pub warnings: Vec<Said>,
}

/// The lines of a workflow file's text that hold something that looks like a key, a token or a password. The file
/// is in an organization's folder, which people copy and keep in git, so nothing of the kind stays in it: the
/// value itself is never said back, only the line it is on.
pub(super) fn secret_lines(text: &str) -> Vec<usize> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| agent::mcp::looks_like_key(line))
        .map(|(n, _)| n + 1)
        .collect()
}

/// Read a workflow file. `stem` is the file's name without `.yaml`, which the file's own `id` must equal. This
/// looks at the text alone: whether its agents and prompts are there is `check_in`.
pub fn parse(stem: &str, text: &str) -> Result<Parsed, Vec<Said>> {
    let whole = |text: String| {
        vec![Said {
            line: 0,
            step: String::new(),
            text,
        }]
    };
    if text.len() > MAX_TEXT {
        return Err(whole(format!(
            "the file is longer than {} KB",
            MAX_TEXT >> 10
        )));
    }
    // Before the file is read at all: a text with a key in it is refused whatever else it says.
    let secrets = secret_lines(text);
    if !secrets.is_empty() {
        return Err(secrets
            .into_iter()
            .map(|line| Said {
                line,
                step: String::new(),
                text: "the text looks like a key, a token or a password; keep it out of the workflow file, which \
                       travels with the organization's folder"
                    .into(),
            })
            .collect());
    }
    let doc = yaml::load(text).map_err(|why| {
        // The reader says "line N: ..." itself.
        let (line, rest) = why
            .strip_prefix("line ")
            .and_then(|r| r.split_once(": "))
            .and_then(|(n, rest)| Some((n.parse().ok()?, rest.to_string())))
            .unwrap_or((0, why.clone()));
        vec![Said {
            line,
            step: String::new(),
            text: rest,
        }]
    })?;
    let mut r = Reader {
        wrong: Vec::new(),
        step: String::new(),
    };
    let Some(entries) = r.map(&doc, "a workflow file") else {
        return Err(r.wrong);
    };
    r.keys(entries, &KEYS, "a workflow");
    let mut w = Workflow::default();
    let get = |key: &str| entries.iter().find(|e| e.key == key);
    match get("schema") {
        Some(e) if e.value.node == Node::Int(SCHEMA) => {}
        Some(e) => r.no(
            e.value.line,
            format!("schema must be {SCHEMA}: this Workroom reads no other"),
        ),
        None => r.no(0, format!("the file has no schema (schema: {SCHEMA})")),
    }
    match get("id") {
        Some(e) => {
            if let Some(id) = r.word(&e.value, "id") {
                if id != stem {
                    r.no(
                        e.value.line,
                        format!("id is {id:?} and the file is {stem}.yaml: they must be the same"),
                    );
                }
                w.id = id;
            }
        }
        None => r.no(0, "the file has no id (the file's name without .yaml)"),
    }
    match get("name") {
        Some(e) => {
            w.name = r.line(&e.value, "name", MAX_NAME).unwrap_or_default();
            if w.name.trim().is_empty() && r.wrong.iter().all(|s| !s.text.starts_with("name")) {
                r.no(e.value.line, "a workflow's name is empty");
            }
        }
        None => r.no(0, "the file has no name"),
    }
    if let Some(e) = get("about") {
        w.about = r.line(&e.value, "about", MAX_ABOUT).unwrap_or_default();
    }
    let start = get("start");
    match start {
        Some(e) => w.start = r.word(&e.value, "start").unwrap_or_default(),
        None => r.no(
            0,
            "the file has no start (the id of the step a new item is in)",
        ),
    }
    match get("steps") {
        Some(e) => {
            if let Some(items) = r.list(&e.value, "steps") {
                if items.is_empty() {
                    r.no(e.value.line, "a workflow needs at least one step");
                }
                if items.len() > MAX_STEPS {
                    r.no(e.value.line, format!("more than {MAX_STEPS} steps"));
                }
                for item in items.iter().take(MAX_STEPS) {
                    if let Some(step) = r.step(item) {
                        w.steps.push(step);
                    }
                }
            }
        }
        None => r.no(0, "the file has no steps"),
    }
    r.step = String::new();
    if let Some(e) = get("schedules") {
        if let Some(items) = r.list(&e.value, "schedules") {
            if items.len() > MAX_SCHEDULES {
                r.no(e.value.line, format!("more than {MAX_SCHEDULES} schedules"));
            }
            for item in items.iter().take(MAX_SCHEDULES) {
                if let Some(s) = r.schedule(item) {
                    if w.schedules.iter().any(|x| x.id == s.id) {
                        r.no(s.line, format!("the schedule id {:?} is there twice", s.id));
                    }
                    w.schedules.push(s);
                }
            }
        }
    }
    // Every step that is named is there, and no id is there twice.
    let mut seen = BTreeSet::new();
    for s in &w.steps {
        if !s.id.is_empty() && !seen.insert(s.id.clone()) {
            r.wrong.push(Said {
                line: s.line,
                step: s.id.clone(),
                text: format!("the step id {:?} is there twice", s.id),
            });
        }
    }
    let known = |id: &str| id.is_empty() || seen.contains(id);
    if !known(&w.start) {
        r.no(
            start.map_or(0, |e| e.value.line),
            format!("start names the step {:?}, which is not there", w.start),
        );
    }
    // A schedule's step is one a person could move an item into: there, not final, and not one only a move of the
    // workflow's own leads to.
    for sc in &w.schedules {
        if sc.step.is_empty() {
            continue;
        }
        match w.steps.iter().find(|s| s.id == sc.step) {
            None => r.no(
                sc.line,
                format!("the schedule {:?} names the step {:?}, which is not there", sc.id, sc.step),
            ),
            Some(s) if !s.manual || s.is_final() => r.no(
                sc.line,
                format!(
                    "the schedule {:?} makes its items in {:?}, a step {}: name a step an item may be moved into",
                    sc.id,
                    sc.step,
                    if s.manual { "that ends the work" } else { "only the workflow's own moves lead to (manual: false)" }
                ),
            ),
            Some(_) => {}
        }
    }
    for s in &w.steps {
        let mut missing = |what: String, to: &str| {
            if !known(to) {
                r.wrong.push(Said {
                    line: s.line,
                    step: s.id.clone(),
                    text: format!("{what} names the step {to:?}, which is not there"),
                });
            }
        };
        missing("on_cap".into(), &s.on_cap);
        for (word, to) in &s.outcomes {
            missing(format!("the outcome {word}"), to);
        }
        for (trigger, actions) in &s.on {
            for a in actions {
                if let Action::MoveTo(to) = a {
                    missing(format!("move_to in on.{trigger}"), to);
                }
            }
        }
    }
    if !r.wrong.is_empty() {
        r.wrong.sort_by_key(|s| s.line);
        return Err(r.wrong);
    }
    let warnings = w.warnings();
    Ok(Parsed {
        workflow: w,
        warnings,
    })
}
