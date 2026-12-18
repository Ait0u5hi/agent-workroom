//! The reply box: what the agent says it offers (models, thinking levels, modes, slash commands), the choices a person
//! makes for the next turn, files of the work copy a message points at, files and images attached to a message, and
//! messages that wait for the running turn.
//!
//! The menus are filled from what the agent program reported, not from a list of Workroom's: Claude Code answers its
//! `initialize` control request with its models and commands, an ACP agent sends its config options, modes and
//! commands. The last report is kept with the task, so the menus are there between turns.

use super::*;

/// At most this many files and images go with one message.
pub(super) const MAX_ATTACHMENTS: usize = 6;
/// An image as the page sends it, base64: the page scales a picture down before it sends it.
const MAX_IMAGE_B64: usize = 1_400_000;
/// A text file attached to a message.
pub(super) const MAX_TEXT_FILE: usize = 200 * 1024;
const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];
/// Any other file attached to a message (a PDF, a spreadsheet, an archive), as its bytes: it is saved in the work copy
/// for the agent to open with its own tools, and the message says where.
pub(super) const MAX_DOC: usize = 1024 * 1024;
/// Where in the work copy such files are saved. The folder holds an ignore file of its own, so nothing in it is in a
/// task's commit.
pub(super) const SAVED_DIR: [&str; 2] = [".workroom", "attachments"];
/// How many files of the work copy one search gives, and how many are looked through.
const FILES_SHOWN: usize = 50;
const FILES_LOOKED: usize = 200_000;
/// At most this many messages wait in a task.
const MAX_QUEUED: usize = 20;
/// The words of one waiting message, as a changed one may hold.
const MAX_QUEUED_TEXT: usize = 200_000;

/// The modes a task can be in. Workroom's rules apply in each; plan mode refuses every change to a file.
pub(super) const MODES: [&str; 3] = ["ask", "accept-edits", "plan"];

/// What goes with a message besides its words.
#[derive(Clone, Default, Debug)]
pub(super) struct Extra {
    /// Images: media type, base64 data and the name it had.
    pub images: Vec<(String, String, String)>,
    /// Text files: name and text.
    pub files: Vec<(String, String)>,
    /// Other files: saved in the work copy as the turn begins ([`save_docs`]), and named in the message.
    pub docs: Vec<Doc>,
    /// Paths in the work copy the message points at with `@`.
    pub mentions: Vec<String>,
    /// What Workroom tells the agent before the person's words, and does not show as theirs: that the task was
    /// reopened, say.
    pub preface: String,
    /// Messages from other agents that are given with this turn (`messages/`), as the agent is told them. They
    /// come first, and are not shown as the person's.
    pub messages: String,
    /// The messages from other agents a wake took for this turn (`messages/`), as their rows. The turn takes their
    /// chain on before it can run, so a message it sends at once is one hop further along it.
    pub woken: Vec<Value>,
    /// The waiting message this turn sends, by its id in `queued`. It leaves the line in the same step that writes
    /// the turn and makes the task working, so that no one reading the task sees the message in neither place, or a
    /// turn running in a task that says it is idle.
    pub queued: Option<i64>,
    /// The turn is the start again of one its account's usage limit cut (`rest.rs`): it is not started again a
    /// second time, and it goes on along the cut turn's chain of messages.
    pub after_limit: Option<super::rest::AfterLimit>,
}

/// A file attached to a message that is neither text nor a picture a model reads: its bytes go into the agent's work
/// copy, not into the prompt.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(super) struct Doc {
    /// The name it had, as shown.
    pub name: String,
    /// Its media type, as the page said it; empty when it said none.
    pub kind: String,
    /// Its bytes, base64, until it is saved.
    pub data: String,
    /// How many bytes it has.
    pub size: usize,
    /// Where it was saved, from the top of the work copy, once it was.
    pub at: String,
    /// Why it could not be saved, when it could not.
    pub why: String,
    /// A picture the person attached that the agent's model cannot be given as a picture ([`Extra::images_as_files`]).
    pub picture: bool,
}

impl Extra {
    /// Whether the message has anything attached.
    pub fn attached(&self) -> bool {
        !self.images.is_empty() || !self.files.is_empty() || !self.docs.is_empty()
    }

    /// The pictures go as files saved in the work copy, for an agent whose model cannot be given a picture: the
    /// message says where each is, so the agent can still open it with its own tools or hand it on. Gives their names.
    pub(super) fn images_as_files(&mut self) -> Vec<String> {
        let names: Vec<String> = self.images.iter().map(|(_, _, n)| n.clone()).collect();
        for (kind, data, name) in std::mem::take(&mut self.images) {
            let size = doc_size(&data).unwrap_or(data.len() / 4 * 3);
            self.docs.push(Doc {
                name,
                kind,
                data,
                size,
                picture: true,
                ..Doc::default()
            });
        }
        names
    }

    /// The attachments as they are kept with a queued message.
    pub(super) fn stored(&self) -> Value {
        json!({
            "images": self.images.iter().map(|(t, d, n)| json!({"type": t, "data": d, "name": n})).collect::<Vec<_>>(),
            "files": self.files.iter().map(|(n, t)| json!({"name": n, "text": t})).collect::<Vec<_>>(),
            "docs": self.docs.iter().map(|d| json!({"name": d.name, "type": d.kind, "data": d.data, "size": d.size})).collect::<Vec<_>>(),
        })
    }

    /// At most `n` files and pictures, the newest (last added) kept.
    pub(super) fn keep_newest(&mut self, n: usize) {
        while self.images.len() + self.files.len() + self.docs.len() > n {
            // The oldest of each kind goes first: pictures, then text files, then other files.
            if !self.images.is_empty() {
                self.images.remove(0);
            } else if !self.files.is_empty() {
                self.files.remove(0);
            } else {
                self.docs.remove(0);
            }
        }
    }

    /// Another message's attachments put after this one's.
    pub(super) fn add(&mut self, other: Extra) {
        self.images.extend(other.images);
        self.files.extend(other.files);
        self.docs.extend(other.docs);
    }

    /// The attachments of a waiting message's row, as its `extra` column keeps them.
    pub(super) fn stored_in(row: &Value) -> Extra {
        row["extra"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .map(|v| Extra::from_stored(&v))
            .unwrap_or_default()
    }

    pub(super) fn from_stored(v: &Value) -> Extra {
        let s = |x: &Value, k: &str| x[k].as_str().unwrap_or("").to_string();
        Extra {
            images: v["images"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| (s(x, "type"), s(x, "data"), s(x, "name")))
                .collect(),
            files: v["files"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| (s(x, "name"), s(x, "text")))
                .collect(),
            docs: v["docs"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| Doc {
                    name: s(x, "name"),
                    kind: s(x, "type"),
                    data: s(x, "data"),
                    size: x["size"].as_u64().unwrap_or(0) as usize,
                    ..Doc::default()
                })
                .collect(),
            mentions: Vec::new(),
            preface: String::new(),
            messages: String::new(),
            woken: Vec::new(),
            queued: None,
            after_limit: None,
        }
    }

    /// What the conversation and the record show of it: names and sizes, never the contents.
    pub fn shown(&self) -> Value {
        let mut list: Vec<Value> = self
            .images
            .iter()
            .map(|(t, d, n)| json!({"name": n, "type": t, "size": d.len() / 4 * 3}))
            .collect();
        list.extend(
            self.files
                .iter()
                .map(|(n, t)| json!({"name": n, "type": "text/plain", "size": t.len()})),
        );
        list.extend(self.docs.iter().map(|d| {
            let mut v = json!({"name": d.name, "type": d.kind, "size": d.size});
            if !d.at.is_empty() {
                v["path"] = json!(d.at);
            }
            if !d.why.is_empty() {
                v["not_saved"] = json!(d.why);
            }
            v
        }));
        Value::Array(list)
    }

    /// The text of the attached files, put after the person's words.
    pub fn text_after(&self, prompt: &str) -> String {
        let mut text = if self.preface.is_empty() {
            prompt.to_string()
        } else {
            format!(
                "[Workroom] {}\n\n[The person's message]\n\n{prompt}",
                self.preface
            )
        };
        for (name, body) in &self.files {
            text.push_str(&format!(
                "\n\n[File attached by the person: {name}]\n{body}\n[End of {name}]"
            ));
        }
        for d in &self.docs {
            if d.at.is_empty() {
                text.push_str(&format!(
                    "\n\n[File attached by the person: {}. It could not be saved in your working folder: {}]",
                    d.name,
                    if d.why.is_empty() { "it was not saved" } else { &d.why }
                ));
            } else if d.picture {
                text.push_str(&format!(
                    "\n\n[Picture attached by the person: {}, saved in your working folder at {} ({} bytes, {}). Your \
                     model cannot be given pictures here, so it was not shown to you; open it with your own tools if \
                     they can read it, and say so if you need it described in words.]",
                    d.name, d.at, d.size, d.kind
                ));
            } else {
                text.push_str(&format!(
                    "\n\n[File attached by the person: {}, saved in your working folder at {} ({} bytes{}). Open it there \
                     with your own tools.]",
                    d.name,
                    d.at,
                    d.size,
                    if d.kind.is_empty() { String::new() } else { format!(", {}", d.kind) }
                ));
            }
        }
        if !self.messages.is_empty() {
            text = format!(
                "[Workroom] {}\n\n[What started this turn]\n\n{text}",
                self.messages
            );
        }
        text
    }
}

/// A file's name as given, made safe to show and to put in a prompt: one line, no control characters, not too long.
fn clean_name(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    let name = clip(&name, 160);
    if name.is_empty() {
        "attachment".into()
    } else {
        name
    }
}

fn is_base64(s: &str) -> bool {
    !s.is_empty()
        && s.len().is_multiple_of(4)
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
}

/// How many bytes a file sent as base64 has, when it is base64 and not larger than [`MAX_DOC`].
fn doc_size(data: &str) -> Option<usize> {
    if data.is_empty() {
        return Some(0);
    }
    if !is_base64(data) || data.len() / 4 * 3 > MAX_DOC + 2 {
        return None;
    }
    let pad = data.bytes().rev().take_while(|b| *b == b'=').count();
    let size = data.len() / 4 * 3 - pad.min(2);
    (size <= MAX_DOC).then_some(size)
}

/// The name a saved file gets in [`SAVED_DIR`]: the last part of the name it had, in letters, digits and a few signs,
/// not hidden and not too long. Nothing in it names another folder.
pub(super) fn saved_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let kept: String = last
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "._-+()=,@ ".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let kept = kept.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let kept: String = kept.chars().take(100).collect();
    let kept = kept.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    if kept.is_empty() {
        "attachment".into()
    } else {
        kept.to_string()
    }
}

