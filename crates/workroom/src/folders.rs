//! Finding a folder to make a project: the folders in one folder, the git repositories under one, and what a folder git
//! does not track holds. All of it reads names and sizes and changes nothing. A listing follows a link to a folder, as
//! opening it would, so a linked folder can be browsed to; a scan and a count of contents never follow a link.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// A folder in a listing.
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    /// It is the top folder of a git repository.
    pub git: bool,
}

/// The folders in one folder, sorted by name, hidden ones (a name starting with a dot) left out unless asked for.
pub struct Listing {
    pub entries: Vec<Entry>,
    pub hidden: usize,
    /// More folders were there than `max`.
    pub cut: bool,
}

fn is_repo(dir: &Path) -> bool {
    dir.join(".git").is_dir()
}

/// `dir` holds a `.git` folder of its own, not a link to one elsewhere: what a scan counts as a repository, so it
/// never reads the files of a folder outside what it walks.
fn is_plain_repo(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir.join(".git")).is_ok_and(|m| m.is_dir())
}

pub fn list(dir: &Path, hidden: bool, max: usize) -> Result<Listing, String> {
    let read =
        std::fs::read_dir(dir).map_err(|e| format!("{} cannot be read: {e}", dir.display()))?;
    let mut entries = Vec::new();
    let mut skipped = 0;
    for e in read.filter_map(|e| e.ok()) {
        // A link to a folder is followed when it is opened, so it is listed as what it leads to.
        let path = e.path();
        if !path.is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') && !hidden {
            skipped += 1;
            continue;
        }
        entries.push(Entry {
            git: is_repo(&path),
            name,
            path,
        });
    }
    entries.sort_by_key(|e| e.name.to_lowercase());
    let cut = entries.len() > max;
    entries.truncate(max);
    Ok(Listing {
        entries,
        hidden: skipped,
        cut,
    })
}

/// Folders a scan does not go into: what tools download or build, with no repository of a person's own in it.
const SKIP: [&str; 8] = [
    "node_modules",
    "target",
    "vendor",
    "venv",
    "__pycache__",
    "site-packages",
    "snap",
    "Library",
];

/// A git repository a scan found.
pub struct Found {
    pub path: PathBuf,
    pub name: String,
    /// The branch checked out, or None when none is (a detached HEAD).
    pub branch: Option<String>,
    /// When something last happened in it (a commit, a checkout, a fetch), in seconds since 1970.
    pub last: i64,
    /// Where its `origin` remote points, with any user name or token taken out.
    pub origin: Option<String>,
}

/// How far a scan may go.
pub struct Budget {
    pub depth: usize,
    pub folders: usize,
    pub found: usize,
    pub time: Duration,
}

pub struct Scan {
    pub found: Vec<Found>,
    pub looked: usize,
    /// It stopped at a limit of its budget before it had looked everywhere.
    pub cut: bool,
}

/// The git repositories under `root`, at most `budget.depth` folders down, newest activity first. It does not go into
/// hidden folders, the folders in [`SKIP`], links, or a repository it found (so not into submodules either).
pub fn scan(root: &Path, budget: &Budget) -> Scan {
    let started = Instant::now();
    let mut found = Vec::new();
    let mut looked = 0;
    let mut cut = false;
    let mut queue = std::collections::VecDeque::from([(root.to_path_buf(), 0usize)]);
    while let Some((dir, depth)) = queue.pop_front() {
        if looked >= budget.folders
            || found.len() >= budget.found
            || started.elapsed() > budget.time
        {
            cut = true;
            break;
        }
        looked += 1;
        if is_plain_repo(&dir) {
            found.push(found_at(&dir));
            continue;
        }
        if depth >= budget.depth {
            continue;
        }
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut kids: Vec<PathBuf> = read
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter(|e| {
                let n = e.file_name();
                let n = n.to_string_lossy();
                !n.starts_with('.') && !SKIP.contains(&n.as_ref())
            })
            .map(|e| e.path())
            .collect();
        kids.sort();
        queue.extend(kids.into_iter().map(|k| (k, depth + 1)));
    }
    found.sort_by(|a, b| b.last.cmp(&a.last).then_with(|| a.path.cmp(&b.path)));
    Scan { found, looked, cut }
}

