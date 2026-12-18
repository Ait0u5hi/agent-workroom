//! Tools and downloaded packages found on this machine that agents and checks could be shown, read-only: a check runs
//! with no network, and an agent's commands have none either, so a build that downloads what it needs cannot run there
//! unless the packages are shown to it. `workroom doctor` and the checks of a folder before it is a project name what
//! is here and not shown yet, with the exact setting that shows it.
//!
//! What this offers is only ever read-only: a tool folder (`agent.tools`) or a read-only bind (`agent.extra_ro`) into
//! the sandbox's home folder. Each offer is judged by the same rules as the setting itself before it is made (a
//! caller passes them in), so a place those rules refuse is never offered. Nothing here changes a setting: the person
//! runs the command.
//!
//! It looks in the usual places only: a Rust toolchain of rustup and cargo's packages, a Node.js found on Workroom's
//! PATH and npm's package cache, and a Chromium-family browser with Playwright's browsers. A tool installed elsewhere
//! is the person's to name.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::checks::{check, Check, Status};

/// The sandbox's home folder, where a read-only bind of a tool's packages is put.
pub const SANDBOX_HOME: &str = fence::bwrap::SANDBOX_HOME;

/// Tools that look for their folder in `HOME` unless a variable of their own names it, and that folder's name there.
/// Java's tools (Gradle, Maven) go by the sandbox's user entry, whose home folder is the sandbox's, so they need none.
pub const TOOL_HOMES: [(&str, &str); 4] = [
    ("CARGO_HOME", ".cargo"),
    ("RUSTUP_HOME", ".rustup"),
    ("npm_config_cache", ".npm"),
    ("PLAYWRIGHT_BROWSERS_PATH", ".cache/ms-playwright"),
];

/// The variables that send a tool to its folder in the sandbox's home folder, for an agent whose `HOME` is its own
/// folder: one for each tool a read-only bind (`agent.extra_ro`) is put in, and none for the others, so a tool is not
/// sent to an empty place. Claude Code's `HOME` is that folder already. The bind cannot go in the agent's own folder
/// instead: the sandbox lets that one be written, and the fence refuses a bind inside it.
pub fn tool_homes(binds: &[(String, String)]) -> Vec<(&'static str, String)> {
    TOOL_HOMES
        .iter()
        .filter_map(|(name, dir)| {
            let home = Path::new(SANDBOX_HOME).join(dir);
            binds
                .iter()
                .any(|(_, to)| Path::new(to).starts_with(&home))
                .then(|| (*name, home.to_string_lossy().into_owned()))
        })
        .collect()
}

/// Where something found would be shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// A tool folder (`agent.tools`): its programs go on the sandbox's PATH.
    Tool(PathBuf),
    /// A read-only bind (`agent.extra_ro`), from this machine's folder to a place in the sandbox's home folder.
    Bind(PathBuf, String),
}

/// One thing found on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// In words: "a Rust toolchain (stable-x86_64-unknown-linux-gnu)".
    pub what: String,
    pub place: Place,
    /// The kind of project it is for, as the first-project checks name kinds ("Rust", "Node.js").
    pub kind: &'static str,
}

/// What the look found: things that can be shown, and notes on things that cannot (a browser that is a snap).
#[derive(Debug, Default)]
pub struct Look {
    pub found: Vec<Found>,
    pub notes: Vec<(&'static str, String)>,
}

/// The places looked in: the home folder and the environment this program runs with. A test names stand-ins.
pub struct Machine<'a> {
    pub home: &'a Path,
    pub var: &'a dyn Fn(&str) -> Option<String>,
}

