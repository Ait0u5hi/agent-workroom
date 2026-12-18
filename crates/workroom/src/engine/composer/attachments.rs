//! Attached files and images: validating what the page sends and saving non-text, non-image files in the agent's
//! work copy without following links.

use super::*;

const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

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
pub(super) fn doc_size(data: &str) -> Option<usize> {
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
fn saved_name(name: &str) -> String {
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
fn save_docs(work: &Path, docs: &mut [Doc]) {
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
pub(in crate::engine) fn attachments_of(body: &Value) -> R<Extra> {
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
        let kind = a["type"].as_str().unwrap_or("").trim().to_ascii_lowercase();
        let data = a["data"].as_str().unwrap_or("");
        if !IMAGE_TYPES.contains(&kind.as_str()) {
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
        extra.images.push((kind, data.to_string(), name));
    }
    Ok(extra)
}

impl Engine {
    /// Save a message's attached files in the work copy of the session's sandbox (`live`), where its agent opens
    /// them. One that could not be saved is said on the task and in the record, and the message tells the agent so.
    pub(in crate::engine) fn save_attached(
        &self,
        task_id: i64,
        sid: i64,
        live: &Live,
        extra: &mut Extra,
    ) {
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
    pub(in crate::engine) fn takes_images(&self, task_id: i64) -> bool {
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
    pub(in crate::engine) fn pictures_as_files(&self, task_id: i64, sid: i64, extra: &mut Extra) {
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
}

#[cfg(test)]
mod tests {
    use super::*;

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

        // Image media types are matched case-insensitively.
        let upper = attachments_of(
            &json!({"attachments": [{"name": "shot.PNG", "type": " image/PNG ", "data": "AA=="}]}),
        )
        .unwrap();
        assert_eq!(upper.images.len(), 1);
        assert_eq!(upper.images[0].0, "image/png");
        assert!(upper.docs.is_empty());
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
}
