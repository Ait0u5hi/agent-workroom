//! Ways to find or make the folder of a new project, besides typing its path: the folders in a folder, the git
//! repositories under one, a clone of a repository from its address, and a new empty folder. Each ends with a folder
//! that the first-project checks then look at, as a typed path does; only adding it makes it a project. Listing and
//! scanning read names and change nothing. A clone and a new folder are written to the record.

use super::*;

/// How many folders a listing shows.
const MAX_LISTED: usize = 2000;
/// How far down a scan looks by default, and at most.
const SCAN_DEPTH: usize = 4;
const SCAN_DEPTH_MAX: usize = 6;
/// How long a clone may take.
const CLONE_TIME: Duration = Duration::from_secs(600);

/// The person's home folder, by its real path.
fn user_home() -> Option<PathBuf> {
    crate::paths::user_home().and_then(|h| std::fs::canonicalize(h).ok())
}

/// An absolute folder a request names under `key`, by its real path; the home folder when it names none.
fn folder_of(body: &Value, key: &str) -> R<PathBuf> {
    let given = body[key].as_str().unwrap_or("").trim();
    if given.is_empty() {
        return user_home()
            .ok_or_else(|| no(400, "there is no home folder to start from: give a folder"));
    }
    real_folder(given)
}

/// A folder a person typed, by its real path: an absolute path, or one from the home folder (`~`, `~/NAME`).
pub(super) fn real_folder(given: &str) -> R<PathBuf> {
    let given = given.trim();
    let path = if let Some(rest) = given.strip_prefix("~/").or((given == "~").then_some("")) {
        user_home()
            .ok_or_else(|| no(400, "there is no home folder for ~"))?
            .join(rest)
    } else if given.starts_with('/') {
        PathBuf::from(given)
    } else {
        return Err(no(
            400,
            "give the folder as an absolute path, or from your home folder with ~/",
        ));
    };
    let real = std::fs::canonicalize(&path).map_err(|_| {
        no(
            400,
            format!("{} is not a folder on this machine", path.display()),
        )
    })?;
    if !real.is_dir() {
        return Err(no(400, format!("{} is not a folder", path.display())));
    }
    Ok(real)
}

/// A name for a new folder: one part of a path, no hidden name, nothing a shell or a person would misread.
fn folder_name(name: &str) -> R<String> {
    let name = name.trim();
    let fine = !name.is_empty()
        && name.len() <= 100
        && !name.starts_with(['.', '-'])
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " ._-+@".contains(c));
    if fine {
        Ok(name.to_string())
    } else {
        Err(no(
            400,
            "a folder name is letters, digits, spaces, dots, dashes and underscores, and does not start with a dot or a dash",
        ))
    }
}

impl Engine {
    fn project_paths(&self) -> R<HashSet<String>> {
        let rows = self.db(|c| db::rows(c, "SELECT path FROM projects", []))?;
        Ok(rows
            .iter()
            .filter_map(|r| r["path"].as_str().map(str::to_string))
            .collect())
    }

    /// Whether Workroom would start tracking `dir` with git, and why not: never the whole file system, the home
    /// folder, or a folder that holds Workroom's own data or is inside it.
    pub(crate) fn may_track(&self, dir: &Path) -> Result<(), String> {
        if dir == Path::new("/") {
            return Err("it is the top of the file system".into());
        }
        if user_home().as_deref() == Some(dir) {
            return Err("it is your home folder; pick a folder inside it".into());
        }
        let data = std::fs::canonicalize(&self.home).unwrap_or_else(|_| self.home.clone());
        if data.starts_with(dir) || dir.starts_with(&data) {
            return Err("Workroom's own data is there".into());
        }
        // Its first commit would take an account's sign-in with the rest.
        self.login_in(dir)?;
        worktree::can_start_tracking(dir)
    }

    /// The folders in one folder, for picking a project's folder by clicking through. The home folder when no folder
    /// is named. Says which are git repositories and which are projects already.
    pub fn list_folders(&self, body: &Value) -> R<Value> {
        let dir = folder_of(body, "path")?;
        let hidden = body["hidden"].as_bool().unwrap_or(false);
        let l = crate::folders::list(&dir, hidden, MAX_LISTED).map_err(|e| no(400, e))?;
        let projects = self.project_paths()?;
        let home = user_home();
        Ok(json!({
            "path": dir.to_string_lossy(),
            "parent": dir.parent().map(|p| p.to_string_lossy().into_owned()),
            "home": home.as_ref().map(|h| h.to_string_lossy().into_owned()),
            "git": dir.join(".git").is_dir(),
            "project": projects.contains(dir.to_string_lossy().as_ref()),
            "entries": l.entries.iter().map(|e| {
                let p = e.path.to_string_lossy().into_owned();
                json!({"name": e.name, "path": p, "git": e.git, "project": projects.contains(&p)})
            }).collect::<Vec<_>>(),
            "hidden": l.hidden,
            "cut": l.cut,
        }))
    }