fn mtime(p: &Path) -> i64 {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

/// What a repository's own files say, read without running git: a found folder may hold any settings.
fn found_at(dir: &Path) -> Found {
    let git = dir.join(".git");
    let head = std::fs::read_to_string(git.join("HEAD")).unwrap_or_default();
    let branch = head
        .trim()
        .strip_prefix("ref: refs/heads/")
        .map(str::to_string);
    let last = ["HEAD", "index", "FETCH_HEAD", "ORIG_HEAD", "logs/HEAD"]
        .iter()
        .map(|f| mtime(&git.join(f)))
        .max()
        .unwrap_or(0);
    let config = std::fs::read_to_string(git.join("config")).unwrap_or_default();
    Found {
        name: dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        path: dir.to_path_buf(),
        branch,
        last,
        origin: origin_of(&config),
    }
}

/// The `url` of `[remote "origin"]` in a git config file, shown without a user name or token.
fn origin_of(config: &str) -> Option<String> {
    let mut inside = false;
    for line in config.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line.replace(' ', "") == "[remote\"origin\"]";
            continue;
        }
        if inside {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "url" {
                    return Some(worktree::shown_url(v.trim()));
                }
            }
        }
    }
    None
}

/// What a folder git does not track holds, as a first commit would take it: the files and their size, leaving out
/// build output, and files whose names say they hold a secret.
pub struct Contents {
    pub files: u64,
    pub bytes: u64,
    pub secrets: Vec<String>,
    /// Files of [`BIG_FILE`] or more, with their sizes: the first 8 found.
    pub large: Vec<(String, u64)>,
    pub cut: bool,
}

/// A file this large (a video, a disk image, a big photo set's archive) is worth naming before git keeps it: each
/// task's copy holds it, and git keeps every version of it for good.
pub const BIG_FILE: u64 = 50 << 20;

/// Names that usually hold a password, a key or a token. Their examples (`.env.example`) do not count.
fn secret_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let example = [".example", ".sample", ".template", ".dist"]
        .iter()
        .any(|e| lower.ends_with(e));
    (lower == ".env" || lower.starts_with(".env.")) && !example
        || [".pem", ".key", ".p12", ".pfx", ".kdbx"]
            .iter()
            .any(|e| lower.ends_with(e))
        || ["id_rsa", "id_ed25519", "id_ecdsa", "id_dsa"].contains(&lower.as_str())
        || [
            ".netrc",
            ".npmrc",
            ".pypirc",
            "credentials",
            "credentials.json",
        ]
        .contains(&lower.as_str())
}