impl Machine<'_> {
    /// A tool's folder: its variable when set to an absolute path, else its usual place in the home folder.
    fn tool_dir(&self, var: &str, usual: &str) -> PathBuf {
        (self.var)(var)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| self.home.join(usual))
    }

    /// The first program of one of `names` on PATH, by where it leads.
    fn on_path(&self, names: &[&str]) -> Option<(PathBuf, PathBuf)> {
        let path = (self.var)("PATH")?;
        for dir in std::env::split_paths(OsStr::new(&path)) {
            for name in names {
                let at = dir.join(name);
                if at.is_file() {
                    if let Ok(real) = std::fs::canonicalize(&at) {
                        return Some((at, real));
                    }
                }
            }
        }
        None
    }
}

/// Is this place shown to agents already, because the sandbox shows the system's `/usr` (but `/usr/local/bin`)?
fn system_shows(real: &Path) -> bool {
    real.starts_with("/usr") && !real.starts_with("/usr/local") || real.starts_with("/bin")
}

/// A program that is a snap, or a script that starts one: snaps do not start inside the sandbox.
fn is_snap(at: &Path, real: &Path) -> bool {
    use std::io::Read;
    if real.starts_with("/snap") || at.starts_with("/snap") {
        return true;
    }
    let mut head = Vec::new();
    std::fs::File::open(real)
        .and_then(|f| f.take(4096).read_to_end(&mut head))
        .is_ok()
        && head.starts_with(b"#!")
        && head.windows(6).any(|w| w == b"/snap/")
}

/// The folder a tool's program is in, or the installation around it when that folder is its `bin` (so links inside
/// the installation, such as npm's, still lead somewhere in the sandbox).
fn install_of(real: &Path) -> Option<PathBuf> {
    let dir = real.parent()?;
    Some(if dir.file_name() == Some(OsStr::new("bin")) {
        dir.parent()?.to_path_buf()
    } else {
        dir.to_path_buf()
    })
}

/// A Node.js that is no snap, as a tool folder to show, unless the sandbox shows it already.
fn node_found(at: &Path, real: &Path) -> Option<Found> {
    if system_shows(real) {
        return None;
    }
    Some(Found {
        what: format!("Node.js ({})", at.display()),
        place: Place::Tool(install_of(real)?),
        kind: "Node.js",
    })
}

/// Look for the usual tools and package caches.
pub fn look(m: &Machine) -> Look {
    let mut out = Look::default();
    let bind = |src: PathBuf, rel: &str| Place::Bind(src, format!("{SANDBOX_HOME}/{rel}"));
    // Rust: the default toolchain of rustup, and cargo's downloaded packages.
    let rustup = m.tool_dir("RUSTUP_HOME", ".rustup");
    let default = std::fs::read_to_string(rustup.join("settings.toml"))
        .ok()
        .and_then(|t| {
            t.lines()
                .find_map(|l| l.trim().strip_prefix("default_toolchain"))
                .and_then(|r| r.trim().strip_prefix('='))
                .map(|v| v.trim().trim_matches('"').to_string())
        })
        .filter(|n| !n.is_empty() && !n.contains('/'));
    if let Some(name) = default {
        let dir = rustup.join("toolchains").join(&name);
        if dir.join("bin/cargo").is_file() {
            out.found.push(Found {
                what: format!("a Rust toolchain ({name})"),
                place: Place::Tool(dir),
                kind: "Rust",
            });
        }
    }
    let cargo = m.tool_dir("CARGO_HOME", ".cargo");
    for (sub, what) in [
        ("registry", "cargo's downloaded packages"),
        ("git", "cargo's packages from git"),
    ] {
        if cargo.join(sub).is_dir() {
            out.found.push(Found {
                what: what.into(),
                place: bind(cargo.join(sub), &format!(".cargo/{sub}")),
                kind: "Rust",
            });
        }
    }
    // Node.js on this program's PATH, unless the sandbox shows it already, and npm's package cache.
    if let Some((at, real)) = m.on_path(&["node"]) {
        if is_snap(&at, &real) {
            out.notes.push(("Node.js", format!("{} is a snap, which does not start inside the sandbox; a Node.js installed another way (nvm, a release archive) does", at.display())));
        } else if let Some(f) = node_found(&at, &real) {
            out.found.push(f);
        }
    }
    let npm = (m.var)("npm_config_cache")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| m.home.join(".npm"));
    if npm.join("_cacache").is_dir() {
        out.found.push(Found {
            what: "npm's package cache".into(),
            place: bind(npm.join("_cacache"), ".npm/_cacache"),
            kind: "Node.js",
        });
    }
    // A browser for a page's tests: Playwright's own, and one on PATH that is no snap.
    let playwright = m.tool_dir("PLAYWRIGHT_BROWSERS_PATH", ".cache/ms-playwright");
    if playwright.is_dir() {
        out.found.push(Found {
            what: "Playwright's browsers".into(),
            place: bind(playwright, ".cache/ms-playwright"),
            kind: "Node.js",
        });
    }
    if let Some((at, real)) = m.on_path(&[
        "chromium",
        "chromium-browser",
        "google-chrome",
        "google-chrome-stable",
    ]) {
        if is_snap(&at, &real) {
            out.notes.push(("browser", format!("{} is a snap, which does not start inside the sandbox; a browser that is not a snap does (Playwright's: npx playwright install chromium, or a .deb of Chromium or Chrome)", at.display())));
        } else if !system_shows(&real) {
            if let Some(dir) = real.parent() {
                out.found.push(Found {
                    what: format!("a browser ({})", at.display()),
                    place: Place::Tool(dir.to_path_buf()),
                    kind: "Node.js",
                });
            }
        }
    }
    out
}

