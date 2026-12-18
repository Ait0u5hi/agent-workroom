//! The bubblewrap backend: the hardened process fence. What it is made of:
//!
//! - `--unshare-all`, `--die-with-parent`, `--new-session`, `--cap-drop ALL`, `--clearenv`
//! - an empty root (`--tmpfs /`), `/proc`, `/dev`, `/tmp` (1777), a home at `/tmp/home` (0700)
//! - `/usr` read-only with the merged-`/usr` links; `/usr/local/bin` holding only `node`; `/usr/bin/gh` masked
//! - a minimal `/etc`: the loader cache and four files handed over as descriptors (passwd, group, nsswitch, hosts)
//! - the network reachable only through `relay.sock`, bound at `/run/workroom/relay.sock` by a relative name (the
//!   launcher's working directory is the socket's folder, which keeps clear of the 108-byte socket path limit)
//! - the work copy writable at its own path, or read-only there when the request says so (`work_read_only`);
//!   optionally a login folder writable at its own path
//! - optionally a `socat` bridge inside the fence (127.0.0.1:8080 to the relay socket; with `workroom_port`,
//!   127.0.0.1:8081 too, for Workroom's own tools) and a `systemd-run --user --scope` wrapper with memory and task
//!   limits
//!
//! And the rules it keeps to:
//!
//! - the two programs are named by absolute path (`/usr/bin/bwrap`, `/usr/bin/systemd-run`), never found through
//!   `PATH`; another bubblewrap is named in the request, never by the environment
//! - where the bubblewrap in use has `--bind-fd`, the work copy and the login folder are opened once, checked
//!   through the open handle, and bound by that handle, so a folder swapped after the check cannot be mounted
//! - where it has `--disable-userns`, the fenced program cannot make a user namespace of its own
//! - when a status file is given, bubblewrap records the start and the end of the fenced program in it
//!
//! It refuses a work copy and a login folder inside one another, a
//! read-only bind that starts or lands inside either (the agent can write there, and bubblewrap follows links it
//! finds on the way), a relay socket name that is not a plain file name, a relay socket that is not a socket.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use crate::sys;

pub const LABEL: &str = "process fence (bubblewrap)";
pub const DEFAULT_BWRAP: &str = "/usr/bin/bwrap";
pub const SYSTEMD_RUN: &str = "/usr/bin/systemd-run";
pub const SANDBOX_EGRESS_SOCK: &str = "/run/workroom/relay.sock";
pub const SANDBOX_PROXY_URL: &str = "http://127.0.0.1:8080";
/// The bridge's second port, to the same relay socket. Workroom's own tools are reached on it
/// (`proxy::LOCAL_PATH`), so that a connection to them is never one a program also uses for its model server on
/// the first port: a connection joined to a model server is not read again by the proxy. It is listened on only
/// when the request asks for it ([`Spec::workroom_port`]): a session with Workroom's tools has the port taken, and
/// a program of its own cannot listen there.
pub const SANDBOX_WORKROOM_URL: &str = "http://127.0.0.1:8081";
pub const SANDBOX_HOME: &str = "/tmp/home";
pub const DEFAULT_MEMORY_MAX: &str = "512M";
pub const DEFAULT_TASKS_MAX: u32 = 128;

/// The bubblewrap options the profile cannot be built without. A bubblewrap whose help does not list one of them
/// is refused with the names of the missing ones.
pub const NEEDED: [&str; 17] = [
    "--unshare-all",
    "--die-with-parent",
    "--new-session",
    "--cap-drop",
    "--tmpfs",
    "--proc",
    "--dev",
    "--dir",
    "--chmod",
    "--ro-bind",
    "--symlink",
    "--remount-ro",
    "--ro-bind-data",
    "--bind",
    "--chdir",
    "--clearenv",
    "--setenv",
];

/// The script the fenced command is wrapped in when the bridge is on: it starts `socat` from the fence's loopback
/// port 8080 to the relay socket, waits until it answers (at most a second), then runs the command. A bridge that
/// does not come up (`socat` ended, or the port never answered) ends the run with exit 70 and says why on stderr,
/// rather than starting the command with no way out to the places it is allowed.
const SOCAT_WRAPPER: &str = "socat TCP-LISTEN:8080,bind=127.0.0.1,fork,reuseaddr UNIX-CONNECT:/run/workroom/relay.sock </dev/null >/dev/null 2>&1 &\n\
bridge=$!\n\
i=0\n\
until socat -u OPEN:/dev/null TCP:127.0.0.1:8080 2>/dev/null; do\n\
  if ! kill -0 \"$bridge\" 2>/dev/null; then\n\
    code=0; wait \"$bridge\" || code=$?\n\
    echo \"workroom-fence: the network bridge did not start (socat ended with $code)\" >&2\n\
    exit 70\n\
  fi\n\
  i=$((i + 1))\n\
  if [ \"$i\" -ge 50 ]; then\n\
    echo \"workroom-fence: the network bridge did not answer on 127.0.0.1:8080 within a second\" >&2\n\
    kill \"$bridge\" 2>/dev/null\n\
    exit 70\n\
  fi\n\
  sleep 0.02\n\
done\n\
exec \"$@\"\n";

/// The same with the second port ([`SANDBOX_WORKROOM_URL`], 8081, for Workroom's own tools) to the same relay
/// socket: it waits until both answer. Both lead to the same proxy: the second port reaches nothing the first does
/// not.
const SOCAT_WRAPPER_WORKROOM: &str = "socat TCP-LISTEN:8080,bind=127.0.0.1,fork,reuseaddr UNIX-CONNECT:/run/workroom/relay.sock </dev/null >/dev/null 2>&1 &\n\
bridge=$!\n\
socat TCP-LISTEN:8081,bind=127.0.0.1,fork,reuseaddr UNIX-CONNECT:/run/workroom/relay.sock </dev/null >/dev/null 2>&1 &\n\
second=$!\n\
i=0\n\
until socat -u OPEN:/dev/null TCP:127.0.0.1:8080 2>/dev/null && socat -u OPEN:/dev/null TCP:127.0.0.1:8081 2>/dev/null; do\n\
  for pid in \"$bridge\" \"$second\"; do\n\
    if ! kill -0 \"$pid\" 2>/dev/null; then\n\
      code=0; wait \"$pid\" || code=$?\n\
      echo \"workroom-fence: the network bridge did not start (socat ended with $code)\" >&2\n\
      kill \"$bridge\" \"$second\" 2>/dev/null\n\
      exit 70\n\
    fi\n\
  done\n\
  i=$((i + 1))\n\
  if [ \"$i\" -ge 50 ]; then\n\
    echo \"workroom-fence: the network bridge did not answer on 127.0.0.1:8080 and 8081 within a second\" >&2\n\
    kill \"$bridge\" \"$second\" 2>/dev/null\n\
    exit 70\n\
  fi\n\
  sleep 0.02\n\
done\n\
exec \"$@\"\n";

/// Why a fence could not be described or started.
#[derive(Debug)]
pub enum Error {
    /// What was asked for is not allowed or not possible; the text says what and why.
    Refused(String),
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Refused(why) => write!(f, "{why}"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

fn refused<T>(why: String) -> Result<T, Error> {
    Err(Error::Refused(why))
}

/// The numbers of the four descriptors that carry the fence's `/etc` files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EtcNumbers {
    pub users: i32,
    pub group: i32,
    pub nsswitch: i32,
    pub hosts: i32,
}

/// Four pipes, each holding one small `/etc` file for the fence. They stay open across exec; dropping this closes
/// them.
#[derive(Debug)]
pub struct EtcFds {
    users: OwnedFd,
    group: OwnedFd,
    nsswitch: OwnedFd,
    hosts: OwnedFd,
}

impl EtcFds {
    pub fn numbers(&self) -> EtcNumbers {
        EtcNumbers {
            users: self.users.as_raw_fd(),
            group: self.group.as_raw_fd(),
            nsswitch: self.nsswitch.as_raw_fd(),
            hosts: self.hosts.as_raw_fd(),
        }
    }
}

/// The text of the four files, for a user and group id.
pub fn etc_texts(uid: u32, gid: u32) -> [String; 4] {
    [
        format!("agent:x:{uid}:{gid}::{SANDBOX_HOME}:/bin/sh\n"),
        format!("agent:x:{gid}:\n"),
        "passwd: files\ngroup: files\nhosts: files\n".to_string(), // leak-gate: allow nsswitch.conf text
        "127.0.0.1 localhost\n::1 localhost\n".to_string(),
    ]
}

/// Make the four pipes for this process's own user and group. See [`sys::data_pipe`] for when this may be called.
pub fn make_etc_fds() -> io::Result<EtcFds> {
    let [users, group, nsswitch, hosts] = etc_texts(sys::uid(), sys::gid());
    Ok(EtcFds {
        users: sys::data_pipe(users.as_bytes())?,
        group: sys::data_pipe(group.as_bytes())?,
        nsswitch: sys::data_pipe(nsswitch.as_bytes())?,
        hosts: sys::data_pipe(hosts.as_bytes())?,
    })
}

/// What the bubblewrap in use offers beyond the options the profile needs, read from its own help text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Caps {
    /// `--bind-fd`: bind a folder by an open handle (bubblewrap 0.10.0 and 0.6.3; some distributors backport it).
    pub bind_fd: bool,
    /// `--disable-userns`: the fenced program cannot make user namespaces (bubblewrap 0.8.0 and later).
    pub disable_userns: bool,
    /// `--json-status-fd`: bubblewrap records the start and the exit code of the fenced program.
    pub json_status_fd: bool,
}