/// `name` with `-N` before its extension: `report.pdf` is `report-2.pdf`.
fn numbered(name: &str, n: usize) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem}-{n}.{ext}"),
        _ => format!("{name}-{n}"),
    }
}

/// Save the attached files of a message in the work copy `work`, under [`SAVED_DIR`], each under a name of its own:
/// one that is there already with other bytes is not written over, and one there with the same bytes is used again.
/// The folder gets an ignore file that leaves it out of every commit. No link is followed on the way: the work copy
/// is the agent's, and a link it put there would have Workroom write elsewhere. A file that cannot be saved says why,
/// and the message says so; the turn goes on.
pub(super) fn save_docs(work: &Path, docs: &mut [Doc]) {
    let mut dir = None;
    for d in docs
        .iter_mut()
        .filter(|d| d.at.is_empty() && d.why.is_empty())
    {
        let saved = (|| -> Result<String, String> {
            let bytes = <base64ct::Base64 as base64ct::Encoding>::decode_vec(&d.data)
                .map_err(|_| "its bytes were not readable".to_string())?;
            let fd = match &dir {
                Some(fd) => fd,
                None => dir.insert(saved_dir(work)?),
            };
            put_new(fd, &saved_name(&d.name), &bytes)
        })();
        match saved {
            Ok(name) => {
                d.at = format!("{}/{name}", SAVED_DIR.join("/"));
                d.data = String::new();
            }
            Err(why) => d.why = why,
        }
    }
}

/// The folder [`SAVED_DIR`] in `work`, made where it is not there, opened without following a link.
fn saved_dir(work: &Path) -> Result<std::os::fd::OwnedFd, String> {
    use rustix::fs::{mkdirat, openat, Mode, OFlags, CWD};
    let open = OFlags::DIRECTORY | OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut fd = openat(CWD, work, open, Mode::empty())
        .map_err(|e| format!("the working folder could not be opened ({e})"))?;
    for part in SAVED_DIR {
        match mkdirat(&fd, part, Mode::from_raw_mode(0o755)) {
            Ok(()) | Err(rustix::io::Errno::EXIST) => {}
            Err(e) => return Err(format!("the folder {part} could not be made ({e})")),
        }
        fd = openat(&fd, part, open, Mode::empty())
            .map_err(|e| format!("{part} is not a folder that can be written ({e})"))?;
    }
    // Made once: the agent may change it, as it may change anything of its own work copy.
    if let Ok(ignore) = openat(
        &fd,
        ".gitignore",
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o644),
    ) {
        use std::io::Write;
        let _ = std::fs::File::from(ignore).write_all(
            b"# Files attached to messages in Workroom, saved here for the agent: never committed.\n*\n",
        );
    }
    Ok(fd)
}

/// Write `bytes` as a new file in `dir`, as `name` or, where that is taken by another file, as `name-2` and on; a file
/// there with the same bytes is used as it is. Returns the name used.
fn put_new(dir: &std::os::fd::OwnedFd, name: &str, bytes: &[u8]) -> Result<String, String> {
    use rustix::fs::{openat, Mode, OFlags};
    use std::io::{Read, Write};
    for n in 1..=100 {
        let try_name = if n == 1 {
            name.to_string()
        } else {
            numbered(name, n)
        };
        match openat(
            dir,
            try_name.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o644),
        ) {
            Ok(fd) => {
                std::fs::File::from(fd)
                    .write_all(bytes)
                    .map_err(|e| format!("it could not be written ({e})"))?;
                return Ok(try_name);
            }
            Err(rustix::io::Errno::EXIST) => {
                // The same file, saved for an earlier message: used again, not saved twice.
                let same = openat(
                    dir,
                    try_name.as_str(),
                    OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .ok()
                .map(std::fs::File::from)
                .filter(|f| {
                    f.metadata()
                        .is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
                })
                .and_then(|f| {
                    let mut had = Vec::with_capacity(bytes.len());
                    f.take(bytes.len() as u64 + 1).read_to_end(&mut had).ok()?;
                    Some(had == bytes)
                })
                .unwrap_or(false);
                if same {
                    return Ok(try_name);
                }
            }
            Err(e) => return Err(format!("it could not be written ({e})")),
        }
    }
    Err("too many files of that name are there already".into())
}

/// The attachments of a message as the page sent them: `[{name, type, data}]` for an image (base64), `[{name, text}]`
/// for a text file, and `[{name, type, data}]` for any other file, whose bytes are saved in the work copy as the
/// message's turn begins ([`save_docs`]).
pub(super) fn attachments_of(body: &Value) -> R<Extra> {
    let list = match &body["attachments"] {
        Value::Null => return Ok(Extra::default()),
        Value::Array(list) => list,
        _ => return Err(no(400, "attachments is a list")),
    };
    if list.len() > MAX_ATTACHMENTS {
        return Err(no(
            400,
            format!("a message takes at most {MAX_ATTACHMENTS} files and images"),
        ));
    }
    let mut extra = Extra::default();
    for a in list {
        let name = clean_name(a["name"].as_str().unwrap_or(""));
        if let Some(text) = a["text"].as_str() {
            if text.len() > MAX_TEXT_FILE {
                return Err(no(
                    400,
                    format!(
                        "{name} is larger than {} KB; attach a smaller file or point at it with @",
                        MAX_TEXT_FILE / 1024
                    ),
                ));
            }
            if text.contains('\0') {
                return Err(no(
                    400,
                    format!(
                        "{name} is not a text file: send its bytes as data, and it is saved in the work copy"
                    ),
                ));
            }
            extra.files.push((name, text.to_string()));
            continue;
        }
        let kind = a["type"].as_str().unwrap_or("").trim();
        let data = a["data"].as_str().unwrap_or("");
        if !IMAGE_TYPES.contains(&kind) {
            // Neither text nor a picture a model reads: a file for the agent to open, saved in its work copy.
            let size = doc_size(data).ok_or_else(|| {
                no(
                    400,
                    format!(
                        "{name} is larger than {} MB, or not readable; put it in the project and point at it with @",
                        MAX_DOC / (1024 * 1024)
                    ),
                )
            })?;
            let kind: String = kind
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || "/.+-_".contains(*c))
                .take(100)
                .collect();
            extra.docs.push(Doc {
                name,
                kind,
                data: data.to_string(),
                size,
                ..Doc::default()
            });
            continue;
        }
        if data.len() > MAX_IMAGE_B64 || !is_base64(data) {
            return Err(no(
                400,
                format!("{name}: the image is too large or not readable"),
            ));
        }
        extra
            .images
            .push((kind.to_string(), data.to_string(), name));
    }
    Ok(extra)
}