/// What the settings show now: the tool folders and the read-only binds, as the agent entry holds them.
pub struct Shown<'a> {
    pub tools: &'a [PathBuf],
    pub extra_ro: &'a [(String, String)],
}

fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

impl Shown<'_> {
    /// Is this place shown already: the same folder, or one in a folder that is?
    fn shows(&self, place: &Place) -> bool {
        match place {
            Place::Tool(dir) => {
                let dir = real(dir);
                self.tools.iter().any(|t| dir.starts_with(real(t)))
            }
            Place::Bind(src, _) => {
                let src = real(src);
                self.extra_ro
                    .iter()
                    .any(|(s, _)| src.starts_with(real(Path::new(s))))
            }
        }
    }

    /// The settings' value with these places added: `agent.tools` as DIR:DIR, `agent.extra_ro` as SRC=DST,...
    fn with(&self, add: &[&Place]) -> (Option<String>, Option<String>) {
        let tools: Vec<String> = add
            .iter()
            .filter_map(|p| match p {
                Place::Tool(d) => Some(d.to_string_lossy().into_owned()),
                Place::Bind(..) => None,
            })
            .collect();
        let binds: Vec<String> = add
            .iter()
            .filter_map(|p| match p {
                Place::Bind(s, d) => Some(format!("{}={d}", s.to_string_lossy())),
                Place::Tool(_) => None,
            })
            .collect();
        let tools = (!tools.is_empty()).then(|| {
            self.tools
                .iter()
                .map(|t| t.to_string_lossy().into_owned())
                .chain(tools)
                .collect::<Vec<_>>()
                .join(":")
        });
        let binds = (!binds.is_empty()).then(|| {
            self.extra_ro
                .iter()
                .map(|(s, d)| format!("{s}={d}"))
                .chain(binds)
                .collect::<Vec<_>>()
                .join(",")
        });
        (tools, binds)
    }
}

/// A setting's key and the variable the agent's rules read it from.
const TOOLS: (&str, &str) = ("agent.tools", "WORKROOM_AGENT_TOOLS");
const EXTRA_RO: (&str, &str) = ("agent.extra_ro", "WORKROOM_AGENT_EXTRA_RO");