/// Is `option` one of the options a bubblewrap help text lists (the first word of a line)?
fn listed(help: &str, option: &str) -> bool {
    help.lines()
        .any(|line| line.split_whitespace().next() == Some(option))
}

impl Caps {
    /// From a help text. `Err` names the needed options the text does not list.
    pub fn from_help(help: &str) -> Result<Caps, Vec<&'static str>> {
        let missing: Vec<&'static str> = NEEDED
            .iter()
            .copied()
            .filter(|o| !listed(help, o))
            .collect();
        if !missing.is_empty() {
            return Err(missing);
        }
        Ok(Caps {
            bind_fd: listed(help, "--bind-fd"),
            disable_userns: listed(help, "--disable-userns"),
            json_status_fd: listed(help, "--json-status-fd"),
        })
    }

    /// Ask the program at `bwrap`. A program that cannot be run, or that does not offer what the profile needs,
    /// is a refusal: there is no fence without it, and nothing is started in its place. Asking means running
    /// the program on this machine, outside any fence, so the caller says which folders a fenced program can
    /// write (`writable`; none for a caller that has no session), and a program inside one, or one not named
    /// by its real path, is refused unrun ([`check_program_place`]). The rule is here, in the function every
    /// caller goes through before the named bubblewrap is run for anything, so that no caller can leave the
    /// rule out; what a caller can still get wrong is the list of folders it passes.
    pub fn read(bwrap: &Path, writable: &[&Path]) -> Result<Caps, Error> {
        let shown = bwrap.display();
        // A bare name would be looked for on PATH. The program asked is the one named, or none is.
        if !bwrap.is_absolute() {
            return refused(format!(
                "the bubblewrap to run must be named by an absolute path: {bwrap:?}"
            ));
        }
        check_bwrap_place(bwrap, writable)?;
        let out = match Command::new(bwrap)
            .arg("--help")
            .env_clear()
            .stdin(Stdio::null())
            .output()
        {
            Ok(out) => out,
            Err(e) => {
                return refused(format!(
                    "{shown} cannot be run ({e}): the process fence is not available here"
                ))
            }
        };
        let mut help = String::from_utf8_lossy(&out.stdout).into_owned();
        help.push_str(&String::from_utf8_lossy(&out.stderr));
        Caps::from_help(&help).or_else(|missing| {
            refused(format!(
                "{shown} does not offer {}: the fence cannot be built with it",
                missing.join(", ")
            ))
        })
    }

    /// From a list such as `bind-fd,json-status-fd` (empty for none). For `workroom-fence argv`, which prints a list
    /// without asking any program.
    pub fn from_names(list: &str) -> Result<Caps, Error> {
        let mut caps = Caps::default();
        for name in list.split(',').filter(|n| !n.is_empty()) {
            match name {
                "bind-fd" => caps.bind_fd = true,
                "disable-userns" => caps.disable_userns = true,
                "json-status-fd" => caps.json_status_fd = true,
                other => return refused(format!("unknown bubblewrap ability {other:?}")),
            }
        }
        Ok(caps)
    }
}

/// The first line `bwrap --version` prints, or "version not known". Not for a caller outside this file: it
/// runs the named program under no rule, and [`describe`] calls it only for a program [`Caps::read`] has just
/// passed.
fn version(bwrap: &Path) -> String {
    Command::new(bwrap)
        .arg("--version")
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .map(str::to_string)
        })
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| "version not known".to_string())
}

/// What this fence is on this machine, for a person: the label the page shows, and under it what holds and what
/// does not, each in plain words. The report runs the named bubblewrap twice (to ask what it offers, and for
/// its version), so `writable` is as for [`Caps::read`]: the folders a fenced program can write, or none for a
/// caller that has no session. The version is asked only of a program `read` has just passed.
pub fn describe(bwrap: &Path, writable: &[&Path]) -> Result<Vec<String>, Error> {
    let caps = Caps::read(bwrap, writable)?;
    let yes_no = |b: bool| if b { "yes" } else { "no" };
    Ok(vec![
        LABEL.to_string(),
        format!("program: {} ({})", bwrap.display(), version(bwrap)),
        "the fenced program sees its work copy (writable), /usr and the loader's cache /etc/ld.so.cache \
         (read-only) and an empty home; of the rest of this machine it sees only what its session adds and \
         names (a login folder, read-only binds, a node program); it has no network except the relay socket \
         when one is given"
            .to_string(),
        format!(
            "folders are bound by an open handle, so a folder swapped after the check cannot be mounted: {}{}",
            yes_no(caps.bind_fd),
            if caps.bind_fd {
                ""
            } else {
                " (this bubblewrap has no --bind-fd; folders are checked, then bound by path)"
            }
        ),
        format!(
            "the fenced program is kept from making user namespaces of its own: {}{}",
            yes_no(caps.disable_userns),
            if caps.disable_userns {
                ""
            } else {
                " (this bubblewrap has no --disable-userns; a known gap)"
            }
        ),
        format!(
            "the start and the exit code of the fenced program are recorded when a status file is given: {}",
            yes_no(caps.json_status_fd)
        ),
    ])
}

/// The descriptor numbers an argument list refers to. They must be open, and stay open across exec, in the
/// process that runs the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fds {
    pub etc: EtcNumbers,
    /// The work copy's handle; needed when the bubblewrap in use binds by handle.
    pub work: Option<i32>,
    /// The login folder's handle; needed likewise when there is a login folder.
    pub login: Option<i32>,
    /// Where bubblewrap writes its status records, if anywhere.
    pub status: Option<i32>,
}

impl Fds {
    /// Every number in here: the descriptors that must stay open across the exec, and no others.
    pub fn all(&self) -> Vec<i32> {
        [
            Some(self.etc.users),
            Some(self.etc.group),
            Some(self.etc.nsswitch),
            Some(self.etc.hosts),
            self.work,
            self.login,
            self.status,
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// Everything `workroom-fence run` holds open for the launcher: the four `/etc` pipes and, where the bubblewrap in use
/// binds by handle, the checked folders. Dropping this closes them.
#[derive(Debug)]
pub struct Held {
    etc: EtcFds,
    work: Option<OwnedFd>,
    login: Option<OwnedFd>,
}

impl Held {
    pub fn numbers(&self, status: Option<i32>) -> Fds {
        Fds {
            etc: self.etc.numbers(),
            work: self.work.as_ref().map(AsRawFd::as_raw_fd),
            login: self.login.as_ref().map(AsRawFd::as_raw_fd),
            status,
        }
    }
}

/// The folder at `path`, checked as [`validate_real_dir`] checks it, then opened with no link followed and
/// checked again through the open handle (still a folder, still this user's). The handle stays open across exec.
fn open_checked_dir(path: &Path, label: &str) -> Result<OwnedFd, Error> {
    let real = validate_real_dir(path, label)?;
    let shown = real.display();
    let fd = match sys::open_dir_no_links(&real) {
        Ok(fd) => fd,
        Err(e) if sys::is_link_refusal(&e) => {
            return refused(format!(
                "{label} has a link in its path, which is not followed: {shown}"
            ))
        }
        Err(e) => return refused(format!("{label} cannot be opened ({shown}): {e}")),
    };
    let file = std::fs::File::from(fd);
    let meta = file.metadata()?;
    let uid = sys::uid();
    if !meta.is_dir() || meta.uid() != uid {
        return refused(format!(
            "{label} changed while it was being checked (now owned by uid {}, a folder: {}): {shown}",
            meta.uid(),
            meta.is_dir()
        ));
    }
    let fd = OwnedFd::from(file);
    sys::keep_across_exec(&fd)?;
    Ok(fd)
}

/// Make the pipes and open the folders for `spec`, and look at the node program it names. See
/// [`sys::data_pipe`] for when this may be called.
pub fn hold(spec: &Spec, caps: &Caps) -> Result<Held, Error> {
    if let Some(node) = &spec.node_bin {
        check_node(node)?;
    }
    let (work, login) = if caps.bind_fd {
        (
            Some(open_checked_dir(&spec.work_copy, "work_copy")?),
            match &spec.login_dir {
                Some(dir) => Some(open_checked_dir(dir, "login_dir")?),
                None => None,
            },
        )
    } else {
        (None, None)
    };
    Ok(Held {
        etc: make_etc_fds()?,
        work,
        login,
    })
}

/// `path` made absolute against the working directory and tidied by its text alone (`.` dropped, `..` taking the
/// part before it), without looking at the file system: what Python's `os.path.abspath` gives.
fn absolute_by_text(path: &Path) -> io::Result<PathBuf> {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut out = PathBuf::from("/");
    for part in joined.components() {
        match part {
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(name) => out.push(name),
        }
    }
    Ok(out)
}

/// Is `path` absolute and its own tidied form: no `.`, no `..`, no doubled or trailing `/`? Such a name is read
/// as the same text from every working directory, by every reader that takes a name by its text.
pub fn is_tidy_absolute(path: &Path) -> bool {
    path.is_absolute()
        && absolute_by_text(path).is_ok_and(|tidy| tidy.as_os_str() == path.as_os_str())
}

/// The folder at `path`, checked: it exists, is a real folder (not a link, and no part of its path is a link) and
/// belongs to this user. Returns its path. `label` names it in the refusal.
pub fn validate_real_dir(path: &Path, label: &str) -> Result<PathBuf, Error> {
    if path.as_os_str().is_empty() {
        return refused(format!("{label} must be a non-empty directory path"));
    }
    let abs = absolute_by_text(path)?;
    let shown = abs.display();
    let meta = match std::fs::symlink_metadata(&abs) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return refused(format!("{label} does not exist: {shown}"))
        }
        Err(e) => return refused(format!("{label} cannot be stat'd ({shown}): {e}")),
    };
    if meta.file_type().is_symlink() {
        return refused(format!("{label} must not be a symlink: {shown}"));
    }
    if !meta.is_dir() {
        return refused(format!("{label} must be a directory: {shown}"));
    }
    let real = std::fs::canonicalize(&abs)?;
    if real != abs {
        return refused(format!(
            "{label} contains symlink path component ({shown} -> {})",
            real.display()
        ));
    }
    let uid = sys::uid();
    if meta.uid() != uid {
        return refused(format!(
            "{label} must be owned by uid {uid} (got {}): {shown}",
            meta.uid()
        ));
    }
    Ok(real)
}

/// The node program a request names, looked at before a fence is started: a plain file that can be run, named
/// by its real path. (A link in the path would be followed again by bubblewrap, later, when it binds the file.)
pub fn check_node(node: &Path) -> Result<(), Error> {
    let shown = node.display();
    let meta = match std::fs::symlink_metadata(node) {
        Ok(meta) => meta,
        Err(e) => {
            return refused(format!(
                "the node program cannot be looked at ({shown}): {e}"
            ))
        }
    };
    if !meta.is_file() || meta.mode() & 0o111 == 0 {
        return refused(format!(
            "the node program is not a plain file that can be run: {shown}"
        ));
    }
    match std::fs::canonicalize(node) {
        Ok(real) if real == node => Ok(()),
        Ok(real) => refused(format!(
            "the node program must be named by its real path, with no link in it: {shown} is {}",
            real.display()
        )),
        Err(e) => refused(format!(
            "the node program cannot be looked at ({shown}): {e}"
        )),
    }
}

/// The `systemd-run --user --scope` wrapper and its limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    /// The unit's name; one is made up when this is `None`.
    pub unit: Option<String>,
    pub memory_max: String,
    pub tasks_max: u32,
    /// More `-p` properties, each as `Name=value`.
    pub extra_props: Vec<String>,
}