/// The files of the work copy a message points at: words that start with `@` and name a file or folder in it. A word
/// that names nothing there is left as it is, as words.
pub(super) fn mentions_in(text: &str, worktree: &Path) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let Some(path) = word.strip_prefix('@') else {
            continue;
        };
        let path = path.trim_end_matches(['.', ',', ';', ':', ')', '!', '?', '"', '\'']);
        if path.is_empty()
            || path.starts_with('/')
            || path.split('/').any(|p| p == ".." || p == ".git")
            || !path
                .chars()
                .all(|c| c.is_alphanumeric() || "._-/+@~".contains(c))
        {
            continue;
        }
        let full = worktree.join(path);
        let inside = std::fs::canonicalize(&full)
            .ok()
            .zip(std::fs::canonicalize(worktree).ok())
            .is_some_and(|(f, w)| f.starts_with(&w));
        if inside && !found.iter().any(|f| f == path) {
            found.push(path.to_string());
        }
        if found.len() >= 20 {
            break;
        }
    }
    found
}

/// A choice of model or thinking level as an agent names it: letters, digits and a few signs.
pub(super) fn valid_choice(text: &str) -> bool {
    text.len() <= 120
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._:/@[]".contains(c))
}

/// How well a path matches what was typed: a lower number is better, None is no match.
fn rank(path: &str, typed: &str) -> Option<usize> {
    if typed.is_empty() {
        return Some(path.matches('/').count() * 1000 + path.len());
    }
    let p = path.to_lowercase();
    let t = typed.to_lowercase();
    let name = p.rsplit('/').next().unwrap_or(&p);
    if name.starts_with(&t) {
        return Some(p.len());
    }
    if let Some(at) = p.find(&t) {
        return Some(10_000 + at * 10 + p.len());
    }
    // The letters in order, with anything between them.
    let mut letters = t.chars().filter(|c| !c.is_whitespace());
    let mut want = letters.next();
    for c in p.chars() {
        if Some(c) == want {
            want = letters.next();
        }
    }
    want.is_none().then(|| 100_000 + p.len())
}

/// The list of choices an ACP config option gives, its groups made flat.
fn option_values(option: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for o in option["options"].as_array().into_iter().flatten() {
        if let Some(inner) = o["options"].as_array() {
            for i in inner {
                out.push(json!({"value": i["value"], "name": i["name"], "description": i["description"]}));
            }
        } else {
            out.push(
                json!({"value": o["value"], "name": o["name"], "description": o["description"]}),
            );
        }
    }
    out
}

/// What an ACP agent's config options, modes and models say it offers, in the report's words.
pub(super) fn acp_offer(result: &Value) -> Value {
    let mut r = json!({});
    let options = result["configOptions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let by = |category: &str| {
        options
            .iter()
            .find(|o| o["category"] == category && o["type"] == "select")
    };
    if let Some(o) = by("model") {
        r["models"] = json!(option_values(o));
        r["model_now"] = o["currentValue"].clone();
        r["model_option"] = o["id"].clone();
    } else if let Some(m) = result["models"].as_object() {
        // The older, unstable way: a list of models and `session/set_model`.
        r["models"] = json!(m
            .get("availableModels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|x| json!({"value": x["modelId"], "name": x["name"], "description": x["description"]}))
            .collect::<Vec<_>>());
        r["model_now"] = m.get("currentModelId").cloned().unwrap_or(Value::Null);
        r["model_option"] = Value::Null;
    }
    if let Some(o) = by("thought_level") {
        r["efforts"] = json!(option_values(o));
        r["effort_now"] = o["currentValue"].clone();
        r["effort_option"] = o["id"].clone();
    }
    if let Some(o) = by("mode") {
        r["modes"] = json!(option_values(o));
        r["mode_now"] = o["currentValue"].clone();
        r["mode_option"] = o["id"].clone();
    } else if let Some(m) = result["modes"].as_object() {
        r["modes"] = json!(m
            .get("availableModes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|x| json!({"value": x["id"], "name": x["name"], "description": x["description"]}))
            .collect::<Vec<_>>());
        r["mode_now"] = m.get("currentModeId").cloned().unwrap_or(Value::Null);
        r["mode_option"] = Value::Null;
    }
    r
}

/// How many tokens the conversation holds after an answer of Claude Code's: all it read (new, from the cache and
/// written to the cache) and what it wrote. None when the answer says nothing of it.
pub(super) fn context_used(usage: &Value) -> Option<i64> {
    let input = usage["input_tokens"].as_i64()?;
    Some(
        input
            + usage["cache_creation_input_tokens"].as_i64().unwrap_or(0)
            + usage["cache_read_input_tokens"].as_i64().unwrap_or(0)
            + usage["output_tokens"].as_i64().unwrap_or(0),
    )
}

/// The most the model's conversation holds, from a result's `modelUsage`: the model's own entry, or else the
/// largest window of those it used.
pub(super) fn context_size(model_usage: &Value, model: &str) -> Value {
    let own = model_usage[model]["contextWindow"].as_i64();
    let largest = model_usage
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .filter_map(|u| u["contextWindow"].as_i64())
        .max();
    own.or(largest).map_or(Value::Null, |n| json!(n))
}

/// How full Claude Code says the conversation is, from its answer to `get_context_usage`: what it holds of the
/// window it is measured against, which is the point where the program compacts it when it does so by itself.
pub(super) fn claude_context(r: &Value) -> Option<Value> {
    let used = r["totalTokens"].as_i64()?;
    let size = r["rawMaxTokens"].as_i64().filter(|n| *n > 0)?;
    let compacts = r["isAutoCompactEnabled"].as_bool().unwrap_or(false);
    Some(json!({"used": used, "size": size, "compacts": compacts,
        "compacts_at": if compacts { r["autoCompactThreshold"].clone() } else { Value::Null }}))
}

/// What Claude Code's answer to the `initialize` control request offers: its models with their effort levels, and
/// its commands. Its account is not kept. A model it lists twice is offered once, as it first listed it.
pub(super) fn claude_offer(r: &Value) -> Value {
    let mut models: Vec<Value> = Vec::new();
    for m in r["models"].as_array().into_iter().flatten().take(100) {
        if models.iter().any(|had| had["value"] == m["value"]) {
            continue;
        }
        models.push(
            json!({"value": m["value"], "name": m["displayName"], "description": m["description"],
            "efforts": m["supportedEffortLevels"]}),
        );
    }
    json!({"protocol": "claude", "models": models, "images": true,
        "commands": commands_of(&r["commands"], |c| c["argumentHint"].clone())})
}

/// What model servers said of whether their model reads pictures ([`usage::server_vision`]), by address and model,
/// with when it was asked. An answer is kept for [`VISION_KEPT`] (a model can be loaded again with its vision part),
/// no answer for a minute: a server that was down when Workroom started is asked again at the next picture.
static VISION: Mutex<BTreeMap<String, (std::time::Instant, Option<bool>)>> =
    Mutex::new(BTreeMap::new());
const VISION_KEPT: Duration = Duration::from_secs(600);
const NO_VISION_ANSWER_KEPT: Duration = Duration::from_secs(60);
fn vision_fresh(at: std::time::Instant, seen: Option<bool>) -> bool {
    at.elapsed()
        < if seen.is_some() {
            VISION_KEPT
        } else {
            NO_VISION_ANSWER_KEPT
        }
}
fn vision_key(server: &agent::server::ModelServer) -> String {
    format!("{} {}", server.base_url(), server.model)
}

/// What the server said last of its model and pictures, when it was asked within [`VISION_KEPT`]; nothing is asked.
pub(super) fn known_vision(server: &agent::server::ModelServer) -> Option<bool> {
    lock(&VISION)
        .get(&vision_key(server))
        .filter(|(at, _)| at.elapsed() < VISION_KEPT)
        .and_then(|(_, seen)| *seen)
}

/// Whether the server's model reads pictures, asked of it unless it was asked within [`VISION_KEPT`]. The question
/// takes at most a few seconds, outside every lock.
pub(super) fn server_vision(server: &agent::server::ModelServer) -> Option<bool> {
    if let Some((at, seen)) = lock(&VISION).get(&vision_key(server)) {
        if vision_fresh(*at, *seen) {
            return *seen;
        }
    }
    let seen = usage::server_vision(server);
    lock(&VISION).insert(vision_key(server), (std::time::Instant::now(), seen));
    seen
}

/// The one model an agent asks for whatever a menu names: a model server's, or that of a key account that names one.
/// The program is given it under every name it has for a model (`agent::server::ModelServer::env`), so a choice of
/// another changes nothing. None for an account that leaves the choice to its program.
pub(crate) fn fixed_model(agent: &AgentEntry) -> Option<String> {
    agent
        .server
        .as_ref()
        .map(|s| s.model.clone())
        .filter(|m| !m.is_empty())
}

/// What an agent offers, with its models as they are for an account that fixes its model: that model alone, as the
/// default, said with where it runs and who pays, and with no price. The program's own list would offer choices that
/// change nothing (Claude Code lists its own models and their prices, and the server's model again under each of its
/// words). An offer that says nothing of models is left as it is.
pub(super) fn pin_models(offer: &mut Value, agent: &AgentEntry) {
    // A model server that said its model reads no pictures: the page attaches a picture as a file for it.
    if let Some(server) = agent.server.as_ref() {
        if offer.get("images").is_some() && known_vision(server) == Some(false) {
            offer["images"] = json!(false);
        }
    }
    let (Some(server), Some(model)) = (agent.server.as_ref(), fixed_model(agent)) else {
        return;
    };
    if offer.get("models").is_none() {
        return;
    }
    let description = if server.key.is_some() {
        format!(
            "The one model of this account, at {}: billed to its key's account",
            server.base_url()
        )
    } else {
        format!(
            "The one model of your own server at {}: free, nothing is billed",
            server.base_url()
        )
    };
    offer["models"] = json!([{"value": "default", "name": model, "description": description}]);
}

/// The commands an agent lists, in the report's words.
pub(super) fn commands_of(list: &Value, hint: impl Fn(&Value) -> Value) -> Value {
    json!(list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["name"].as_str().is_some_and(|n| !n.is_empty()))
        .take(400)
        .map(
            |c| json!({"name": clip(c["name"].as_str().unwrap_or(""), 120),
            "description": clip(c["description"].as_str().unwrap_or(""), 300), "hint": hint(c)})
        )
        .collect::<Vec<_>>())
}

/// The ACP requests that make the agent's conversation use the task's choices, each once, before the prompt. Only a
/// model or thinking level the agent itself offered is asked for, and of its modes only plan and `default`: another
/// mode could let the agent act without asking, which is how Workroom's rules see what it does.
pub(super) fn acp_choices(
    offer: &Value,
    model: &str,
    effort: &str,
    mode: &str,
) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let offers = |list: &str, value: &str| {
        offer[list]
            .as_array()
            .into_iter()
            .flatten()
            .any(|x| x["value"] == value)
    };
    let config = |id: &Value, value: &str| {
        (
            "session/set_config_option".to_string(),
            json!({"configId": id, "value": value}),
        )
    };
    if !model.is_empty() && offer["model_now"] != model && offers("models", model) {
        out.push(if offer["model_option"].is_string() {
            config(&offer["model_option"], model)
        } else {
            ("session/set_model".to_string(), json!({"modelId": model}))
        });
    }
    if !effort.is_empty() && offer["effort_now"] != effort && offers("efforts", effort) {
        out.push(config(&offer["effort_option"], effort));
    }
    // Any other mode the conversation is in (one the agent chose for itself, or the person approved during an
    // earlier turn) is left for the task's own, so no turn starts in a mode that acts without asking.
    let want = if mode == "plan" { "plan" } else { "default" };
    if offer["mode_now"].as_str().is_some_and(|now| now != want) && offers("modes", want) {
        out.push(if offer["mode_option"].is_string() {
            config(&offer["mode_option"], want)
        } else {
            ("session/set_mode".to_string(), json!({"modeId": want}))
        });
    }
    out
}

