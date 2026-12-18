//! An organization's workflow files on disk: listed, loaded, checked and saved.

use super::*;

/// The built-in workflow, read from its own text as a file is.
pub fn builtin() -> Workflow {
    parse(BUILTIN, BUILTIN_TEXT)
        .map(|p| p.workflow)
        .unwrap_or_default()
}

/// The folder of an organization's workflows.
pub fn folder_of(root: &Path, org: &str) -> PathBuf {
    orgs::folder_of(root, org).join("workflows")
}

pub fn file_of(root: &Path, org: &str, id: &str) -> PathBuf {
    folder_of(root, org).join(format!("{id}.yaml"))
}

/// What a workflow needs of its organization: each agent it names is a named agent there that can be read, and
/// each prompt is a file inside the organization's folder, wherever links lead. Gives what refuses the workflow,
/// and what is only worth a word.
pub fn check_in(root: &Path, org: &str, w: &Workflow) -> (Vec<Said>, Vec<Said>) {
    let (mut wrong, mut warn) = (Vec::new(), Vec::new());
    let folder = orgs::folder_of(root, org);
    let said = |s: &Step, text: String| Said {
        line: s.line,
        step: s.id.clone(),
        text,
    };
    for s in &w.schedules {
        if !s.agent.is_empty() {
            if let Err(why) = agent_files::load(&orgs::agents_of(root, org), &s.agent) {
                wrong.push(Said {
                    line: s.line,
                    step: String::new(),
                    text: format!("schedule {}: agent {:?}: {why}", s.id, s.agent),
                });
            }
        }
    }
    for s in &w.steps {
        if !s.agent.is_empty() {
            if let Err(why) = agent_files::load(&orgs::agents_of(root, org), &s.agent) {
                wrong.push(said(s, format!("agent {:?}: {why}", s.agent)));
            }
        }
        if !s.prompt.is_empty() {
            if let Err(why) = prompt_in(&folder, org, &s.prompt) {
                wrong.push(said(s, why));
            }
        }
        for (_, actions) in &s.on {
            for a in actions {
                let Action::CreateItems(items) = a else {
                    continue;
                };
                for i in items {
                    if !i.workflow.is_empty()
                        && i.workflow != BUILTIN
                        && !file_of(root, org, &i.workflow).is_file()
                    {
                        warn.push(said(
                            s,
                            format!(
                                "create_items names the workflow {:?}, which this organization does not have",
                                i.workflow
                            ),
                        ));
                    }
                }
            }
        }
    }
    (wrong, warn)
}

/// A prompt's file, by its real place: inside the organization's folder, a plain file, and not too long.
pub fn prompt_in(folder: &Path, org: &str, path: &str) -> Result<PathBuf, String> {
    prompt_path_ok(path)?;
    // The built-in organization's folder is the settings folder, which holds the others.
    if org == orgs::DEFAULT && path.starts_with("orgs/") {
        return Err(format!(
            "prompt {path:?} is in another organization's folder"
        ));
    }
    let inside = std::fs::canonicalize(folder)
        .map_err(|_| "the organization's folder cannot be read".to_string())?;
    let real = std::fs::canonicalize(folder.join(path)).map_err(|_| {
        format!("prompt {path:?}: there is no such file in the organization's folder")
    })?;
    if !real.starts_with(&inside) {
        return Err(format!(
            "prompt {path:?} leads out of the organization's folder (a link), and is not read"
        ));
    }
    // And not, through a link, into the other organizations that folder holds.
    if org == orgs::DEFAULT {
        if let Ok(others) = std::fs::canonicalize(folder.join("orgs")) {
            if real.starts_with(&others) {
                return Err(format!(
                    "prompt {path:?} leads into another organization's folder (a link), and is not read"
                ));
            }
        }
    }
    match std::fs::metadata(&real) {
        Ok(m) if !m.is_file() => Err(format!("prompt {path:?} is not a file")),
        Ok(m) if m.len() > agent_files::MAX_INSTRUCTIONS as u64 => Err(format!(
            "prompt {path:?} is longer than {} KB",
            agent_files::MAX_INSTRUCTIONS >> 10
        )),
        Ok(_) => Ok(real),
        Err(e) => Err(format!("prompt {path:?} cannot be read: {e}")),
    }
}

/// One workflow of an organization: its text as it is, and what it says or why it is not used.
#[derive(Debug, Clone)]
pub struct Listed {
    pub id: String,
    /// None for the built-in one.
    pub file: Option<PathBuf>,
    pub text: String,
    pub sha: String,
    pub read: Result<Parsed, Vec<Said>>,
}

impl Listed {
    pub fn builtin(&self) -> bool {
        self.file.is_none()
    }

    /// The workflow, or why it is not used, in one sentence.
    pub fn usable(&self) -> Result<&Workflow, String> {
        match &self.read {
            Ok(p) => Ok(&p.workflow),
            Err(wrong) => Err(first(wrong)),
        }
    }
}