impl Default for Scope {
    fn default() -> Self {
        Scope {
            unit: None,
            memory_max: DEFAULT_MEMORY_MAX.to_string(),
            tasks_max: DEFAULT_TASKS_MAX,
            extra_props: Vec::new(),
        }
    }
}

/// What a fence is asked to be.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spec {
    /// The agent's copy of the work, writable inside the fence at its own path.
    pub work_copy: PathBuf,
    /// Show the work copy read-only inside the fence: the fenced program reads it and cannot change, add or
    /// remove a file in it. Every other rule treats the folder as one the program can write, as before.
    pub work_read_only: bool,
    /// A login folder kept for the agent, writable inside the fence at its own path.
    pub login_dir: Option<PathBuf>,
    /// The relay socket; `None` leaves the fence with no way out to the network at all.
    pub relay: Option<Relay>,
    /// More read-only binds, each (source, destination).
    pub extra_ro_binds: Vec<(String, String)>,
    /// Variables set inside the fence after the fixed ones, in name order.
    pub env: BTreeMap<String, String>,
    /// Start the `socat` bridge inside the fence and point `HTTP_PROXY` at it. Needs a relay socket.
    pub socat_bridge: bool,
    /// With the bridge, listen on its second port too ([`SANDBOX_WORKROOM_URL`]), for Workroom's own tools. Only a
    /// session that has them asks: the port is then taken inside the fence. Needs the bridge.
    pub workroom_port: bool,
    /// Wrap the whole thing in a systemd scope with limits.
    pub scope: Option<Scope>,
    /// A `node` program to show inside the fence at `/usr/local/bin/node`: the real, absolute path of a file
    /// outside every folder the fenced program can write. `None` shows none there. It is part of the request
    /// and is never looked for on `PATH`.
    pub node_bin: Option<PathBuf>,
    /// The bubblewrap to run, by absolute path; [`DEFAULT_BWRAP`] when `None`. It is part of the request, where a
    /// record can show it, and is never taken from the environment.
    pub bwrap: Option<PathBuf>,
    /// A file, made by the caller beforehand, that takes one line when `workroom-fence` itself refuses or cannot
    /// start the launcher, and bubblewrap's own records (the start, then the exit code of the fenced program)
    /// where the bubblewrap in use writes them. With it a caller can tell the exit code of the fenced program
    /// from an exit code of the fence. It must be outside every folder the fenced program can write.
    pub status_file: Option<PathBuf>,
}

/// Where the relay's socket is on this machine: a folder the agent cannot reach, and a plain file name in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relay {
    pub dir: PathBuf,
    pub name: String,
}

impl Spec {
    /// The bubblewrap this request names.
    pub fn bwrap_path(&self) -> PathBuf {
        self.bwrap
            .clone()
            .unwrap_or_else(|| PathBuf::from(DEFAULT_BWRAP))
    }

    /// The folders this request's fenced program can write: its work copy and its login folder.
    pub fn writable(&self) -> Vec<&Path> {
        let mut writable = vec![self.work_copy.as_path()];
        writable.extend(self.login_dir.as_deref());
        writable
    }

    /// [`check_bwrap_place`] for this request's bubblewrap and the folders its fenced program can write.
    pub fn check_bwrap_place(&self) -> Result<(), Error> {
        check_bwrap_place(&self.bwrap_path(), &self.writable())
    }

    /// The working directory the launcher must be started in: the relay socket's folder (the socket is named by a
    /// relative path), or the work copy when there is no relay. The folder is given by its name tidied by text,
    /// which is the folder the layout rules judged ([`validate_real_dir`]). As the caller wrote it, the name
    /// could lead the kernel to another folder, and the relay's socket would be looked for there.
    pub fn launch_dir(&self) -> io::Result<PathBuf> {
        let named = match &self.relay {
            Some(relay) => &relay.dir,
            None => &self.work_copy,
        };
        absolute_by_text(named)
    }

    /// This request as the options of `workroom-fence run`: what that command reads back into the same request.
    pub fn to_options(&self) -> Vec<OsString> {
        let mut out: Vec<OsString> = Vec::new();
        let mut add =
            |items: &[&std::ffi::OsStr]| out.extend(items.iter().map(|i| i.to_os_string()));
        add(&["--work-copy".as_ref(), self.work_copy.as_os_str()]);
        if self.work_read_only {
            add(&["--work-read-only".as_ref()]);
        }
        if let Some(login) = &self.login_dir {
            add(&["--login-dir".as_ref(), login.as_os_str()]);
        }
        if let Some(relay) = &self.relay {
            add(&["--sock-dir".as_ref(), relay.dir.as_os_str()]);
            add(&["--relay-sock-name".as_ref(), relay.name.as_ref()]);
        }
        for (source, destination) in &self.extra_ro_binds {
            add(&["--ro-bind".as_ref(), source.as_ref(), destination.as_ref()]);
        }
        for (name, value) in &self.env {
            add(&["--setenv".as_ref(), name.as_ref(), value.as_ref()]);
        }
        if self.socat_bridge {
            add(&["--socat-bridge".as_ref()]);
        }
        if self.workroom_port {
            add(&["--workroom-port".as_ref()]);
        }
        if let Some(node) = &self.node_bin {
            add(&["--node-bin".as_ref(), node.as_os_str()]);
        }
        if let Some(bwrap) = &self.bwrap {
            add(&["--bwrap".as_ref(), bwrap.as_os_str()]);
        }
        if let Some(status) = &self.status_file {
            add(&["--status-file".as_ref(), status.as_os_str()]);
        }
        if let Some(scope) = &self.scope {
            add(&["--scope".as_ref()]);
            if let Some(unit) = &scope.unit {
                add(&["--scope-unit".as_ref(), unit.as_ref()]);
            }
            add(&["--memory-max".as_ref(), scope.memory_max.as_ref()]);
            add(&["--tasks-max".as_ref(), scope.tasks_max.to_string().as_ref()]);
            for prop in &scope.extra_props {
                add(&["--scope-prop".as_ref(), prop.as_ref()]);
            }
        }
        out
    }
}

/// The checked places of a request.
struct Layout {
    work: PathBuf,
    login: Option<PathBuf>,
}

/// Is `inner` the folder `outer` or somewhere inside it? Both are tidy absolute paths.
fn within(inner: &Path, outer: &Path) -> bool {
    inner.starts_with(outer)
}