impl Engine {
    /// Keep what the task's agent says it offers. The page is told when it changed.
    pub(super) fn report(&self, task_id: i64, mut patch: Value) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if patch.get("models").is_some() {
            if let Ok(agent) = self.agent_of_task(task_id) {
                pin_models(&mut patch, &agent);
            }
        }
        let mut report: Value = task["agent_report"]
            .as_str()
            .and_then(|s| serde_json::from_str(s).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));
        let before = report.clone();
        if let (Some(r), Some(p)) = (report.as_object_mut(), patch.as_object()) {
            for (k, v) in p {
                r.insert(k.clone(), v.clone());
            }
            r.insert("agent".into(), json!(self.agent_id(task_id)));
        }
        if report == before {
            return;
        }
        let text = report.to_string();
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET agent_report = ?1 WHERE id = ?2",
                params![text, task_id],
            )
        });
        // The event holds what changed, not the whole report: the list of the program's commands and models is
        // long and the same turn after turn, while how full the conversation is changes with every answer. The
        // whole report is in the task's row; a reader of the events puts each change over what it has.
        let changed: serde_json::Map<String, Value> = report
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, v)| before.get(k.as_str()) != Some(*v))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        self.emit(task_id, 0, "agent_report", Value::Object(changed));
    }

    /// What each agent of the settings offers, for a task that has no report of its own yet: what its program, as it
    /// is started now, last said (at Workroom's start or in a turn), by the agent's id. Read from memory: no task row.
    pub(super) fn reports_by_agent(&self) -> Value {
        let now = self.agents();
        let mut out = serde_json::Map::new();
        for a in std::iter::once(&now.every)
            .chain(now.projects.values())
            .chain(now.choices.values())
        {
            if out.contains_key(&a.id) {
                continue;
            }
            if let Some(v) = self.offer_of(a) {
                out.insert(a.id.clone(), v);
            }
        }
        Value::Object(out)
    }

    /// The model, thinking level or mode of a task, for its next turn. Each change is written to the record and shown
    /// in the conversation.
    pub fn set_config(&self, task_id: i64, body: &Value) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        let report: Value = task["agent_report"]
            .as_str()
            .and_then(|s| serde_json::from_str(s).ok())
            .or_else(|| {
                self.agent_of_task(task_id)
                    .ok()
                    .and_then(|a| self.offer_of(&a))
            })
            .unwrap_or(Value::Null);
        // A choice is said by the name the agent gave it.
        let named = |list: &str, value: &str| {
            report[list]
                .as_array()
                .into_iter()
                .flatten()
                .find(|m| m["value"] == value)
                .and_then(|m| m["name"].as_str())
                .unwrap_or(value)
                .to_string()
        };
        let mut said = Vec::new();
        let mut changed = serde_json::Map::new();
        for key in ["model", "effort", "mode"] {
            let Some(value) = body.get(key).filter(|v| !v.is_null()) else {
                continue;
            };
            let value = value
                .as_str()
                .ok_or_else(|| no(400, format!("{key} is text")))?
                .trim()
                .to_string();
            if key == "mode" {
                if !MODES.contains(&value.as_str()) {
                    return Err(no(400, "mode is ask, accept-edits or plan"));
                }
                let rule = self.agent_of_task(task_id)?.rules.edits;
                if value == "accept-edits" && rule == agent::rules::Answer::Deny {
                    return Err(no(
                        409,
                        "your rules do not let an agent change files (rules.edits is deny)",
                    ));
                }
            } else if !valid_choice(&value) {
                return Err(no(400, format!("{key} is a name the agent offered")));
            }
            let before = task[key].as_str().unwrap_or("").to_string();
            if before == value {
                continue;
            }
            changed.insert(key.into(), json!({"from": before, "to": value}));
            said.push(match key {
                "model" if value.is_empty() => "the model to the agent's default".to_string(),
                "model" => format!("the model to {}", named("models", &value)),
                "effort" if value.is_empty() => "thinking to the agent's default".to_string(),
                "effort" => format!("thinking to {value}"),
                _ => format!(
                    "the mode to {}",
                    match value.as_str() {
                        "accept-edits" => "edits go ahead",
                        "plan" => "plan first",
                        _ => "asks before edits",
                    }
                ),
            });
            let sql = format!("UPDATE tasks SET {key} = ?1 WHERE id = ?2");
            self.db(|c| db::exec(c, &sql, params![value, task_id]))?;
        }
        if changed.is_empty() {
            return self.task_view(task_id);
        }
        self.rec(
            "person",
            "task.config",
            &subject(task_id),
            Value::Object(changed),
        )
        .map_err(|e| no(500, e))?;
        let running = self.running_session(task_id)?.is_some();
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("You set {}. {}", said.join(" and "),
                if running { "It applies from the next turn, after this one." } else { "It applies from the next turn." }),
                "config": true}),
        );
        self.task_view(task_id)
    }

    /// Files of the task's work copy that match what was typed after `@`.
    pub fn task_files(&self, task_id: i64, typed: &str) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        let wt = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        if !wt.is_dir() {
            return Ok(json!({"files": [], "why": "the task has no work copy yet"}));
        }
        let all = worktree::files(&wt, FILES_LOOKED).map_err(|e| no(500, e))?;
        let typed = clip(typed.trim(), 200);
        let mut ranked: Vec<(usize, &String)> = all
            .iter()
            .filter_map(|p| rank(p, &typed).map(|r| (r, p)))
            .collect();
        ranked.sort();
        let files: Vec<&String> = ranked.iter().take(FILES_SHOWN).map(|(_, p)| *p).collect();
        let changed = worktree::changed(&wt).unwrap_or_default();
        Ok(json!({
            "files": files.iter().map(|p| json!({"path": p, "changed": changed.contains(p)})).collect::<Vec<_>>(),
            "total": ranked.len(),
        }))
    }

    /// Save a message's attached files in the work copy of the session's sandbox (`live`), where its agent opens
    /// them. One that could not be saved is said on the task and in the record, and the message tells the agent so.
    pub(super) fn save_attached(&self, task_id: i64, sid: i64, live: &Live, extra: &mut Extra) {
        if !extra.images.is_empty() && !self.takes_images(task_id) {
            self.pictures_as_files(task_id, sid, extra);
        }
        if extra
            .docs
            .iter()
            .all(|d| !d.at.is_empty() || !d.why.is_empty())
        {
            return;
        }
        let work = lock(&live.fence).work_copy().to_path_buf();
        save_docs(&work, &mut extra.docs);
        let failed: Vec<Value> = extra
            .docs
            .iter()
            .filter(|d| !d.why.is_empty())
            .map(|d| json!({"name": d.name, "why": d.why}))
            .collect();
        if failed.is_empty() {
            return;
        }
        let names: Vec<&str> = extra
            .docs
            .iter()
            .filter(|d| !d.why.is_empty())
            .map(|d| d.name.as_str())
            .collect();
        self.emit(
            task_id,
            sid,
            "note",
            json!({"text": format!("Not saved in the work copy, so the agent cannot open it: {}.", names.join(", ")), "error": true}),
        );
        self.note(
            task_id,
            "workroom",
            "work.problem",
            json!({"session": sid, "what": "attachment", "files": failed}),
        );
    }

    /// Whether the task's agent is given pictures as pictures. Not when its model server said its model reads none
    /// (asked now when it was not lately: llama.cpp's server refuses the whole message otherwise), nor when the agent
    /// itself said it takes none, at its last turn or when it was asked. Until anything is known, it is taken to.
    pub(super) fn takes_images(&self, task_id: i64) -> bool {
        if let Ok(agent) = self.agent_of_task(task_id) {
            if agent.server.as_ref().and_then(server_vision) == Some(false) {
                return false;
            }
        }
        let said = self
            .row("tasks", task_id)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(t["agent_report"].as_str()?).ok());
        said.is_none_or(|r| r["images"] != json!(false))
    }

    /// The message's pictures go as files in the work copy, and the task says so.
    pub(super) fn pictures_as_files(&self, task_id: i64, sid: i64, extra: &mut Extra) {
        let names = extra.images_as_files();
        if names.is_empty() {
            return;
        }
        self.emit(
            task_id,
            sid,
            "note",
            json!({"text": format!(
                "This agent's model cannot be given pictures, so {} went as a file in the work copy, and the agent was told where.",
                names.join(", ")
            )}),
        );
    }

    /// A message for the task's author. While a turn runs it waits, and is sent when that turn ends. After a restart of
    /// Workroom this is also how a session is resumed.
    pub fn prompt_or_queue(self: &Arc<Self>, task_id: i64, body: &Value) -> R<Value> {
        let text = body["text"].as_str().unwrap_or("").trim().to_string();
        // A past task the person picked goes as its summary, which the server builds (`referred.rs`).
        let (body, referred) = self.with_referred(task_id, body)?;
        let body = &body;
        let extra = attachments_of(body)?;
        if text.is_empty() && !extra.attached() {
            return Err(no(400, "a follow-up needs text"));
        }
        let text = if text.is_empty() {
            "Look at what I attached.".to_string()
        } else {
            text
        };
        let mut extra = extra;
        // A finished or discarded task takes more work: the message reopens it, and the agent is told how.
        if let Some(preface) = self.reopen(task_id, &text)? {
            extra.preface = preface;
        }
        let task = self.row("tasks", task_id)?;
        // Messages held back after a turn that failed stay held: one written now, with nothing running, goes now.
        let waiting = self.queued(task_id)?;
        // While the item's account rests after its usage limit, and no account of `agent.fallback` can take the
        // item, a message waits for the reset, as it waits for a running turn, and goes by itself then (`rest.rs`).
        let resting = task["state"] != TaskState::New
            && self.resting(&self.agent_id(task_id)).is_some()
            && self.fallback_to(task_id).is_none();
        let running = self.running_session(task_id)?.is_some();
        if resting || running {
            if waiting.len() >= MAX_QUEUED {
                return Err(no(
                    409,
                    format!("{MAX_QUEUED} messages wait already; send one now or drop some"),
                ));
            }
            let stored = extra.stored().to_string();
            let id = self.db(|c| {
                db::insert(
                    c,
                    "INSERT INTO queued (task_id, text, extra, created_ts, rest, pos) VALUES (?1, ?2, ?3, ?4, ?5, \
                     (SELECT COALESCE(MAX(pos), 0) + 1 FROM queued WHERE task_id = ?1))",
                    // Waiting for the account's reset, not for a turn: it goes after the reset, whatever the item's
                    // last turn came to, as the person was told.
                    params![task_id, text, stored, now(), resting && !running],
                )
            })?;
            self.rec(
                "person",
                "prompt.queue",
                &subject(task_id),
                json!({"queued": id, "text": clip(&text, 2000), "attachments": extra.shown()}),
            )
            .map_err(|e| no(500, e))?;
            self.emit(
                task_id,
                0,
                "queue",
                json!({"queued": self.queued(task_id)?}),
            );
            self.note_referred(task_id, &referred);
            // The turn may have ended while this was stored.
            self.send_queued(task_id);
            let mut view = self.task_view(task_id)?;
            view["queued_now"] = json!(id);
            return Ok(view);
        }
        // Where the step the task is in says what a person's message sets off (`on: comment`), that is what
        // happens with it, and only that.
        if self.flow_comment(task_id, &text, &extra)? {
            self.note_referred(task_id, &referred);
            return self.task_view(task_id);
        }
        self.not_while_flowing(task_id)?;
        if task["state"] == TaskState::New {
            return Err(no(409, "start the agent first"));
        }
        let s = self.author_session(task_id)?;
        self.begin_turn_with(s["id"].as_i64().unwrap_or(0), &text, "person", extra)?;
        self.note_referred(task_id, &referred);
        self.task_view(task_id)
    }

    /// The messages that wait in a task, oldest first, without their attachments' contents.
    pub(super) fn queued(&self, task_id: i64) -> R<Vec<Value>> {
        self.db(|c| queued_in(c, task_id))
    }

    /// Send a waiting message now: the running turn is stopped, and the message goes when it has ended.
    pub fn queued_now(self: &Arc<Self>, task_id: i64, id: i64) -> R<Value> {
        let n = self.db(|c| {
            c.execute(
                "UPDATE queued SET now = 1 WHERE id = ?1 AND task_id = ?2",
                params![id, task_id],
            )
            .map_err(|e| e.to_string())
        })?;
        if n == 0 {
            return Err(no(404, "that message is not waiting any more"));
        }
        if let Some(s) = self.running_session(task_id)? {
            // Claude Code takes it into the running turn without stopping it; any other agent is stopped first.
            let live = lock(&self.live)
                .get(&s["id"].as_i64().unwrap_or(0))
                .cloned();
            if live.is_none_or(|live| self.steer(&live, Some(id)) == 0) {
                self.stop(task_id)?;
            }
        } else {
            self.send_queued(task_id);
        }
        self.emit(
            task_id,
            0,
            "queue",
            json!({"queued": self.queued(task_id)?}),
        );
        self.task_view(task_id)
    }

    /// Take a waiting message back: it is not sent. Its words are given back, for the page to put in the box.
    pub fn queued_drop(&self, task_id: i64, id: i64) -> R<Value> {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT text FROM queued WHERE id = ?1 AND task_id = ?2",
                params![id, task_id],
            )
        })?;
        let Some(row) = row else {
            return Err(no(404, "that message is not waiting any more"));
        };
        self.db(|c| db::exec(c, "DELETE FROM queued WHERE id = ?1", params![id]))?;
        self.rec(
            "person",
            "prompt.unqueue",
            &subject(task_id),
            json!({"queued": id}),
        )
        .map_err(|e| no(500, e))?;
        self.emit(
            task_id,
            0,
            "queue",
            json!({"queued": self.queued(task_id)?}),
        );
        Ok(json!({"text": row["text"]}))
    }

    /// Move a waiting message to another place in the line: `to` counts from 0, the first to go.
    pub fn queued_move(&self, task_id: i64, id: i64, body: &Value) -> R<Value> {
        let to = body["to"]
            .as_u64()
            .ok_or_else(|| no(400, "to is the place, counted from 0"))?;
        let mut order: Vec<i64> = self
            .queued(task_id)?
            .iter()
            .filter_map(|q| q["id"].as_i64())
            .collect();
        let Some(at) = order.iter().position(|q| *q == id) else {
            return Err(no(404, "that message is not waiting any more"));
        };
        order.remove(at);
        let to = usize::try_from(to).unwrap_or(usize::MAX).min(order.len());
        order.insert(to, id);
        self.db(|c| {
            for (i, q) in order.iter().enumerate() {
                db::exec(
                    c,
                    "UPDATE queued SET pos = ?1 WHERE id = ?2 AND task_id = ?3",
                    params![i as i64 + 1, q, task_id],
                )?;
            }
            Ok(())
        })?;
        self.rec(
            "person",
            "prompt.queue.move",
            &subject(task_id),
            json!({"queued": id, "to": to}),
        )
        .map_err(|e| no(500, e))?;
        self.emit(
            task_id,
            0,
            "queue",
            json!({"queued": self.queued(task_id)?}),
        );
        self.task_view(task_id)
    }

    /// Change the words of a waiting message. Its attachments stay with it.
    pub fn queued_edit(&self, task_id: i64, id: i64, body: &Value) -> R<Value> {
        let text = body["text"].as_str().unwrap_or("").trim().to_string();
        if text.is_empty() {
            return Err(no(400, "a waiting message needs text; remove it instead"));
        }
        if text.len() > MAX_QUEUED_TEXT {
            return Err(no(413, "that message is too long"));
        }
        let n = self.db(|c| {
            c.execute(
                "UPDATE queued SET text = ?1 WHERE id = ?2 AND task_id = ?3",
                params![text, id, task_id],
            )
            .map_err(|e| e.to_string())
        })?;
        if n == 0 {
            return Err(no(404, "that message is not waiting any more"));
        }
        self.rec(
            "person",
            "prompt.queue.edit",
            &subject(task_id),
            json!({"queued": id, "text": clip(&text, 2000)}),
        )
        .map_err(|e| no(500, e))?;
        self.emit(
            task_id,
            0,
            "queue",
            json!({"queued": self.queued(task_id)?}),
        );
        self.task_view(task_id)
    }

    /// After a turn: the first waiting message is sent, when the task is free for it. A turn that failed holds the
    /// messages back, unless the person asked for one to go now, so that nothing goes on from a state no one has seen.
    /// On a workflow of the person's own the message goes as one written now would: not while the workflow acts on
    /// the item (the end of that run sends it, `flow_done`), and through the step's `comment` list where it has
    /// one. An item that waits for the person (its step asked, or the workflow stopped) keeps it in the line, shown,
    /// until the person sends it.
    pub(super) fn send_queued(self: &Arc<Self>, task_id: i64) {
        // An update from the base asked for while the turn ran goes first: the message goes to the updated files.
        self.update_waiting(task_id);
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if task["state"] != TaskState::Idle || !matches!(self.running_session(task_id), Ok(None)) {
            return;
        }
        if self.not_while_flowing(task_id).is_err() {
            return;
        }
        // Its account rests: the message waits for the reset, when `resume_tick` sends it.
        if self.resting(&self.agent_id(task_id)).is_some() && self.fallback_to(task_id).is_none() {
            return;
        }
        let Ok(Some(next)) = self.db(|c| {
            db::one(
                c,
                "SELECT * FROM queued WHERE task_id = ?1 ORDER BY now DESC, pos, id LIMIT 1",
                params![task_id],
            )
        }) else {
            return;
        };
        let last = self
            .last_author_turns()
            .ok()
            .and_then(|mut m| m.remove(&task_id));
        let last_state = last
            .as_ref()
            .and_then(|t| t["state"].as_str())
            .unwrap_or("done")
            .to_string();
        let now = next["now"].as_i64() == Some(1);
        // One that waited for the account's reset goes after it, also when the cut turn that was to go first was
        // not started again, failed or was stopped: the person was told it goes by itself.
        let after_rest = next["rest"].as_i64() == Some(1);
        if !now && !after_rest && last_state != "done" {
            return;
        }
        if !now && !actions::Flow::of(&task).waiting_for_person().is_empty() {
            return;
        }
        let id = next["id"].as_i64().unwrap_or(0);
        let mut extra = Extra::stored_in(&next);
        let text = next["text"].as_str().unwrap_or("").to_string();
        if self.takes_comment(&task).unwrap_or(false) {
            // The step's list is what happens with the message. The item is held for it before the message leaves
            // the line, so that no reader finds the message gone and nothing at work on the item.
            let Ok(claim) = self.flow_claim(task_id) else {
                return;
            };
            // What goes is the message as it is when it leaves the line, with any change the person made till then.
            let Ok(Some(taken)) = self.db(|c| take_queued(c, id)) else {
                return;
            };
            let text = taken["text"].as_str().unwrap_or("").to_string();
            let extra = Extra::stored_in(&taken);
            if let Err(e) = self.flow_comment_held(claim, &task, &text, &extra) {
                self.emit(task_id, 0, "note", json!({"text": format!("A waiting message could not be sent: {}. It is back in the box.", e.text), "error": true, "text_back": text}));
            }
            if let Ok(q) = self.queued(task_id) {
                self.emit(task_id, 0, "queue", json!({"queued": q}));
            }
            return;
        }
        // The message leaves the line as its turn begins (`begin_turn_with`), not before.
        extra.queued = Some(id);
        let started = self.author_session(task_id).and_then(|s| {
            self.begin_turn_with(s["id"].as_i64().unwrap_or(0), &text, "person", extra)
        });
        if let Err(e) = started {
            // Given back to the person, as it is now, unless another turn took it or the person dropped it meanwhile.
            if let Ok(Some(taken)) = self.db(|c| take_queued(c, id)) {
                let text = taken["text"].as_str().unwrap_or("");
                self.emit(task_id, 0, "note", json!({"text": format!("A waiting message could not be sent: {}. It is back in the box.", e.text), "error": true, "text_back": text}));
            }
        }
        if let Ok(q) = self.queued(task_id) {
            self.emit(task_id, 0, "queue", json!({"queued": q}));
        }
    }
}