pub fn contents(dir: &Path, max_entries: usize, time: Duration) -> Contents {
    let started = Instant::now();
    let mut out = Contents {
        files: 0,
        bytes: 0,
        secrets: Vec::new(), // leak-gate: allow empty list, no secret
        large: Vec::new(),
        cut: false,
    };
    let rust = dir.join("Cargo.toml").is_file();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    let mut seen = 0;
    while let Some((at, rel)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&at) else {
            continue;
        };
        for e in read.filter_map(|e| e.ok()) {
            seen += 1;
            if seen > max_entries || started.elapsed() > time {
                out.cut = true;
                return out;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let path_rel = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let Ok(kind) = e.file_type() else { continue };
            // What the system and office programs leave beside the files: a first commit leaves it out.
            if worktree::is_clutter(&name, kind.is_dir()) {
                continue;
            }
            if kind.is_dir() {
                let build = worktree::BUILD_OUTPUT.contains(&name.as_str())
                    && (name != "target" || (rust && rel.is_empty()));
                if name != ".git" && !build {
                    stack.push((e.path(), path_rel));
                }
            } else {
                out.files += 1;
                let len = e.metadata().map_or(0, |m| m.len());
                out.bytes += len;
                if len >= BIG_FILE && out.large.len() < 8 {
                    out.large.push((path_rel.clone(), len));
                }
                if secret_name(&name) && out.secrets.len() < 8 {
                    out.secrets.push(path_rel);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> testdir::TestDir {
        testdir::TestDir::new("workroom-folders", name)
    }
    fn repo_at(dir: &Path, origin: Option<&str>) {
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/trunk\n").unwrap();
        if let Some(o) = origin {
            std::fs::write(
                dir.join(".git/config"),
                format!("[core]\n\tbare = false\n[remote \"origin\"]\n\turl = {o}\n"),
            )
            .unwrap();
        }
    }

    #[test]
    fn a_scan_finds_repositories_but_not_in_hidden_or_tool_folders_or_inside_one() {
        let t = temp("scan");
        repo_at(
            &t.join("code/app"),
            Some("https://me:tok@example.com/me/app.git"),
        );
        repo_at(&t.join("code/app/vendor-lib"), None);
        repo_at(&t.join("writing/book"), None);
        repo_at(&t.join(".cache/thing"), None);
        repo_at(&t.join("web/node_modules/pkg"), None);
        repo_at(&t.join("a/b/c/d/e/deep"), None);
        let budget = Budget {
            depth: 4,
            folders: 1000,
            found: 100,
            time: Duration::from_secs(5),
        };
        let s = scan(t.path(), &budget);
        let mut names: Vec<&str> = s.found.iter().map(|f| f.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["app", "book"]);
        let app = s.found.iter().find(|f| f.name == "app").unwrap();
        assert_eq!(app.branch.as_deref(), Some("trunk"));
        assert_eq!(
            app.origin.as_deref(),
            Some("https://example.com/me/app.git")
        );
        assert!(!s.cut);
        // A budget too small says it stopped early.
        let small = Budget {
            folders: 2,
            ..budget
        };
        assert!(scan(t.path(), &small).cut);
    }

    #[test]
    fn a_scan_follows_no_link_and_a_listing_shows_a_linked_folder() {
        let t = temp("links");
        repo_at(&t.join("elsewhere/app"), None);
        let walked = t.join("walked");
        std::fs::create_dir_all(walked.join("posing")).unwrap();
        std::os::unix::fs::symlink(t.join("elsewhere/app/.git"), walked.join("posing/.git"))
            .unwrap();
        std::os::unix::fs::symlink(t.join("elsewhere/app"), walked.join("linked")).unwrap();
        let budget = Budget {
            depth: 4,
            folders: 100,
            found: 100,
            time: Duration::from_secs(5),
        };
        let s = scan(&walked, &budget);
        let names: Vec<&str> = s.found.iter().map(|f| f.name.as_str()).collect();
        assert!(names.is_empty(), "{names:?}");
        let l = list(&walked, false, 100).unwrap();
        let listed: Vec<(&str, bool)> =
            l.entries.iter().map(|e| (e.name.as_str(), e.git)).collect();
        assert_eq!(listed, [("linked", true), ("posing", true)]);
    }

    #[test]
    fn a_listing_has_folders_only_marks_repositories_and_counts_hidden_ones() {
        let t = temp("list");
        repo_at(&t.join("Repo"), None);
        std::fs::create_dir(t.join("apple")).unwrap();
        std::fs::create_dir(t.join(".secret")).unwrap();
        std::fs::write(t.join("file.txt"), "x").unwrap();
        let l = list(t.path(), false, 100).unwrap();
        let names: Vec<(&str, bool)> = l.entries.iter().map(|e| (e.name.as_str(), e.git)).collect();
        assert_eq!(names, [("apple", false), ("Repo", true)]);
        assert_eq!(l.hidden, 1);
        assert_eq!(list(t.path(), true, 100).unwrap().entries.len(), 3);
        assert!(list(t.path(), false, 1).unwrap().cut);
        assert!(list(&t.join("nope"), false, 10).is_err());
    }

    #[test]
    fn contents_count_files_leave_out_build_output_and_name_secrets() {
        let t = temp("contents");
        std::fs::create_dir_all(t.join("node_modules/x")).unwrap();
        std::fs::create_dir_all(t.join("docs")).unwrap();
        std::fs::write(t.join("node_modules/x/big.js"), vec![b'x'; 5000]).unwrap();
        std::fs::write(t.join("docs/a.md"), "abc").unwrap();
        std::fs::write(t.join(".env"), "TOKEN=1").unwrap();
        std::fs::write(t.join(".env.example"), "TOKEN=").unwrap(); // leak-gate: allow empty test value, no secret
        std::fs::write(t.join("docs/server.pem"), "k").unwrap();
        let c = contents(t.path(), 10_000, Duration::from_secs(5));
        assert_eq!(c.files, 4);
        assert_eq!(c.bytes, 3 + 7 + 6 + 1);
        let mut s = c.secrets.clone();
        s.sort();
        assert_eq!(s, [".env", "docs/server.pem"]);
        assert!(!c.cut);
    }
}