/// A program that is run on this machine, outside any fence, must not be a file a fenced program could have
/// written, now or by the time it is run. Three tests:
/// - by the text of its path it does not lie inside any of the `writable` folders (this also covers a file that
///   is not there yet), and where its path really leads does not lie inside one either (a link elsewhere that
///   points in);
/// - it is there. A program that is not there is refused here and no run of it is tried, so nothing a fenced
///   program makes at that name afterwards is run in its place;
/// - its path is its real path, with no link in it. The program is run by its path after this check, and more
///   than once (to be asked, to build the fence, for every command of a session). A link on the way could lead
///   through a folder a fenced program can write and be changed there between the check and a run. A path
///   without links that lies outside those folders has nothing on it that a fenced program can change.
///
/// Each of the `writable` folders is judged by its name tidied by text, as [`validate_real_dir`] tidies it: that
/// is the folder the fence goes on to use. As a caller wrote it, a name can lead the kernel somewhere else, or
/// nowhere (`/a/missing/../work` does not resolve while `/a/missing` is not there, and is `/a/work` to the
/// fence), and a test against the name as written lets a program inside the fence's folder through. A
/// program that passes is named by its real path, and a folder the fence takes is too, so for a request that
/// `workroom-fence run` takes on to a fence the test by text against the tidied name is exact. That holds for one
/// reader in one working directory. A session names its folders to this rule and again to `workroom-fence run`,
/// which it starts elsewhere, so it takes only names that read the same from everywhere
/// ([`is_tidy_absolute`]).
///
/// A name can have a second reading: with a link before a `..`, the name as written leads the kernel to another
/// folder than its tidied text names. The fence does not use that folder. A program inside it is refused all
/// the same, in words of its own: a caller that names a folder in a way that reads two ways gets no program
/// from either. That
/// refusal has a cost. Where the second reading leads can be the fenced program's choice: when the part before
/// the `..` lies in a folder it can write, it can put a link there, and the next command under that name is
/// refused (a work copy named `W/sub/..` with `W/sub` made a link, say). It fails closed, it needs a caller that spells a folder so, and it cannot reach a session,
/// whose names are tidy.
///
/// What this does not see: a second name outside those folders for a file inside one (a hard link), or a
/// second place where such a folder is mounted. Only the caller could have made either.
pub fn check_program_place(what: &str, program: &Path, writable: &[&Path]) -> Result<(), Error> {
    let shown = program.display();
    let real = std::fs::canonicalize(program);
    for named in writable {
        let folder = absolute_by_text(named)?;
        let leads_into = |folder: &Path| matches!((&real, std::fs::canonicalize(folder)), (Ok(r), Ok(f)) if within(r, &f));
        let by_text = within(program, &folder);
        let by_link = leads_into(&folder);
        let by_other_reading = leads_into(named);
        if by_other_reading && !by_text && !by_link {
            return refused(format!(
                "{what} lies where the name {} leads as it is written, and that name is given for a folder the \
                 fenced program can write: {shown}",
                named.display()
            ));
        }
        let agent_can_write_it = by_text || by_link;
        if agent_can_write_it {
            return refused(format!(
                "{what} lies inside {}, where the fenced program can write: {shown}",
                folder.display()
            ));
        }
    }
    let real = match real {
        Ok(real) => real,
        Err(e) => return refused(format!("{what} cannot be run: {shown} ({e})")),
    };
    if real != program {
        return refused(format!(
            "{what} must be named by its real path, with no link in it: {shown} is {}",
            real.display()
        ));
    }
    Ok(())
}

/// [`check_program_place`] for the bubblewrap a request names: it is run to be asked what it offers
/// ([`Caps::read`]) and then to build the fence.
pub fn check_bwrap_place(bwrap: &Path, writable: &[&Path]) -> Result<(), Error> {
    check_program_place("the bubblewrap to run", bwrap, writable)
}

/// The rules on where things are, beyond each folder being real and this user's. Bubblewrap follows links it
/// finds while it sets a fence up, so nothing may be
/// bound from or onto a place a fenced program can write: its work copy and its login folder.
fn check_layout(spec: &Spec) -> Result<Layout, Error> {
    let work = validate_real_dir(&spec.work_copy, "work_copy")?;
    let login = match &spec.login_dir {
        Some(dir) => Some(validate_real_dir(dir, "login_dir")?),
        None => None,
    };
    if let Some(login) = &login {
        if within(login, &work) || within(&work, login) {
            return refused(format!(
                "work_copy and login_dir must not be inside one another: {} and {}",
                work.display(),
                login.display()
            ));
        }
    }
    let writable: Vec<(&str, &Path)> = std::iter::once(("work_copy", work.as_path()))
        .chain(login.iter().map(|l| ("login_dir", l.as_path())))
        .collect();
    for (src, dst) in &spec.extra_ro_binds {
        for (what, text) in [("source", src), ("destination", dst)] {
            let path = Path::new(text);
            if !path.is_absolute() || absolute_by_text(path)?.as_os_str() != path.as_os_str() {
                return refused(format!(
                    "a read-only bind's {what} must be an absolute path with no `.`, `..` or doubled `/`: {text:?}"
                ));
            }
            for (name, folder) in &writable {
                if within(path, folder) {
                    return refused(format!(
                        "a read-only bind's {what} must not be inside {name}, where the fenced program can write: {text:?}"
                    ));
                }
            }
        }
        for (name, folder) in &writable {
            if within(folder, Path::new(dst)) {
                return refused(format!(
                    "a read-only bind must not land on or above {name}, which it would cover: {dst:?}"
                ));
            }
        }
    }
    spec.check_bwrap_place()?;
    if let Some(node) = &spec.node_bin {
        if !node.is_absolute() || absolute_by_text(node)?.as_os_str() != node.as_os_str() {
            return refused(format!(
                "the node program must be named by an absolute path with no `.`, `..` or doubled `/`: {node:?}"
            ));
        }
        for (name, folder) in &writable {
            if within(node, folder) {
                return refused(format!(
                    "the node program must not be inside {name}, where the fenced program can write: {node:?}"
                ));
            }
        }
    }
    if let Some(status) = &spec.status_file {
        if !status.is_absolute() || absolute_by_text(status)?.as_os_str() != status.as_os_str() {
            return refused(format!(
                "the status file must be named by an absolute path with no `.`, `..` or doubled `/`: {status:?}"
            ));
        }
        for (name, folder) in &writable {
            if within(status, folder) {
                return refused(format!(
                    "the status file must not be inside {name}, where the fenced program can write: {status:?}"
                ));
            }
        }
    }
    if let Some(relay) = &spec.relay {
        if relay.name.is_empty()
            || relay.name == "."
            || relay.name == ".."
            || relay.name.contains('/')
        {
            return refused(format!(
                "the relay socket's name must be a plain file name: {:?}",
                relay.name
            ));
        }
        let dir = validate_real_dir(&relay.dir, "sock_dir")?;
        for (name, folder) in &writable {
            if within(&dir, folder) || within(folder, &dir) {
                return refused(format!(
                    "sock_dir and {name} must not be inside one another: {} and {}",
                    dir.display(),
                    folder.display()
                ));
            }
        }
        let sock = dir.join(&relay.name);
        match std::fs::symlink_metadata(&sock) {
            Ok(meta) if meta.file_type().is_socket() => {}
            Ok(_) => {
                return refused(format!(
                    "the relay socket is not a socket: {}",
                    sock.display()
                ))
            }
            Err(e) => {
                return refused(format!(
                    "the relay socket is not there ({}): {e}",
                    sock.display()
                ))
            }
        }
    }
    Ok(Layout { work, login })
}

fn push(argv: &mut Vec<OsString>, items: &[&str]) {
    argv.extend(items.iter().map(OsString::from));
}