/// The checks that say what was found and is not shown yet, with the commands that show it. `kinds`, when given,
/// keeps what is for those kinds of project only. `allowed` asks the agent's own rules whether a setting's variable
/// may have a value (it says why not), so nothing they refuse is offered. `config` is how the command is written:
/// `workroom config set`, or `workroom config project DIR set`.
pub fn checks(
    look: &Look,
    shown: &Shown,
    kinds: Option<&[&str]>,
    allowed: &dyn Fn(&str, &str) -> Result<(), String>,
    config: &str,
) -> Vec<Check> {
    let wanted = |kind: &str| kinds.is_none_or(|k| k.contains(&kind));
    let mut out = Vec::new();
    let (mut already, mut offered): (Vec<&Found>, Vec<&Found>) = (vec![], vec![]);
    let mut refused: Vec<(&Found, String)> = vec![];
    for f in look.found.iter().filter(|f| wanted(f.kind)) {
        if shown.shows(&f.place) {
            already.push(f);
            continue;
        }
        // Judged alone, by the rules the setting is judged by: a place they refuse is not offered, and why is said,
        // so a tool found in a private folder is not left unexplained.
        let (tools, binds) = shown.with(&[&f.place]);
        let why = tools
            .and_then(|v| allowed(TOOLS.1, &v).err())
            .or_else(|| binds.and_then(|v| allowed(EXTRA_RO.1, &v).err()));
        match why {
            None => offered.push(f),
            Some(why) => refused.push((f, why)),
        }
    }
    let words = |list: &[&Found]| {
        crate::words::and_list(&list.iter().map(|f| f.what.clone()).collect::<Vec<_>>())
    };
    if !offered.is_empty() {
        let places: Vec<&Place> = offered.iter().map(|f| &f.place).collect();
        let (tools, binds) = shown.with(&places);
        let mut fix = vec![
            "To show them to agents and checks, read-only (nothing in them can be changed from the sandbox):".to_string(),
        ];
        for (key, value) in [(TOOLS.0, tools), (EXTRA_RO.0, binds)] {
            if let Some(v) = value {
                fix.push(format!("{config} {key} {}", worktree::shell_word(&v)));
            }
        }
        out.push(check(
            "sandbox tools",
            Status::Pass,
            format!(
                "found on this machine and not shown to agents: {}. A check has no network, and an agent's commands have none, so a build that needs them cannot run there unless they are shown{}",
                words(&offered),
                if already.is_empty() {
                    String::new()
                } else {
                    format!(". Shown already: {}", words(&already))
                }
            ),
            fix,
        ));
    } else if !already.is_empty() {
        out.push(check(
            "sandbox tools",
            Status::Pass,
            format!("shown to agents and checks, read-only: {}", words(&already)),
            vec![],
        ));
    }
    for (f, why) in refused {
        let mut fix = vec![
            "Install it in a folder of its own outside the place named above, then run `workroom doctor` again: it \
             offers the setting that shows it"
                .to_string(),
        ];
        if f.kind == "Node.js" && matches!(f.place, Place::Tool(_)) {
            fix.push(
                "For Node.js: unpack a release archive from nodejs.org (after checking its SHA256SUMS) in a folder such \
                 as ~/.local/share/node, and put its bin folder on PATH"
                    .to_string(),
            );
        }
        out.push(check(
            "sandbox tools",
            Status::Warn,
            format!(
                "found {} on this machine, but agents and checks cannot be shown it, so a build that needs it cannot run \
                 in the sandbox: {why}",
                f.what
            ),
            fix,
        ));
    }
    for (name, note) in &look.notes {
        if wanted(if *name == "browser" { "Node.js" } else { name }) {
            out.push(check("sandbox tools", Status::Pass, note.clone(), vec![]));
        }
    }
    out
}