/// Take a waiting message out of the line, and give its row as it was then: `None` when it is not waiting any more.
/// What is sent is what this gives, so that a change the person made until it left the line is what goes.
pub(super) fn take_queued(c: &Connection, id: i64) -> Result<Option<Value>, String> {
    db::one(
        c,
        "DELETE FROM queued WHERE id = ?1 RETURNING *",
        params![id],
    )
}

/// Put a message that [`take_queued`] took back in the line, as it was and where it was: what was to send it did not.
pub(super) fn queued_back(c: &Connection, row: &Value) -> Result<(), String> {
    db::exec(
        c,
        "INSERT INTO queued (id, task_id, text, extra, now, created_ts, pos, rest) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            row["id"].as_i64(),
            row["task_id"].as_i64(),
            row["text"].as_str().unwrap_or(""),
            row["extra"].as_str().unwrap_or(""),
            row["now"].as_i64().unwrap_or(0),
            row["created_ts"].as_i64().unwrap_or(0),
            row["pos"].as_i64().unwrap_or(0),
            row["rest"].as_i64().unwrap_or(0)
        ],
    )
    .map(|_| ())
}

/// The messages that wait in a task, oldest first, without their attachments' contents.
pub(super) fn queued_in(c: &Connection, task_id: i64) -> Result<Vec<Value>, String> {
    let rows = db::rows(
        c,
        "SELECT id, text, extra, now, created_ts FROM queued WHERE task_id = ?1 ORDER BY pos, id",
        params![task_id],
    )?;
    Ok(rows
        .into_iter()
        .map(|mut r| {
            let extra = r["extra"]
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .map(|v| Extra::from_stored(&v))
                .unwrap_or_default();
            r["attachments"] = extra.shown();
            if let Some(o) = r.as_object_mut() {
                o.remove("extra");
            }
            r
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_codes_own_count_is_against_where_it_compacts() {
        let r = json!({"totalTokens": 131000, "maxTokens": 400000, "rawMaxTokens": 400000, "percentage": 33,
            "isAutoCompactEnabled": true, "autoCompactThreshold": 367000});
        assert_eq!(
            claude_context(&r),
            Some(json!({"used": 131000, "size": 400000, "compacts": true, "compacts_at": 367000}))
        );
        let off = json!({"totalTokens": 5, "rawMaxTokens": 1000000, "isAutoCompactEnabled": false, "autoCompactThreshold": 9});
        assert_eq!(claude_context(&off).unwrap()["compacts_at"], Value::Null);
        assert_eq!(
            claude_context(&json!({"totalTokens": 5, "rawMaxTokens": 0})),
            None
        );
        assert_eq!(claude_context(&json!({})), None);
    }

    #[test]
    fn the_context_is_all_an_answer_read_and_wrote_of_the_models_window() {
        let usage = json!({"input_tokens": 10, "cache_creation_input_tokens": 200, "cache_read_input_tokens": 3000,
            "output_tokens": 40});
        assert_eq!(context_used(&usage), Some(3250));
        assert_eq!(context_used(&json!({})), None);
        let models = json!({"small": {"contextWindow": 100_000}, "big": {"contextWindow": 1_000_000},
            "used": {"contextWindow": 200_000}});
        assert_eq!(context_size(&models, "used"), json!(200_000));
        assert_eq!(context_size(&models, "unknown"), json!(1_000_000));
        assert_eq!(context_size(&json!(null), "used"), Value::Null);
    }

    #[test]
    fn a_path_is_found_by_its_name_first_then_anywhere_then_by_its_letters() {
        assert!(
            rank("src/auth/session.ts", "ses").unwrap()
                < rank("docs/sessions-old.md", "ion").unwrap()
        );
        assert!(rank("src/auth/session.ts", "auth/s").is_some());
        assert!(rank("src/auth/session.ts", "sats").is_some());
        assert!(rank("src/auth/session.ts", "zz").is_none());
        assert!(rank("README.md", "").unwrap() < rank("a/b/c.md", "").unwrap());
    }

    #[test]
    fn only_files_inside_the_work_copy_are_mentions() {
        let dir = std::env::temp_dir().join(format!("wr-mention-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "x").unwrap();
        std::fs::write(dir.join("b.md"), "x").unwrap();
        let found = mentions_in(
            "look at @src/a.rs, @b.md. and @nothing.txt @../etc/passwd @/etc/passwd @.git/config me@example", // leak-gate: allow made-up address
            &dir,
        );
        assert_eq!(found, vec!["src/a.rs".to_string(), "b.md".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn attachments_are_images_or_text_and_never_too_many() {
        let png = json!({"attachments": [{"name": "a\nb.png", "type": "image/png", "data": "iVBORw0KGgo="}, {"name": "n.txt", "text": "hi"}]});
        let e = attachments_of(&png).unwrap();
        assert_eq!(e.images[0].2, "ab.png");
        assert_eq!(e.files[0], ("n.txt".to_string(), "hi".to_string()));
        assert!(e
            .text_after("do it")
            .contains("[File attached by the person: n.txt]\nhi"));
        let shown = e.shown();
        assert!(
            !shown.to_string().contains("iVBOR"),
            "the record gets no contents"
        );
        // A picture of another kind is not given to the model as a picture: it is a file, saved for the agent.
        let svg = attachments_of(
            &json!({"attachments": [{"name": "x.svg", "type": "image/svg+xml", "data": "AAAA"}]}),
        )
        .unwrap();
        assert!(svg.images.is_empty() && svg.docs[0].name == "x.svg" && svg.docs[0].size == 3);
        assert!(attachments_of(
            &json!({"attachments": [{"name": "x.png", "type": "image/png", "data": "not base64!"}]})
        )
        .is_err());
        assert!(
            attachments_of(&json!({"attachments": [{"name": "x.bin", "text": "a\u{0}b"}]}))
                .is_err()
        );
        let many: Vec<Value> = (0..7).map(|_| json!({"name": "t", "text": "x"})).collect();
        assert!(attachments_of(&json!({ "attachments": many })).is_err());
    }

    /// A file that is neither text nor a picture (a PDF, say) is taken as its bytes, saved in the work copy under
    /// `.workroom/attachments`, in a folder git leaves out of commits, and the message names where. Its name cannot
    /// take it out of that folder, a link the agent put in the way is not followed, and the size limit holds.
    #[test]
    fn a_binary_file_is_saved_in_the_work_copy_and_named_in_the_message() {
        use base64ct::{Base64, Encoding};
        let pdf: Vec<u8> = b"%PDF-1.7\n\x00\x01\x02\xff binary %%EOF".to_vec();
        let data = Base64::encode_string(&pdf);
        let body = json!({"attachments": [
            {"name": "report.pdf", "type": "application/pdf", "data": data},
            {"name": "../../escape.pdf", "type": "application/pdf", "data": data},
            {"name": "..", "data": Base64::encode_string(b"\x00other")},
        ]});
        let mut e = attachments_of(&body).unwrap();
        assert_eq!(e.docs.len(), 3);
        assert_eq!(e.docs[0].size, pdf.len());
        assert!(
            !e.shown().to_string().contains(&data),
            "the record gets no contents"
        );

        let work = testdir::TestDir::new("wr", "saved");
        save_docs(work.path(), &mut e.docs);
        let folder = work.path().join(".workroom/attachments");
        assert_eq!(e.docs[0].at, ".workroom/attachments/report.pdf");
        assert_eq!(std::fs::read(folder.join("report.pdf")).unwrap(), pdf);
        // The name that tried to leave the folder keeps only its last part, and stays in the folder.
        assert_eq!(e.docs[1].at, ".workroom/attachments/escape.pdf");
        assert!(!work.path().join("escape.pdf").exists());
        assert!(!work.path().parent().unwrap().join("escape.pdf").exists());
        assert_eq!(e.docs[2].at, ".workroom/attachments/attachment");
        assert!(e.docs.iter().all(|d| d.data.is_empty() && d.why.is_empty()));
        assert_eq!(
            std::fs::read_to_string(folder.join(".gitignore"))
                .unwrap()
                .lines()
                .last(),
            Some("*")
        );
        let told = e.text_after("read the report");
        assert!(
            told.contains("[File attached by the person: report.pdf, saved in your working folder at .workroom/attachments/report.pdf"),
            "{told}"
        );
        assert!(e.shown()[0]["path"] == ".workroom/attachments/report.pdf");

        // Saved again with the same bytes, the file is used as it is; other bytes under the name get a name of
        // their own.
        let mut again = attachments_of(&body).unwrap();
        again.docs[1].data = Base64::encode_string(b"changed");
        save_docs(work.path(), &mut again.docs);
        assert_eq!(again.docs[0].at, ".workroom/attachments/report.pdf");
        assert_eq!(again.docs[1].at, ".workroom/attachments/escape-2.pdf");

        // Git leaves the folder out of a commit.
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .args(args)
                .current_dir(work.path())
                .output()
                .unwrap()
        };
        git(&["init", "-q"]);
        let status = String::from_utf8(git(&["status", "--porcelain"]).stdout).unwrap();
        assert!(!status.contains(".workroom"), "{status}");

        // A link the agent put where the folder goes is not followed: nothing is written where it points.
        let other = testdir::TestDir::new("wr", "saved-link");
        let outside = testdir::TestDir::new("wr", "saved-outside");
        std::os::unix::fs::symlink(outside.path(), other.path().join(".workroom")).unwrap();
        let mut linked = attachments_of(&body).unwrap();
        save_docs(other.path(), &mut linked.docs);
        assert!(linked
            .docs
            .iter()
            .all(|d| d.at.is_empty() && !d.why.is_empty()));
        assert!(std::fs::read_dir(outside.path()).unwrap().next().is_none());
        assert!(linked
            .text_after("x")
            .contains("It could not be saved in your working folder"));

        // Larger than the limit, or not base64: refused before anything is kept.
        let big = Base64::encode_string(&vec![0u8; MAX_DOC + 1]);
        assert!(attachments_of(
            &json!({"attachments": [{"name": "big.pdf", "type": "application/pdf", "data": big}]})
        )
        .is_err());
        assert!(attachments_of(&json!({"attachments": [{"name": "x.pdf", "type": "application/pdf", "data": "not base64!"}]})).is_err());
        let most = Base64::encode_string(&vec![1u8; MAX_DOC]);
        assert_eq!(
            attachments_of(&json!({"attachments": [{"name": "x.zip", "data": most}]}))
                .unwrap()
                .docs[0]
                .size,
            MAX_DOC
        );
    }

    #[test]
    fn a_saved_name_is_one_plain_name() {
        assert_eq!(saved_name("a/b/c.pdf"), "c.pdf");
        assert_eq!(saved_name("C:\\x\\y.xlsx"), "y.xlsx");
        assert_eq!(saved_name("../.."), "attachment");
        assert_eq!(saved_name(".hidden"), "hidden");
        assert_eq!(saved_name("a\u{0}b|c.pdf"), "a_b_c.pdf");
        assert_eq!(saved_name("Résumé 2026.docx"), "Résumé 2026.docx");
        assert_eq!(numbered("a.tar.gz", 2), "a.tar-2.gz");
        assert_eq!(numbered("README", 3), "README-3");
    }

    /// A model Claude Code lists twice is offered once; an account that fixes its model offers that one alone, as
    /// the default, with no price, whatever the program listed.
    /// For an agent whose model cannot be given pictures, each picture goes as a file in the work copy, named in the
    /// message as a picture it was not shown, with nothing of it left to send as a picture.
    #[test]
    fn pictures_go_as_files_for_a_model_that_reads_none() {
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
        let mut e = attachments_of(&json!({"attachments": [
            {"name": "screen.png", "type": "image/png", "data": png}, {"name": "n.txt", "text": "hi"}]}))
        .unwrap();
        assert_eq!(e.images_as_files(), ["screen.png"]);
        assert!(e.images.is_empty() && e.files.len() == 1 && e.docs.len() == 1);
        assert!(
            e.docs[0].picture && e.docs[0].kind == "image/png" && e.docs[0].size == 70,
            "{:?}",
            e.docs[0]
        );
        let work = testdir::TestDir::new("wr", "pictures");
        save_docs(work.path(), &mut e.docs);
        assert_eq!(e.docs[0].at, ".workroom/attachments/screen.png");
        assert_eq!(
            std::fs::read(work.path().join(".workroom/attachments/screen.png"))
                .unwrap()
                .len(),
            70
        );
        let told = e.text_after("what is wrong here?");
        assert!(
            told.contains("[Picture attached by the person: screen.png, saved in your working folder at .workroom/attachments/screen.png (70 bytes, image/png). Your model cannot be given pictures here"),
            "{told}"
        );
        assert!(
            told.contains("[File attached by the person: n.txt]"),
            "{told}"
        );
        // Nothing to do when there is no picture.
        assert!(e.images_as_files().is_empty());
    }

    /// A team chat's agent is given at most a message's worth of files: the newest of each kind are kept.
    #[test]
    fn at_most_a_messages_worth_of_files_is_kept_newest_first() {
        let mut e = Extra::default();
        for i in 0..5 {
            e.images
                .push(("image/png".into(), "AAAA".into(), format!("p{i}.png")));
            e.files.push((format!("f{i}.txt"), "x".into()));
        }
        e.keep_newest(MAX_ATTACHMENTS);
        let names: Vec<&str> = e
            .images
            .iter()
            .map(|(_, _, n)| n.as_str())
            .chain(e.files.iter().map(|(n, _)| n.as_str()))
            .collect();
        assert_eq!(
            names,
            ["p4.png", "f0.txt", "f1.txt", "f2.txt", "f3.txt", "f4.txt"]
        );
    }

    #[test]
    fn a_model_is_offered_once_and_a_fixed_model_alone() {
        let model = |value: &str, name: &str| json!({"value": value, "displayName": name, "description": format!("{name} · $4/$20")});
        let mut offer = claude_offer(&json!({"models": [
            model("default", "Default (currently Opus 5.5)"), model("qwen", "qwen"), model("qwen", "qwen"), model("fable", "Fable"),
        ]}));
        let values: Vec<&str> = offer["models"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["value"].as_str().unwrap())
            .collect();
        assert_eq!(values, ["default", "qwen", "fable"]);
        let entry = AgentEntry {
            id: "claude".into(),
            kind: agent::kinds::AgentKind::Claude,
            args: vec![],
            program: "/usr/local/bin/claude".into(),
            program_named: "/usr/local/bin/claude".into(),
            login_file: None,
            egress: vec![("api.anthropic.com".into(), 443)],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: Default::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
        };
        let mut login = offer.clone();
        pin_models(&mut login, &entry);
        assert_eq!(login, offer, "a login leaves the program's list as it is");
        let local = entry.with_server(
            agent::server::ModelServer::parse("http://127.0.0.1:8010", "qwen").unwrap(),
        );
        assert_eq!(fixed_model(&local).as_deref(), Some("qwen"));
        pin_models(&mut offer, &local);
        assert_eq!(
            offer["models"],
            json!([{"value": "default", "name": "qwen",
                "description": "The one model of your own server at http://127.0.0.1:8010: free, nothing is billed"}])
        );
        let mut context = json!({"context": {"used": 1}});
        pin_models(&mut context, &local);
        assert_eq!(
            context,
            json!({"context": {"used": 1}}),
            "a report that says nothing of models is left alone"
        );
    }

    /// A model server that said its model reads no pictures makes its account's offer say so, so the page and the
    /// turn give it pictures as files; a server that said nothing, or yes, leaves the program's word.
    #[test]
    fn a_server_without_vision_takes_no_pictures() {
        let blind = agent::server::ModelServer::parse("http://127.0.0.1:1", "blind-model").unwrap();
        let sees = agent::server::ModelServer::parse("http://127.0.0.1:1", "seeing-model").unwrap();
        let now = std::time::Instant::now();
        lock(&VISION).insert(vision_key(&blind), (now, Some(false)));
        lock(&VISION).insert(vision_key(&sees), (now, Some(true)));
        let offer = || json!({"protocol": "claude", "models": [], "images": true});
        let entry = |s: agent::server::ModelServer| {
            AgentEntry {
                id: "local".into(),
                kind: agent::kinds::AgentKind::Claude,
                args: vec![],
                program: "/usr/local/bin/claude".into(),
                program_named: "/usr/local/bin/claude".into(),
                login_file: None,
                egress: vec![],
                extra_ro: vec![],
                tools: vec![],
                user_home: None,
                rules: Default::default(),
                kept: vec![],
                server: None,
                mcp: vec![],
                hermes: None,
            }
            .with_server(s)
        };
        let mut a = offer();
        pin_models(&mut a, &entry(blind.clone()));
        assert_eq!(a["images"], json!(false));
        let mut b = offer();
        pin_models(&mut b, &entry(sees));
        assert_eq!(b["images"], json!(true));
        // Asked long ago: not known any more, and the program's word stands.
        lock(&VISION).insert(
            vision_key(&blind),
            (now - VISION_KEPT - Duration::from_secs(1), Some(false)),
        );
        assert_eq!(known_vision(&blind), None);
        let mut c = offer();
        pin_models(&mut c, &entry(blind));
        assert_eq!(c["images"], json!(true));
    }

    #[test]
    fn acp_offers_are_read_from_config_options_or_the_older_lists() {
        let config = json!({"configOptions": [
            {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "fast",
             "options": [{"group": "g", "name": "G", "options": [{"value": "fast", "name": "Fast"}, {"value": "smart", "name": "Smart"}]}]},
            {"id": "think", "name": "Thinking", "category": "thought_level", "type": "select", "currentValue": "low",
             "options": [{"value": "low", "name": "Low"}, {"value": "high", "name": "High"}]},
            {"id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": "default",
             "options": [{"value": "default", "name": "Ask"}, {"value": "plan", "name": "Plan"}, {"value": "yolo", "name": "Never ask"}]}]});
        let o = acp_offer(&config);
        assert_eq!(o["models"][1]["value"], "smart");
        assert_eq!(o["effort_now"], "low");
        let asks = acp_choices(&o, "smart", "high", "plan");
        assert_eq!(asks.len(), 3);
        assert_eq!(asks[0].1, json!({"configId": "model", "value": "smart"}));
        assert_eq!(asks[2].1, json!({"configId": "mode", "value": "plan"}));
        // What the agent did not offer is not asked for, and no mode but plan and its default is ever chosen.
        assert!(acp_choices(&o, "other", "", "ask").is_empty());
        assert!(acp_choices(&o, "", "", "accept-edits").is_empty());
        // A conversation left in a mode that does not ask (the agent's own choice in an earlier turn) is put back.
        let mut left = o.clone();
        left["mode_now"] = json!("yolo");
        assert_eq!(
            acp_choices(&left, "", "", "ask"),
            vec![(
                "session/set_config_option".to_string(),
                json!({"configId": "mode", "value": "default"})
            )]
        );
        let older = json!({"models": {"currentModelId": "a", "availableModels": [{"modelId": "a", "name": "A"}, {"modelId": "b", "name": "B"}]},
            "modes": {"currentModeId": "default", "availableModes": [{"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]}});
        let o = acp_offer(&older);
        let asks = acp_choices(&o, "b", "", "plan");
        assert_eq!(asks[0].0, "session/set_model");
        assert_eq!(
            asks[1],
            ("session/set_mode".to_string(), json!({"modeId": "plan"}))
        );
    }
}