/// The argument list that starts `cmd` inside the fence `spec` describes: `systemd-run ... --` first when a scope
/// is asked for, then bubblewrap and its options, then the command. `fds` are the numbers of the descriptors the
/// list refers to; `caps` is what the bubblewrap in use offers. The list must be run from [`Spec::launch_dir`].
pub fn build_argv(
    spec: &Spec,
    cmd: &[OsString],
    fds: &Fds,
    caps: &Caps,
) -> Result<Vec<OsString>, Error> {
    if spec.socat_bridge && spec.relay.is_none() {
        return refused("the socat bridge needs a relay socket".to_string());
    }
    if spec.workroom_port && !spec.socat_bridge {
        return refused("the bridge's second port needs the bridge".to_string());
    }
    let bwrap = spec.bwrap_path();
    if !bwrap.is_absolute() {
        return refused(format!(
            "the bubblewrap to run must be named by an absolute path: {:?}",
            bwrap
        ));
    }
    let Layout { work, login } = check_layout(spec)?;
    let etc = fds.etc;

    let mut argv: Vec<OsString> = Vec::new();
    if let Some(scope) = &spec.scope {
        let unit = scope.unit.clone().unwrap_or_else(|| {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0);
            format!("workroom-fence-{}-{nanos:09}.scope", std::process::id())
        });
        push(&mut argv, &[SYSTEMD_RUN, "--user", "--scope", "--quiet"]);
        argv.push(format!("--unit={unit}").into());
        argv.push("-p".into());
        argv.push(format!("MemoryMax={}", scope.memory_max).into());
        push(&mut argv, &["-p", "MemorySwapMax=0", "-p"]);
        argv.push(format!("TasksMax={}", scope.tasks_max).into());
        for prop in &scope.extra_props {
            argv.push("-p".into());
            argv.push(prop.into());
        }
        argv.push("--".into());
    }

    argv.push(bwrap.into_os_string());
    argv.push("--unshare-all".into());
    if caps.disable_userns {
        // bubblewrap's manual: "This option requires --unshare-user" (--unshare-all only tries to unshare it).
        push(&mut argv, &["--unshare-user", "--disable-userns"]);
    }
    push(
        &mut argv,
        &["--die-with-parent", "--new-session", "--cap-drop", "ALL"],
    );
    if let (true, Some(status)) = (caps.json_status_fd, fds.status) {
        argv.push("--json-status-fd".into());
        argv.push(status.to_string().into());
    }
    push(
        &mut argv,
        &[
            "--tmpfs",
            "/",
            "--proc",
            "/proc",
            "--dev",
            "/dev",
            "--dir",
            "/tmp",
            "--chmod",
            "1777",
            "/tmp",
            "--dir",
            SANDBOX_HOME,
            "--chmod",
            "0700",
            SANDBOX_HOME,
            "--ro-bind",
            "/usr",
            "/usr",
            "--symlink",
            "usr/bin",
            "/bin",
            "--symlink",
            "usr/sbin",
            "/sbin",
            "--symlink",
            "usr/lib",
            "/lib",
        ],
    );
    // Where the loader is on 64-bit x86. Other machines have no such folder.
    if Path::new("/usr/lib64").is_dir() {
        push(&mut argv, &["--symlink", "usr/lib64", "/lib64"]);
    }
    push(&mut argv, &["--tmpfs", "/usr/local/bin"]);
    if let Some(node) = &spec.node_bin {
        argv.push("--ro-bind".into());
        argv.push(node.clone().into_os_string());
        argv.push("/usr/local/bin/node".into());
    }
    push(&mut argv, &["--remount-ro", "/usr/local/bin"]);
    if Path::new("/usr/bin/gh").exists() {
        push(&mut argv, &["--ro-bind", "/dev/null", "/usr/bin/gh"]);
    }
    push(
        &mut argv,
        &[
            "--dir",
            "/etc",
            "--ro-bind",
            "/etc/ld.so.cache",
            "/etc/ld.so.cache",
        ],
    );
    for (fd, dest) in [
        (etc.users, "/etc/passwd"),
        (etc.group, "/etc/group"),
        (etc.nsswitch, "/etc/nsswitch.conf"),
        (etc.hosts, "/etc/hosts"),
    ] {
        argv.push("--ro-bind-data".into());
        argv.push(fd.to_string().into());
        argv.push(dest.into());
    }

    if let Some(sock) = spec.relay.as_ref().map(|r| &r.name) {
        push(
            &mut argv,
            &[
                "--dir",
                "/run/workroom",
                "--chmod",
                "0700",
                "/run/workroom",
                "--bind",
            ],
        );
        argv.push(sock.into());
        argv.push(SANDBOX_EGRESS_SOCK.into());
    }

    bind_folder(&mut argv, caps, fds.work, &work, "work_copy")?;
    if spec.work_read_only {
        // The same bind, made read-only where it is mounted: the kernel refuses every write under it, whoever
        // the fenced program runs as. Nothing is mounted inside the work copy (the layout rules refuse it), so
        // no writable place is left under it.
        argv.push("--remount-ro".into());
        argv.push(work.clone().into_os_string());
    }
    argv.push("--chdir".into());
    argv.push(work.into_os_string());

    if let Some(login) = login {
        bind_folder(&mut argv, caps, fds.login, &login, "login_dir")?;
    }

    for (src, dst) in &spec.extra_ro_binds {
        argv.push("--ro-bind".into());
        argv.push(src.into());
        argv.push(dst.into());
    }

    push(
        &mut argv,
        &[
            "--clearenv",
            "--setenv",
            "PATH",
            "/usr/local/bin:/usr/bin:/bin",
            "--setenv",
            "HOME",
            SANDBOX_HOME,
            "--setenv",
            "TMPDIR",
            "/tmp",
            "--setenv",
            "LANG",
            "C.UTF-8",
            "--setenv",
            "LC_ALL",
            "C.UTF-8",
        ],
    );
    if spec.socat_bridge {
        for name in ["HTTP_PROXY", "http_proxy", "WORKROOM_PROXY_URL"] {
            push(&mut argv, &["--setenv", name, SANDBOX_PROXY_URL]);
        }
    }
    for (name, value) in &spec.env {
        argv.push("--setenv".into());
        argv.push(name.into());
        argv.push(value.into());
    }

    if spec.socat_bridge {
        let wrapper = if spec.workroom_port {
            SOCAT_WRAPPER_WORKROOM
        } else {
            SOCAT_WRAPPER
        };
        push(&mut argv, &["/bin/sh", "-c", wrapper, "_"]);
    }
    argv.extend(cmd.iter().cloned());
    Ok(argv)
}