/// For an agent other than Claude Code, whose `HOME` in the sandbox is its own folder and not [`SANDBOX_HOME`]: the
/// read-only binds into the sandbox's home folder that no tool's variable points at ([`TOOL_HOMES`]). A tool that
/// looks in `$HOME` does not find those.
pub fn home_note(binds: &[(String, String)]) -> Option<Check> {
    let home = Path::new(SANDBOX_HOME);
    let inside: Vec<&str> = binds
        .iter()
        .map(|(_, to)| to.as_str())
        .filter(|to| Path::new(to).starts_with(home))
        .collect();
    if inside.is_empty() {
        return None;
    }
    let set = tool_homes(binds);
    let unset: Vec<String> = inside
        .iter()
        .filter(|to| {
            !TOOL_HOMES
                .iter()
                .any(|(_, dir)| Path::new(to).starts_with(home.join(dir)))
        })
        .map(|s| s.to_string())
        .collect();
    let told = if set.is_empty() {
        String::new()
    } else {
        format!(
            " Workroom tells their tools the place: {}.",
            set.iter()
                .map(|(n, v)| format!("{n}={v}"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let first = format!(
        "Claude Code's HOME in the sandbox is {SANDBOX_HOME}, where these binds are. Another agent's HOME (Antigravity's, Copilot's, an ACP agent's) is its own folder, so a tool that looks in $HOME does not look in {SANDBOX_HOME}.{told}"
    );
    Some(if unset.is_empty() {
        check("sandbox home", Status::Pass, first, vec![])
    } else {
        check(
            "sandbox home",
            Status::Warn,
            format!(
                "{first} No variable points at {}: an agent other than Claude Code finds it only where its command names the place",
                crate::words::and_list(&unset)
            ),
            vec![
                "Name the place in the project's commands (a tool's own variable or option, such as XDG_CACHE_HOME=/tmp/home/.cache), or bind it where the tool's variable points.".into(),
            ],
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn scratch(tag: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("sandbox-tools-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::canonicalize(&base).unwrap()
    }

    fn program(at: &Path, text: &str) {
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
        std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A home folder with rustup's default toolchain, cargo's packages, a Node.js install with npm's cache, and
    /// Playwright's browsers; PATH leads to its node and to a browser that is a snap's script.
    fn machine(base: &Path) -> (PathBuf, String) {
        let home = base.join("home");
        std::fs::create_dir_all(home.join(".rustup/toolchains/stable-x/bin")).unwrap();
        std::fs::write(
            home.join(".rustup/settings.toml"),
            "version = \"12\"\ndefault_toolchain = \"stable-x\"\n",
        )
        .unwrap();
        program(&home.join(".rustup/toolchains/stable-x/bin/cargo"), "");
        std::fs::create_dir_all(home.join(".cargo/registry/cache")).unwrap();
        program(&home.join("node22/bin/node"), "");
        std::fs::create_dir_all(home.join(".npm/_cacache")).unwrap();
        std::fs::create_dir_all(home.join(".cache/ms-playwright/chromium-1")).unwrap();
        program(
            &base.join("bin/chromium-browser"),
            "#!/bin/sh\nexec /snap/bin/chromium \"$@\"\n",
        );
        let path = format!(
            "{}:{}",
            home.join("node22/bin").display(),
            base.join("bin").display()
        );
        (home, path)
    }

    fn look_at(home: &Path, path: &str) -> Look {
        let var = |n: &str| (n == "PATH").then(|| path.to_string());
        look(&Machine { home, var: &var })
    }

    #[test]
    fn the_usual_tools_and_caches_are_found_and_a_snap_is_named() {
        let base = scratch("look");
        let (home, path) = machine(&base);
        let l = look_at(&home, &path);
        let places: Vec<&Place> = l.found.iter().map(|f| &f.place).collect();
        assert_eq!(
            places,
            vec![
                &Place::Tool(home.join(".rustup/toolchains/stable-x")),
                &Place::Bind(
                    home.join(".cargo/registry"),
                    "/tmp/home/.cargo/registry".into()
                ),
                &Place::Tool(home.join("node22")),
                &Place::Bind(home.join(".npm/_cacache"), "/tmp/home/.npm/_cacache".into()),
                &Place::Bind(
                    home.join(".cache/ms-playwright"),
                    "/tmp/home/.cache/ms-playwright".into()
                ),
            ]
        );
        assert_eq!(l.notes.len(), 1);
        assert!(l.notes[0].1.contains("is a snap"), "{:?}", l.notes);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn what_is_not_shown_is_offered_with_the_exact_setting_and_what_the_rules_refuse_is_not() {
        let base = scratch("offer");
        let (home, path) = machine(&base);
        let l = look_at(&home, &path);
        let tools = vec![PathBuf::from("/opt/tool")];
        let extra = vec![("/srv/data".to_string(), "/data".to_string())];
        let shown = Shown {
            tools: &tools,
            extra_ro: &extra,
        };
        let refuse_npm = |var: &str, value: &str| {
            if var == "WORKROOM_AGENT_EXTRA_RO" && value.contains(".npm") {
                Err("no".to_string())
            } else {
                Ok(())
            }
        };
        let c = checks(
            &l,
            &shown,
            Some(&["Rust"]),
            &refuse_npm,
            "workroom config set",
        );
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!(
            c[0].fix[1..],
            [
                format!(
                    "workroom config set agent.tools /opt/tool:{}",
                    home.join(".rustup/toolchains/stable-x").display()
                ),
                format!(
                    "workroom config set agent.extra_ro /srv/data=/data,{}=/tmp/home/.cargo/registry",
                    home.join(".cargo/registry").display()
                ),
            ]
        );
        // For a Node.js project: npm's cache is refused by the rules, so not offered; the snap is said.
        let c = checks(
            &l,
            &shown,
            Some(&["Node.js"]),
            &refuse_npm,
            "workroom config set",
        );
        let text = format!("{c:?}");
        assert!(
            text.contains("Node.js") && !text.contains("_cacache"),
            "{text}"
        );
        assert!(c.iter().any(|x| x.words.contains("is a snap")), "{text}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn what_is_shown_already_is_said_and_not_offered_again() {
        let base = scratch("shown");
        let (home, path) = machine(&base);
        let l = look_at(&home, &path);
        let tools = vec![home.join(".rustup/toolchains/stable-x")];
        // A bind of a folder around the cache shows it too.
        let extra = vec![(
            home.join(".cargo/registry").to_string_lossy().into_owned(),
            "/tmp/home/.cargo/registry".to_string(),
        )];
        let shown = Shown {
            tools: &tools,
            extra_ro: &extra,
        };
        let c = checks(
            &l,
            &shown,
            Some(&["Rust"]),
            &|_, _| Ok(()),
            "workroom config set",
        );
        assert_eq!(c.len(), 1);
        assert!(c[0].fix.is_empty());
        assert!(c[0].words.starts_with("shown to agents"), "{}", c[0].words);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_tool_the_rules_refuse_is_named_with_why_and_how_to_install_it_elsewhere() {
        // A Node.js found in a private folder (the rules refuse a tool folder there) is not offered, and not left
        // out in silence either: the person is told it was found, why it cannot be shown, and what to do instead.
        let base = scratch("refused");
        let (home, path) = machine(&base);
        let l = look_at(&home, &path);
        let shown = Shown {
            tools: &[],
            extra_ro: &[],
        };
        let refuse_tools = |var: &str, _: &str| {
            if var == "WORKROOM_AGENT_TOOLS" {
                Err("holds or lies in ~/.private".to_string())
            } else {
                Ok(())
            }
        };
        let c = checks(
            &l,
            &shown,
            Some(&["Node.js"]),
            &refuse_tools,
            "workroom config set",
        );
        let warned: Vec<&Check> = c.iter().filter(|x| x.status == Status::Warn).collect();
        assert!(
            warned.iter().any(|x| x.words.contains("found Node.js (")
                && x.words.contains("holds or lies in ~/.private")
                && x.fix.iter().any(|f| f.contains("nodejs.org"))),
            "{c:?}"
        );
        // npm's cache is a bind, which the rules allow: it is still offered, and the refused Node.js is not in it.
        let offer = c
            .iter()
            .find(|x| x.status == Status::Pass && x.words.starts_with("found on this machine"))
            .expect("the cache is offered");
        assert!(
            offer.fix.iter().all(|f| !f.contains("agent.tools")),
            "{offer:?}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_node_the_sandbox_shows_already_is_not_offered() {
        // Decided on the paths alone: the machine's own /usr/bin/node may lead anywhere (a CI runner's leads to
        // its tool cache), so this does not look at it.
        let p = Path::new;
        assert!(node_found(p("/usr/bin/node"), p("/usr/bin/node")).is_none());
        assert!(node_found(p("/usr/bin/node"), p("/usr/lib/node/bin/node")).is_none());
        assert!(node_found(p("/bin/node"), p("/bin/node")).is_none());
        let local = node_found(p("/usr/bin/node"), p("/usr/local/lib/node22/bin/node")).unwrap();
        assert_eq!(
            local.place,
            Place::Tool(PathBuf::from("/usr/local/lib/node22"))
        );
        let opt = node_found(
            p("/usr/bin/node"),
            p("/opt/hostedtoolcache/node/22/x64/bin/node"),
        )
        .unwrap();
        assert_eq!(
            opt.place,
            Place::Tool(PathBuf::from("/opt/hostedtoolcache/node/22/x64"))
        );
    }

    #[test]
    fn another_agents_home_is_explained_with_the_binds_no_variable_points_at() {
        let b = |to: &str| ("/srv/x".to_string(), to.to_string());
        assert!(home_note(&[b("/opt/x")]).is_none());
        let fine = home_note(&[b("/tmp/home/.cargo/registry")]).unwrap();
        assert_eq!(fine.status, Status::Pass);
        assert!(
            fine.words.contains("CARGO_HOME=/tmp/home/.cargo"),
            "{}",
            fine.words
        );
        let warn = home_note(&[b("/tmp/home/.npm/_cacache"), b("/tmp/home/.gem")]).unwrap();
        assert_eq!(warn.status, Status::Warn);
        assert!(
            warn.words.contains("npm_config_cache=/tmp/home/.npm"),
            "{}",
            warn.words
        );
        assert!(
            warn.words.contains("No variable points at /tmp/home/.gem"),
            "{}",
            warn.words
        );
    }

    /// A bind of a tool's packages in the sandbox's home folder names that tool's folder; other binds name nothing.
    #[test]
    fn a_bind_in_the_sandbox_home_names_its_tools_folder() {
        let bind = |to: &str| ("/srv/x".to_string(), to.to_string());
        assert_eq!(
            tool_homes(&[bind("/tmp/home/.cargo/registry"), bind("/opt/tool")]),
            vec![("CARGO_HOME", "/tmp/home/.cargo".to_string())]
        );
        assert_eq!(
            tool_homes(&[bind("/tmp/home/.rustup"), bind("/tmp/home/.cargo/git")]),
            vec![
                ("CARGO_HOME", "/tmp/home/.cargo".to_string()),
                ("RUSTUP_HOME", "/tmp/home/.rustup".to_string())
            ]
        );
        assert_eq!(
            tool_homes(&[
                bind("/tmp/home/.npm/_cacache"),
                bind("/tmp/home/.cache/ms-playwright")
            ]),
            vec![
                ("npm_config_cache", "/tmp/home/.npm".to_string()),
                (
                    "PLAYWRIGHT_BROWSERS_PATH",
                    "/tmp/home/.cache/ms-playwright".to_string()
                )
            ]
        );
        // By whole names: a folder that only starts like one is not it.
        assert!(tool_homes(&[
            bind("/tmp/home/.cargo-old/registry"),
            bind("/tmp/home/x/.cargo"),
            bind("/tmp/home/.cache")
        ])
        .is_empty());
        assert!(tool_homes(&[]).is_empty());
    }
}