    /// The git repositories under a folder (the home folder when none is named), newest activity first, for picking
    /// one without knowing its path.
    pub fn scan_projects(&self, body: &Value) -> R<Value> {
        let root = folder_of(body, "root")?;
        let depth = body["depth"]
            .as_u64()
            .map_or(SCAN_DEPTH, |d| d as usize)
            .clamp(1, SCAN_DEPTH_MAX);
        let budget = crate::folders::Budget {
            depth,
            folders: 40_000,
            found: 500,
            time: Duration::from_secs(5),
        };
        let started = std::time::Instant::now();
        let s = crate::folders::scan(&root, &budget);
        let projects = self.project_paths()?;
        Ok(json!({
            "root": root.to_string_lossy(),
            "depth": depth,
            "looked": s.looked,
            "cut": s.cut,
            "ms": started.elapsed().as_millis() as u64,
            "found": s.found.iter().map(|f| {
                let p = f.path.to_string_lossy().into_owned();
                json!({"name": f.name, "path": p, "branch": f.branch, "last": f.last, "origin": f.origin,
                       "project": projects.contains(&p)})
            }).collect::<Vec<_>>(),
        }))
    }

    /// Clone a repository from its address into a new folder in `into` (the home folder when none is named), with the
    /// person's own git sign-in. The clone is not a project yet: the page checks it next, as any folder.
    pub fn clone_project(&self, body: &Value) -> R<Value> {
        let url = body["url"].as_str().unwrap_or("").trim().to_string();
        worktree::clone_url_ok(&url).map_err(|e| no(400, e))?;
        let parent = folder_of(body, "into")?;
        let name = match body["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(n) => folder_name(n)?,
            None => worktree::clone_name(&url).ok_or_else(|| {
                no(
                    400,
                    "give the new folder a name: none comes from that address",
                )
            })?,
        };
        let dest = parent.join(&name);
        if dest.exists() {
            return Err(no(
                409,
                format!(
                    "{} is there already: give another name, or check that folder instead",
                    dest.display()
                ),
            ));
        }
        let shown = worktree::shown_url(&url);
        let repo = worktree::clone(&url, &dest, CLONE_TIME).map_err(|e| no(400, e))?;
        let path = dest.to_string_lossy().into_owned();
        self.rec(
            "person",
            "project.clone",
            "page",
            json!({"url": shown, "path": path, "branch": repo.branch, "head": repo.head}),
        )
        .map_err(|e| no(500, e))?;
        Ok(json!({"path": path, "branch": repo.branch}))
    }

    /// Make a new empty folder in `parent`, tracked with git from the start, for work that has no folder yet. It is
    /// not a project yet: the page checks it next, as any folder.
    pub fn new_folder(&self, body: &Value) -> R<Value> {
        let parent = folder_of(body, "parent")?;
        let name = folder_name(body["name"].as_str().unwrap_or(""))?;
        let dest = parent.join(&name);
        if dest.exists() {
            return Err(no(409, format!("{} is there already", dest.display())));
        }
        self.may_hold_new(&parent).map_err(|e| {
            no(
                400,
                format!("Workroom does not make a project folder there: {e}"),
            )
        })?;
        std::fs::create_dir(&dest).map_err(|e| no(400, format!("{}: {e}", dest.display())))?;
        let repo = match worktree::start_tracking(&dest, "Start the folder") {
            Ok(r) => r,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dest);
                return Err(no(500, e));
            }
        };
        let path = dest.to_string_lossy().into_owned();
        self.rec(
            "person",
            "project.new_folder",
            "page",
            json!({"path": path, "branch": repo.branch, "head": repo.head}),
        )
        .map_err(|e| no(500, e))?;
        Ok(json!({"path": path, "branch": repo.branch}))
    }

    /// A new folder goes neither into Workroom's own data nor into another repository (it would be a repository
    /// inside a repository).
    fn may_hold_new(&self, parent: &Path) -> Result<(), String> {
        let data = std::fs::canonicalize(&self.home).unwrap_or_else(|_| self.home.clone());
        if parent.starts_with(&data) {
            return Err("it is inside Workroom's own data".into());
        }
        match worktree::can_start_tracking(parent) {
            Ok(()) => Ok(()),
            Err(_) => Err(format!(
                "{} is in a git repository, and a project folder inside it would be a repository inside a repository",
                parent.display()
            )),
        }
    }
}