/// Bind a writable folder at its own path: by its open handle where the bubblewrap in use can, by path otherwise.
fn bind_folder(
    argv: &mut Vec<OsString>,
    caps: &Caps,
    fd: Option<i32>,
    folder: &Path,
    label: &str,
) -> Result<(), Error> {
    match (caps.bind_fd, fd) {
        (true, Some(fd)) => {
            argv.push("--bind-fd".into());
            argv.push(fd.to_string().into());
        }
        (true, None) => {
            return refused(format!(
                "no open handle was given for {label}, and this bubblewrap binds folders by handle"
            ))
        }
        (false, _) => {
            argv.push("--bind".into());
            argv.push(folder.as_os_str().to_os_string());
        }
    }
    argv.push(folder.as_os_str().to_os_string());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    /// A bubblewrap's help text as far as the fence reads it: the needed options, and the three
    /// optional ones as the caller wants them.
    fn help(optional: &[&str]) -> String {
        NEEDED
            .iter()
            .chain(optional.iter())
            .map(|o| format!("    {o} ARG          what it does\n"))
            .collect()
    }

    fn fds() -> Fds {
        Fds {
            etc: EtcNumbers {
                users: 10,
                group: 11,
                nsswitch: 12,
                hosts: 13,
            },
            work: Some(20),
            login: Some(21),
            status: None,
        }
    }

    /// Runs a bridge wrapper the way the fence does (`sh -c WRAPPER _ COMMAND...`), with `socat` replaced by `fake`,
    /// and says the exit code, stderr, and whether the command ran.
    fn wrapper_with_socat(wrapper: &str, name: &str, fake: &str) -> (Option<i32>, String, bool) {
        let base = scratch(name);
        let bin = base.join("bin");
        std::fs::create_dir(&bin).expect("a bin folder");
        script(&bin.join("socat"), fake);
        let ran = base.join("ran");
        let out = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                wrapper,
                "_",
                "/bin/sh",
                "-c",
                &format!("touch '{}'", ran.display()),
            ])
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .output()
            .expect("the wrapper runs");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
            ran.exists(),
        )
    }

    #[test]
    fn a_bridge_that_does_not_start_stops_the_run_and_says_why() {
        for (wrapper, name) in [
            (SOCAT_WRAPPER, "bridge-ends"),
            (SOCAT_WRAPPER_WORKROOM, "bridge-ends-2"),
        ] {
            let (code, err, ran) = wrapper_with_socat(wrapper, name, "exit 42");
            assert_eq!(code, Some(70), "{err}");
            assert!(!ran, "the command must not run without its bridge");
            assert!(
                err.contains("the network bridge did not start (socat ended with 42)"),
                "{err}"
            );
        }
    }

    #[test]
    fn a_bridge_that_never_answers_stops_the_run_after_a_second() {
        // The listener stays up but the port never answers: every probe (`-u ...`) fails.
        let fake = "case \"$1\" in -u) exit 1 ;; *) exec sleep 3 ;; esac";
        let (code, err, ran) = wrapper_with_socat(SOCAT_WRAPPER, "bridge-silent", fake);
        assert_eq!(code, Some(70), "{err}");
        assert!(!ran, "the command must not run without its bridge");
        assert!(
            err.contains("did not answer on 127.0.0.1:8080 within a second"),
            "{err}"
        );
    }

    #[test]
    fn a_bridge_that_answers_runs_the_command() {
        let fake = "case \"$1\" in -u) exit 0 ;; *) exec sleep 3 ;; esac";
        let (code, err, ran) = wrapper_with_socat(SOCAT_WRAPPER_WORKROOM, "bridge-up", fake);
        assert_eq!(code, Some(0), "{err}");
        assert!(ran, "the command runs once its bridge answers");
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fence-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        std::fs::canonicalize(&dir).expect("its real path")
    }

    /// A program at `path` that can be run at once: `body` behind `#!/bin/sh`, mode 0755. It is written by a child
    /// process. A file this process had open for writing can still be open in a child that another test's thread
    /// forked at that moment, and running the file then fails with "Text file busy".
    fn script(path: &Path, body: &str) {
        use std::io::Write;
        let mut writer = Command::new("/bin/sh")
            .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
            .arg(path)
            .stdin(Stdio::piped())
            .spawn()
            .expect("a shell");
        let mut input = writer.stdin.take().expect("its input");
        input
            .write_all(format!("#!/bin/sh\n{body}").as_bytes())
            .expect("written");
        drop(input);
        assert!(writer.wait().expect("ended").success(), "not written");
    }

    fn spec(work: &Path) -> Spec {
        Spec {
            work_copy: work.to_path_buf(),
            node_bin: Some("/opt/node".into()),
            ..Spec::default()
        }
    }

    fn list(spec: &Spec, cmd: &[&str], fds: &Fds, caps: &Caps) -> Result<Vec<String>, Error> {
        let cmd: Vec<OsString> = cmd.iter().map(OsString::from).collect();
        build_argv(spec, &cmd, fds, caps).map(|argv| {
            argv.iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        })
    }

    fn why(result: Result<Vec<String>, Error>) -> String {
        result.expect_err("a refusal").to_string()
    }

    #[test]
    fn the_profile_shares_nothing_and_ends_with_the_command() {
        let work = scratch("plain");
        let argv = list(&spec(&work), &["/bin/true"], &fds(), &Caps::default()).expect("a list");
        assert_eq!(
            argv[0], DEFAULT_BWRAP,
            "the program is named by absolute path"
        );
        for flag in [
            "--unshare-all",
            "--die-with-parent",
            "--new-session",
            "--clearenv",
        ] {
            assert!(argv.contains(&flag.to_string()), "{flag} is missing");
        }
        assert!(
            !argv.iter().any(|a| a == "--share-net"),
            "the network must not be shared"
        );
        assert!(
            !argv.iter().any(|a| a == SANDBOX_EGRESS_SOCK),
            "no relay was asked for"
        );
        assert_eq!(argv.last().map(String::as_str), Some("/bin/true"));
        let at = argv
            .iter()
            .position(|a| a == "/etc/passwd")
            .expect("the passwd bind");
        assert_eq!(&argv[at - 2..at], ["--ro-bind-data", "10"]);
    }

    #[test]
    fn a_work_copy_asked_read_only_is_remounted_so_right_after_its_bind() {
        let work = scratch("read-only");
        let shown = work.to_string_lossy().into_owned();
        let remounts = |argv: &[String]| -> Vec<String> {
            argv.windows(2)
                .filter(|w| w[0] == "--remount-ro")
                .map(|w| w[1].clone())
                .collect()
        };
        let plain = list(&spec(&work), &["/bin/true"], &fds(), &Caps::default()).expect("a list");
        assert!(
            !remounts(&plain).contains(&shown),
            "a work copy is writable unless the request says otherwise"
        );
        let asked = Spec {
            work_read_only: true,
            ..spec(&work)
        };
        for caps in [
            Caps::default(),
            Caps {
                bind_fd: true,
                ..Caps::default()
            },
        ] {
            let argv = list(&asked, &["/bin/true"], &fds(), &caps).expect("a list");
            assert!(remounts(&argv).contains(&shown), "{argv:?}");
            let bound = argv
                .iter()
                .position(|a| a == "--bind" || a == "--bind-fd")
                .expect("the work copy's bind");
            assert_eq!(
                &argv[bound + 3..bound + 5],
                ["--remount-ro".to_string(), shown.clone()],
                "the remount follows the work copy's own bind: {argv:?}"
            );
        }
        assert!(asked
            .to_options()
            .contains(&std::ffi::OsString::from("--work-read-only")));
    }

    #[test]
    fn the_node_program_is_named_in_the_request_and_obeys_the_bind_rules() {
        let work = scratch("node");
        let caps = Caps::default();
        // Named: bound read-only at its place.
        let argv = list(&spec(&work), &["/bin/true"], &fds(), &caps).expect("a list");
        let at = argv
            .iter()
            .position(|a| a == "/usr/local/bin/node")
            .expect("the node bind");
        assert_eq!(&argv[at - 2..at], ["--ro-bind", "/opt/node"]);
        // Not named: none is bound, and none is looked for (the place itself stays hidden and read-only).
        let none = Spec {
            node_bin: None,
            ..spec(&work)
        };
        let argv = list(&none, &["/bin/true"], &fds(), &caps).expect("a list");
        assert!(!argv.iter().any(|a| a == "/usr/local/bin/node"), "{argv:?}");
        let at = argv
            .iter()
            .position(|a| a == "--remount-ro")
            .expect("the remount");
        assert_eq!(argv[at + 1], "/usr/local/bin");
        assert_eq!(&argv[at - 2..at], ["--tmpfs", "/usr/local/bin"]);
        // A name the fenced program could put a file of its own behind is refused.
        for (bad, words) in [
            ("node", "absolute path"),
            ("bin/node", "absolute path"),
            ("/opt/../opt/node", "absolute path"),
            (
                &format!("{}/node", work.display()) as &str,
                "must not be inside work_copy",
            ),
            (
                &format!("{}/tools/node", work.display()) as &str,
                "must not be inside work_copy",
            ),
        ] {
            let asked = Spec {
                node_bin: Some(bad.into()),
                ..spec(&work)
            };
            let said = why(list(&asked, &["/bin/true"], &fds(), &caps));
            assert!(
                said.contains("the node program") && said.contains(words),
                "{bad}: {said}"
            );
        }
        let _ = std::fs::remove_dir_all(&work);
    }

    #[test]
    fn the_node_program_is_a_real_file_that_can_be_run() {
        let base = scratch("node-file");
        let real = base.join("node");
        std::fs::write(&real, "#!/bin/sh\n").expect("a file");
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o755)).expect("mode");
        check_node(&real).expect("a plain file that can be run, by its real path");
        let link = base.join("node-link");
        std::os::unix::fs::symlink(&real, &link).expect("a link");
        let said = check_node(&link).expect_err("a link").to_string();
        assert!(said.contains("not a plain file"), "{said}");
        let through = base.join("dir-link");
        std::os::unix::fs::symlink(&base, &through).expect("a link");
        let said = check_node(&through.join("node"))
            .expect_err("a link in the path")
            .to_string();
        assert!(said.contains("by its real path"), "{said}");
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o644)).expect("mode");
        assert!(check_node(&real).is_err(), "a file that cannot be run");
        assert!(check_node(&base).is_err(), "a folder");
        assert!(check_node(&base.join("missing")).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_bubblewrap_where_the_fenced_program_can_write_is_refused_before_it_is_asked() {
        let base = scratch("bwrap-place");
        let (work, login, apart) = (base.join("work"), base.join("login"), base.join("apart"));
        for dir in [&work, &login, &apart] {
            std::fs::create_dir(dir).expect("a folder");
        }
        let writable = [work.as_path(), login.as_path()];
        // Inside the work copy or the login folder, whether or not the file is there yet.
        for inside in [
            work.join("bwrap"),
            work.join("bin/bwrap"),
            login.join("bwrap"),
        ] {
            let said = check_bwrap_place(&inside, &writable)
                .expect_err("refused")
                .to_string();
            assert!(
                said.contains("where the fenced program can write"),
                "{said}"
            );
        }
        // A link that stands elsewhere and leads back in.
        std::fs::write(work.join("bwrap"), "#!/bin/sh\n").expect("a file");
        std::os::unix::fs::symlink(work.join("bwrap"), apart.join("bwrap")).expect("a link");
        let said = check_bwrap_place(&apart.join("bwrap"), &writable)
            .expect_err("refused")
            .to_string();
        assert!(
            said.contains("where the fenced program can write"),
            "{said}"
        );
        // Control: a file that is elsewhere, and the default one.
        std::fs::write(apart.join("own"), "#!/bin/sh\n").expect("a file");
        check_bwrap_place(&apart.join("own"), &writable)
            .expect("elsewhere is not refused by this rule");
        check_bwrap_place(Path::new(DEFAULT_BWRAP), &writable).expect("the default");
        // The request's own check uses its work copy and its login folder.
        let mut s = spec(&work);
        s.bwrap = Some(work.join("bwrap"));
        assert!(s.check_bwrap_place().is_err());
        s.bwrap = Some(apart.join("own"));
        s.check_bwrap_place().expect("elsewhere");
        // Asking is where the program would be run: a file in the work copy that leaves a mark when run is
        // refused by `read` and leaves none, through its own name and through the link.
        let mark = base.join("ran");
        script(
            &work.join("bwrap"),
            &format!("echo ran > {}\n", mark.display()),
        );
        for named in [work.join("bwrap"), apart.join("bwrap")] {
            let said = Caps::read(&named, &writable)
                .expect_err("refused")
                .to_string();
            assert!(
                said.contains("where the fenced program can write"),
                "{said}"
            );
            assert!(!mark.exists(), "{} was run", named.display());
        }
        // Control: asked with no folder to keep clear of, the same file is run (and is no bubblewrap).
        assert!(Caps::read(&work.join("bwrap"), &[]).is_err());
        assert!(mark.exists(), "the control did not run the file");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_folder_named_untidily_is_judged_as_the_folder_the_fence_uses() {
        // `missing/..` and `a-file/..` lead the kernel nowhere. Tidied by text, as the fence tidies a folder's
        // name, each spelling below is the work copy or the login folder. Judged as written, the first two
        // would let a program inside the folder through.
        let base = scratch("untidy");
        let (work, login, apart) = (base.join("work"), base.join("login"), base.join("apart"));
        std::fs::write(base.join("a-file"), "").expect("a file");
        let mark = base.join("ran");
        let leaves_a_mark = format!("echo ran > {}\n", mark.display());
        for dir in [&work, &login, &apart] {
            std::fs::create_dir(dir).expect("a folder");
            script(&dir.join("bwrap"), &leaves_a_mark);
        }
        for through in ["missing/..", "a-file/..", "apart/..", "."] {
            let (work_named, login_named) = (
                base.join(through).join("work"),
                base.join(through).join("login"),
            );
            // Asking is where the program would be run: it is refused and leaves no mark.
            for (inside, named) in [(&work, &work_named), (&login, &login_named)] {
                let said = Caps::read(&inside.join("bwrap"), &[named.as_path()])
                    .expect_err("refused")
                    .to_string();
                assert!(
                    said.contains("where the fenced program can write"),
                    "{}: {said}",
                    named.display()
                );
                assert!(
                    !mark.exists(),
                    "the file was run, with its folder named {}",
                    named.display()
                );
            }
            // The request's own check, which the layout rules apply before a fence is built.
            let mut s = spec(&work_named);
            s.login_dir = Some(login_named);
            for inside in [&work, &login] {
                s.bwrap = Some(inside.join("bwrap"));
                assert!(s.check_bwrap_place().is_err(), "{through}");
            }
            // The launcher starts in the folder the rules judged, not where the name leads the kernel.
            assert_eq!(s.launch_dir().expect("tidied"), work, "{through}");
            s.relay = Some(Relay {
                dir: base.join(through).join("apart"),
                name: "relay.sock".into(),
            });
            assert_eq!(s.launch_dir().expect("tidied"), apart, "{through}");
        }
        // Control: under the same untidy names a file outside those folders is run when asked (and is no
        // bubblewrap), so the mark can appear.
        let (work_named, login_named) =
            (base.join("missing/../work"), base.join("missing/../login"));
        let folders = [work_named.as_path(), login_named.as_path()];
        assert!(Caps::read(&apart.join("bwrap"), &folders).is_err());
        assert!(mark.exists(), "the control did not run its file");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_folder_name_with_two_readings_keeps_a_program_out_of_both() {
        // `x` is a link to `q/r`, so `x/../work` is `work` by its text (the fence's reading) and `q/work` to the
        // kernel. A program in either is refused and is not run; the words say which reading it was.
        let base = scratch("two-readings");
        let (work, other, apart) = (base.join("work"), base.join("q/work"), base.join("apart"));
        std::fs::create_dir_all(base.join("q/r")).expect("folders");
        std::os::unix::fs::symlink(base.join("q/r"), base.join("x")).expect("a link");
        let mark = base.join("ran");
        let leaves_a_mark = format!("echo ran > {}\n", mark.display());
        for dir in [&work, &other, &apart] {
            std::fs::create_dir(dir).expect("a folder");
            script(&dir.join("bwrap"), &leaves_a_mark);
        }
        let named = base.join("x/../work");
        assert_eq!(
            std::fs::canonicalize(&named).expect("it leads somewhere"),
            other
        );
        for (inside, words) in [
            (&work, "where the fenced program can write"),
            (&other, "leads as it is written"),
        ] {
            let said = Caps::read(&inside.join("bwrap"), &[named.as_path()])
                .expect_err("refused")
                .to_string();
            assert!(said.contains(words), "{}: {said}", inside.display());
            assert!(!mark.exists(), "the file in {} was run", inside.display());
        }
        // Control: a file in neither folder is run when asked under the same name (and is no bubblewrap).
        assert!(Caps::read(&apart.join("bwrap"), &[named.as_path()]).is_err());
        assert!(mark.exists(), "the control did not run its file");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_tidy_absolute_name_has_no_dots_and_no_doubled_or_trailing_slash() {
        for tidy in ["/", "/a", "/a/b c/.d", "/a/..b"] {
            assert!(is_tidy_absolute(Path::new(tidy)), "{tidy}");
        }
        for not in [
            "", "a", "a/b", "./a", "../a", "/a/", "/a//b", "/a/./b", "/a/../b", "/a/b/..", "/a/b/.",
        ] {
            assert!(!is_tidy_absolute(Path::new(not)), "{not}");
        }
    }

    #[test]
    fn a_program_named_through_a_link_is_refused_wherever_the_link_leads_now() {
        let base = scratch("program-link");
        let (work, login, apart) = (base.join("work"), base.join("login"), base.join("apart"));
        for dir in [&work, &login, &apart] {
            std::fs::create_dir(dir).expect("a folder");
        }
        let writable = [work.as_path(), login.as_path()];
        let real_path = "must be named by its real path";
        // A link that stands outside the folders and leads to the real program, also outside.
        std::os::unix::fs::symlink(DEFAULT_BWRAP, apart.join("bwrap")).expect("a link");
        let said = check_bwrap_place(&apart.join("bwrap"), &writable)
            .expect_err("refused")
            .to_string();
        assert!(said.contains(real_path), "{said}");
        // The path passes through the login folder by a link, and for
        // now leads out of it again to the real program. A fenced program could change where it leads between
        // this check and a later run. `read` refuses it and does not run it: if it were run, the real
        // bubblewrap would answer and `read` would not fail.
        std::os::unix::fs::symlink("/usr/bin", login.join("sub")).expect("a link");
        std::os::unix::fs::symlink(login.join("sub"), apart.join("l")).expect("a link");
        let through = apart.join("l/bwrap");
        assert_eq!(
            std::fs::canonicalize(&through).expect("it leads somewhere"),
            Path::new(DEFAULT_BWRAP)
        );
        let said = Caps::read(&through, &writable)
            .expect_err("refused")
            .to_string();
        assert!(said.contains(real_path), "{said}");
        // Dots in a path are no real path either.
        std::fs::write(apart.join("own"), "#!/bin/sh\n").expect("a file");
        let dotted = apart.join("../apart/own");
        let said = check_bwrap_place(&dotted, &writable)
            .expect_err("refused")
            .to_string();
        assert!(said.contains(real_path), "{said}");
        // A program that is not there is refused by this rule, in the words the callers' tests know.
        let said = check_bwrap_place(&apart.join("not-there"), &writable)
            .expect_err("refused")
            .to_string();
        assert!(said.contains("cannot be run"), "{said}");
        // Control: the same programs by their real paths, and with no folder given the rule on links holds too.
        check_bwrap_place(&apart.join("own"), &writable).expect("a real path elsewhere");
        check_bwrap_place(Path::new(DEFAULT_BWRAP), &writable).expect("the default");
        assert!(check_bwrap_place(&apart.join("bwrap"), &[]).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_bubblewrap_named_without_a_folder_is_not_asked_anything() {
        // A bare name would be found through PATH. Whatever `bwrap` there is on this machine's PATH, the answer
        // is the refusal, and it is given before any program is run.
        for bare in ["bwrap", "bin/bwrap", "./bwrap"] {
            let said = Caps::read(Path::new(bare), &[])
                .expect_err("refused")
                .to_string();
            assert!(
                said.contains("must be named by an absolute path"),
                "{bare}: {said}"
            );
            assert!(describe(Path::new(bare), &[]).is_err());
        }
    }

    #[test]
    fn the_help_text_decides_what_is_used_and_a_bubblewrap_too_old_is_refused() {
        assert_eq!(Caps::from_help(&help(&[])), Ok(Caps::default()));
        assert_eq!(
            Caps::from_help(&help(&["--bind-fd", "--json-status-fd"])),
            Ok(Caps {
                bind_fd: true,
                disable_userns: false,
                json_status_fd: true
            })
        );
        // An option that is only mentioned inside another line's text is not listed.
        let mention = format!("{}    --other     see also --disable-userns\n", help(&[]));
        assert_eq!(
            Caps::from_help(&mention).map(|c| c.disable_userns),
            Ok(false)
        );
        let old: String = help(&[])
            .lines()
            .filter(|l| !l.contains("--clearenv") && !l.contains("--chmod"))
            .map(|l| format!("{l}\n"))
            .collect();
        assert_eq!(Caps::from_help(&old), Err(vec!["--chmod", "--clearenv"]));
        assert!(Caps::from_help("this is not bubblewrap").is_err());
        assert_eq!(
            Caps::from_names("bind-fd,disable-userns").expect("names"),
            Caps {
                bind_fd: true,
                disable_userns: true,
                json_status_fd: false
            }
        );
        assert!(Caps::from_names("bind-fd,everything").is_err());
        let gone = Caps::read(Path::new("/nonexistent/bwrap"), &[]).expect_err("no such program");
        assert!(gone.to_string().contains("cannot be run"), "got: {gone}");
    }

    #[test]
    fn folders_are_bound_by_handle_where_bubblewrap_can_and_by_path_where_it_cannot() {
        let base = scratch("bind");
        let (work, login) = (base.join("work"), base.join("login"));
        std::fs::create_dir(&work).expect("a folder");
        std::fs::create_dir(&login).expect("a folder");
        let mut s = spec(&work);
        s.login_dir = Some(login.clone());
        let (w, l) = (
            work.to_string_lossy().into_owned(),
            login.to_string_lossy().into_owned(),
        );
        let by_path = list(&s, &["/bin/true"], &fds(), &Caps::default()).expect("a list");
        assert!(by_path
            .windows(3)
            .any(|x| x == ["--bind", w.as_str(), w.as_str()]));
        assert!(by_path
            .windows(3)
            .any(|x| x == ["--bind", l.as_str(), l.as_str()]));
        assert!(!by_path.iter().any(|a| a == "--bind-fd"));
        let can = Caps {
            bind_fd: true,
            ..Caps::default()
        };
        let by_handle = list(&s, &["/bin/true"], &fds(), &can).expect("a list");
        assert!(by_handle
            .windows(3)
            .any(|x| x == ["--bind-fd", "20", w.as_str()]));
        assert!(by_handle
            .windows(3)
            .any(|x| x == ["--bind-fd", "21", l.as_str()]));
        assert!(
            !by_handle.windows(2).any(|x| x == ["--bind", w.as_str()]),
            "the work copy is not also bound by path"
        );
        let no_handle = Fds {
            work: None,
            ..fds()
        };
        assert!(why(list(&s, &["/bin/true"], &no_handle, &can)).contains("no open handle"));
    }

    #[test]
    fn user_namespaces_are_forbidden_and_the_status_recorded_where_bubblewrap_can() {
        let work = scratch("caps");
        let all = Caps {
            bind_fd: true,
            disable_userns: true,
            json_status_fd: true,
        };
        let with_status = Fds {
            status: Some(22),
            ..fds()
        };
        let argv = list(&spec(&work), &["/bin/true"], &with_status, &all).expect("a list");
        assert_eq!(
            &argv[1..4],
            ["--unshare-all", "--unshare-user", "--disable-userns"]
        );
        assert!(argv.windows(2).any(|x| x == ["--json-status-fd", "22"]));
        let none =
            list(&spec(&work), &["/bin/true"], &with_status, &Caps::default()).expect("a list");
        assert!(!none
            .iter()
            .any(|a| a == "--disable-userns" || a == "--json-status-fd"));
        let no_file = list(&spec(&work), &["/bin/true"], &fds(), &all).expect("a list");
        assert!(
            !no_file.iter().any(|a| a == "--json-status-fd"),
            "no status file was given"
        );
    }

    #[test]
    fn a_work_copy_reached_through_a_link_is_refused() {
        let base = scratch("link");
        let real = base.join("real");
        std::fs::create_dir(&real).expect("a folder");
        let link = base.join("link");
        std::os::unix::fs::symlink(&real, &link).expect("a link");
        let err = why(list(&spec(&link), &["/bin/true"], &fds(), &Caps::default()));
        assert!(err.contains("must not be a symlink"), "got: {err}");
        let through = link.join("..").join("link");
        let err = validate_real_dir(&through, "work_copy").expect_err("still a link");
        assert!(err.to_string().contains("symlink"), "got: {err}");
        let missing = validate_real_dir(&base.join("nope"), "work_copy").expect_err("missing");
        assert!(
            missing.to_string().contains("does not exist"),
            "got: {missing}"
        );
        assert!(
            open_checked_dir(&link, "work_copy").is_err(),
            "nor is it opened"
        );
        assert!(open_checked_dir(&real, "work_copy").is_ok());
    }

    #[test]
    fn nothing_is_bound_from_or_onto_a_place_the_fenced_program_can_write() {
        let base = scratch("layout");
        let work = base.join("work");
        std::fs::create_dir_all(work.join("login")).expect("folders");
        std::fs::create_dir(base.join("login")).expect("a folder");
        let w = work.to_string_lossy().into_owned();
        let none = Caps::default();
        let refusal = |change: &dyn Fn(&mut Spec)| {
            let mut s = spec(&work);
            change(&mut s);
            why(list(&s, &["/bin/true"], &fds(), &none))
        };
        assert!(refusal(&|s| s.login_dir = Some(work.join("login"))).contains("inside one another"));
        assert!(refusal(&|s| {
            s.work_copy = work.join("login");
            s.login_dir = Some(work.clone())
        })
        .contains("inside one another"));
        assert!(refusal(&|s| s.login_dir = Some(work.clone())).contains("inside one another"));
        assert!(
            refusal(&|s| s.extra_ro_binds = vec![("/opt/x".into(), format!("{w}/tools"))])
                .contains("destination must not be inside work_copy")
        );
        assert!(
            refusal(&|s| s.extra_ro_binds = vec![(format!("{w}/x"), "/opt/x".into())])
                .contains("source must not be inside work_copy")
        );
        assert!(refusal(&|s| {
            s.login_dir = Some(base.join("login"));
            s.extra_ro_binds = vec![(format!("{}/login/x", base.display()), "/opt/x".into())]
        })
        .contains("source must not be inside login_dir"));
        assert!(refusal(
            &|s| s.extra_ro_binds = vec![("/opt/x".into(), base.to_string_lossy().into_owned())]
        )
        .contains("on or above work_copy"));
        for untidy in ["opt/x", "/opt/../x", "/opt//x", "/opt/x/", "/opt/./x"] {
            assert!(
                refusal(&|s| s.extra_ro_binds = vec![("/opt/x".into(), untidy.into())])
                    .contains("absolute path with no"),
                "{untidy}"
            );
        }
        let mut fine = spec(&work);
        fine.login_dir = Some(base.join("login"));
        fine.extra_ro_binds = vec![("/opt/tool".into(), "/opt/tool".into())];
        assert!(list(&fine, &["/bin/true"], &fds(), &none).is_ok());
        assert!(refusal(&|s| s.status_file = Some(work.join("status")))
            .contains("status file must not be inside work_copy"));
        assert!(refusal(&|s| s.status_file = Some("status".into()))
            .contains("status file must be named by an absolute path"));
        let mut elsewhere = spec(&work);
        elsewhere.bwrap = Some("bwrap".into());
        assert!(why(list(&elsewhere, &["/bin/true"], &fds(), &none)).contains("absolute path"));
    }

    #[test]
    fn the_relay_socket_must_be_a_socket_with_a_plain_name_outside_the_writable_folders() {
        let base = scratch("relay");
        let (work, socks) = (base.join("work"), base.join("s"));
        std::fs::create_dir_all(work.join("s")).expect("folders");
        std::fs::create_dir(&socks).expect("a folder");
        let _listener = UnixListener::bind(socks.join("relay.sock")).expect("a socket");
        let _inner = UnixListener::bind(work.join("s").join("relay.sock")).expect("a socket");
        std::fs::write(socks.join("file"), b"x").expect("a file");
        std::os::unix::fs::symlink(socks.join("relay.sock"), socks.join("link")).expect("a link");
        let none = Caps::default();
        let with = |dir: &Path, name: &str| {
            let mut s = spec(&work);
            s.relay = Some(Relay {
                dir: dir.to_path_buf(),
                name: name.into(),
            });
            list(&s, &["/bin/true"], &fds(), &none)
        };
        let ok = with(&socks, "relay.sock").expect("a list");
        assert!(ok
            .windows(3)
            .any(|x| x == ["--bind", "relay.sock", SANDBOX_EGRESS_SOCK]));
        for name in [
            "",
            ".",
            "..",
            "a/relay.sock",
            "../s/relay.sock",
            "/etc/passwd",
        ] {
            assert!(
                why(with(&socks, name)).contains("plain file name"),
                "{name:?}"
            );
        }
        assert!(why(with(&socks, "missing.sock")).contains("is not there"));
        assert!(why(with(&socks, "file")).contains("is not a socket"));
        assert!(
            why(with(&socks, "link")).contains("is not a socket"),
            "a link to a socket is not one"
        );
        assert!(why(with(&work.join("s"), "relay.sock")).contains("inside one another"));
        assert!(
            why(with(&base, "relay.sock")).contains("inside one another"),
            "above the work copy"
        );
    }

    #[test]
    fn the_bridge_needs_a_relay_and_wraps_the_command() {
        let base = scratch("bridge");
        let (work, socks) = (base.join("work"), base.join("s"));
        std::fs::create_dir(&work).expect("a folder");
        std::fs::create_dir(&socks).expect("a folder");
        let _listener = UnixListener::bind(socks.join("relay.sock")).expect("a socket");
        let mut s = spec(&work);
        s.socat_bridge = true;
        assert!(list(&s, &["/bin/true"], &fds(), &Caps::default()).is_err());
        s.relay = Some(Relay {
            dir: socks.clone(),
            name: "relay.sock".into(),
        });
        assert_eq!(s.launch_dir().expect("tidied"), socks);
        let argv = list(&s, &["node", "agent.js"], &fds(), &Caps::default()).expect("a list");
        let n = argv.len();
        assert_eq!(&argv[n - 6..n - 4], ["/bin/sh", "-c"]);
        assert_eq!(&argv[n - 3..], ["_", "node", "agent.js"]);
        assert!(argv
            .windows(3)
            .any(|w| w == ["--setenv", "HTTP_PROXY", SANDBOX_PROXY_URL]));
        // The second port is listened on only when it is asked for.
        assert_eq!(argv[n - 4], SOCAT_WRAPPER);
        assert!(!argv[n - 4].contains("8081"));
        s.workroom_port = true;
        let argv = list(&s, &["node", "agent.js"], &fds(), &Caps::default()).expect("a list");
        assert_eq!(argv[n - 4], SOCAT_WRAPPER_WORKROOM);
        assert!(argv[n - 4].contains("TCP-LISTEN:8081,bind=127.0.0.1"));
        s.socat_bridge = false;
        assert!(
            why(list(&s, &["/bin/true"], &fds(), &Caps::default())).contains("needs the bridge")
        );
    }

    #[test]
    fn a_scope_comes_first_with_its_limits() {
        let work = scratch("scope");
        let mut s = spec(&work);
        s.scope = Some(Scope {
            unit: Some("workroom-test.scope".into()),
            ..Scope::default()
        });
        assert_eq!(s.launch_dir().expect("tidied"), work);
        let argv = list(&s, &["/bin/true"], &fds(), &Caps::default()).expect("a list");
        assert_eq!(
            &argv[..12],
            [
                SYSTEMD_RUN,
                "--user",
                "--scope",
                "--quiet",
                "--unit=workroom-test.scope",
                "-p",
                "MemoryMax=512M",
                "-p",
                "MemorySwapMax=0",
                "-p",
                "TasksMax=128",
                "--"
            ]
        );
        assert_eq!(argv[12], DEFAULT_BWRAP);
    }
}