fn the_builtin() -> Listed {
    Listed {
        id: BUILTIN.into(),
        file: None,
        text: BUILTIN_TEXT.into(),
        sha: ledger::hex::sha256_hex(BUILTIN_TEXT),
        read: parse(BUILTIN, BUILTIN_TEXT),
    }
}

fn read_file(root: &Path, org: &str, file: PathBuf) -> Listed {
    let id = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let whole = |text: &str| {
        Err(vec![Said {
            line: 0,
            step: String::new(),
            text: text.to_string(),
        }])
    };
    let too_long = std::fs::metadata(&file).is_ok_and(|m| m.len() > MAX_TEXT as u64);
    let (text, read) = if too_long {
        (
            String::new(),
            whole("the file is too long to be a workflow"),
        )
    } else {
        match std::fs::read_to_string(&file) {
            Err(e) => (String::new(), whole(&format!("it cannot be read: {e}"))),
            Ok(text) => {
                let read = if id == BUILTIN {
                    whole("simple is the built-in workflow's name: give the file, and its id, another")
                } else if !word_ok(&id) {
                    whole(&format!("its file name must be {WORD_RULE}, then .yaml"))
                } else {
                    parse(&id, &text).and_then(|mut p| {
                        let (wrong, warn) = check_in(root, org, &p.workflow);
                        if wrong.is_empty() {
                            p.warnings.extend(warn);
                            Ok(p)
                        } else {
                            Err(wrong)
                        }
                    })
                };
                (text, read)
            }
        }
    };
    Listed {
        id,
        sha: ledger::hex::sha256_hex(&text),
        text,
        file: Some(file),
        read,
    }
}

/// Every workflow of an organization: the built-in one first, then each `.yaml` file of its folder by name. A
/// file named `.yml` is listed with that said, since it would otherwise be passed over without a word.
pub fn list(root: &Path, org: &str) -> Vec<Listed> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder_of(root, org))
        .map(|read| {
            read.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() || p.is_symlink())
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| !n.to_string_lossy().starts_with('.'))
                        && p.extension().is_some_and(|x| x == "yaml" || x == "yml")
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files.truncate(MAX_FILES);
    let mut out = vec![the_builtin()];
    for file in files {
        if file.extension().is_some_and(|x| x == "yml") {
            let mut l = read_file(root, org, file);
            l.read = Err(vec![Said {
                line: 0,
                step: String::new(),
                text: "a workflow file is named ID.yaml, not .yml".into(),
            }]);
            out.push(l);
        } else {
            out.push(read_file(root, org, file));
        }
    }
    out
}

/// One workflow by its id: the built-in one, or the organization's file. None: there is no such file.
pub fn load(root: &Path, org: &str, id: &str) -> Option<Listed> {
    if id == BUILTIN {
        return Some(the_builtin());
    }
    if !word_ok(id) {
        return None;
    }
    let file = file_of(root, org, id);
    file.is_file().then(|| read_file(root, org, file))
}

/// Whether a project of the organization `org` can name the workflow `id` for its new tasks: the organization has
/// it, and it can be used. Says why not.
pub fn named_usable(root: &Path, org: &str, id: &str) -> Result<(), String> {
    match load(root, org, id) {
        None => Err(format!("the organization {org:?} has no workflow {id:?}")),
        Some(l) => l
            .usable()
            .map(|_| ())
            .map_err(|why| format!("the workflow {id:?} cannot be used: {why}")),
    }
}

/// The workflow a new task of an organization gets where its project names none: the organization's
/// `default.yaml` when it is there, else the built-in one.
pub fn default_of(root: &Path, org: &str) -> &'static str {
    if file_of(root, org, ORG_DEFAULT).is_file() {
        ORG_DEFAULT
    } else {
        BUILTIN
    }
}

/// Write `text` to `path` whole: to a file beside it, then moved into place.
pub fn write_whole(path: &Path, text: &str) -> Result<(), String> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    crate::fsutil::write_atomic(path, text.as_bytes(), crate::fsutil::WriteOpts::PLAIN)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Write a workflow's file with exactly the text given. The text is read first as it will be read from the
/// file: one that would not be used is not written.
pub fn save(root: &Path, org: &str, id: &str, text: &str) -> Result<(PathBuf, Parsed), Vec<Said>> {
    let whole = |text: String| {
        vec![Said {
            line: 0,
            step: String::new(),
            text,
        }]
    };
    if id == BUILTIN {
        return Err(whole(
            "simple is the built-in workflow's name: give yours another id".into(),
        ));
    }
    if !word_ok(id) {
        return Err(whole(format!("a workflow's id must be {WORD_RULE}")));
    }
    let mut parsed = parse(id, text)?;
    let (wrong, warn) = check_in(root, org, &parsed.workflow);
    if !wrong.is_empty() {
        return Err(wrong);
    }
    parsed.warnings.extend(warn);
    let path = file_of(root, org, id);
    write_whole(&path, text).map_err(whole)?;
    Ok((path, parsed))
}
