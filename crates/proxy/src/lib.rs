//! The one way out of a fenced session to the network: a proxy on the session's unix socket that passes
//! `CONNECT host:port` for listed places and refuses everything else. The fenced agent reaches it through the
//! fence's bridge at 127.0.0.1:8080; the fence itself has no network. The bytes inside a tunnel are the agent
//! program's own TLS: this proxy does not read them and adds nothing to them.
//!
//! A session can have one more way out, a model server ([`Proxy::start_with_server`]): the one place a local-model
//! account's program is pointed at, when that server speaks plain HTTP, which a tunnel-only proxy cannot carry (a
//! program asked to reach `http://` through a proxy sends the whole address to the proxy and no `CONNECT`). With one
//! set, a connection that opens with a plain request to this proxy itself (`POST /v1/messages HTTP/1.1`, a path and
//! no host) is joined to that server, whatever the request says: the fenced program names no place, so it cannot
//! choose another. A request that names a place (`GET http://other/`) is refused as before. Nothing is added to or
//! taken from what passes, the `Host` line included, and the connection is counted under the server's name like a
//! tunnel. The server's name is joined to an address as a listed name is: never to one of this machine's own unless
//! the name is an address or `localhost` ([`is_inner`]). Without a model server set, such a request is refused as it
//! always was.
//!
//! The third way out is a place with a key ([`Proxy::start_keyed`], [`Keyed`]): the one provider or gateway a key
//! account's program is pointed at. The fenced program speaks plain HTTP to this proxy, with a placeholder for a
//! token; this proxy opens the TLS connection to the place itself, checks its certificate against the machine's
//! certificate authorities ([`tls_config`]), and rewrites the head of each request: `Host` names the place, the
//! key's header is set, and every header the program sent that could carry a credential is taken out. The key is
//! read outside the fence at each connection and never passes into it.
//!
//! - Here, and only here, this proxy reads what passes: the head of each request, and as much of a body as says
//!   where it ends. A request whose framing could be read two ways (two lengths, a length and `chunked`, `chunked`
//!   on HTTP/1.0, a folded header line, a header's name with `_`, a chunk's line with a carriage return, a NUL or a
//!   space in it, a trailer after the last chunk) is refused, and so are `TRACE`, which asks a server to send the
//!   request's headers back, and `CONNECT`. `Upgrade` is taken out: every request on the connection must pass the
//!   rewriting.
//! - An answer goes back as its bytes arrive, each read written on at once: a stream of events is not held back.
//! - What this is not: a limit on what the key is used for. The fenced program can send that one place any request
//!   the key allows. And a place that sends a request's headers back in its answer would show the key: this proxy
//!   does not read answers.
//!
//! The fourth is no way out at all: Workroom's own path ([`LOCAL_PATH`], [`Proxy::start_local`]). A plain request to
//! this proxy itself whose path starts with `/.workroom/` is answered by a function of the program that started the
//! proxy (Workroom's message tools, `engine::messages`), and goes to no place: not to the model server, not to a
//! listed place. The proxy is the session's own, so whoever calls that path is the session's agent: the function is
//! given the request and nothing the program could choose about who it is.
//!
//! - Only `GET`, `POST` and `DELETE`, a body with a length and no `Transfer-Encoding` (at most [`MAX_LOCAL_BODY`]),
//!   and a head as short as any other. Anything else on the path is refused, and never passed on.
//! - A connection that asked for the path stays on it: each later request on it must ask for the path too, or the
//!   connection is closed. A connection joined to a model server is never read again, so the path is reached on a
//!   connection of its own (the fence's second port, `fence::bwrap::SANDBOX_WORKROOM_URL`).
//! - Without a function set, the path is refused like any other plain request.
//!
//! - The list is compared as text, name and port together. A listed name is looked up outside the fence, at each request.
//! - A listed name is never joined to an address of this machine, a link-local one (a cloud's metadata service) or a
//!   multicast one ([`is_inner`]), whatever DNS says it is: only a listed address, or `localhost`, reaches those. A
//!   page on this machine trusts this user's programs, and this proxy is one.
//! - Every refusal is counted. The fenced program chooses the names it asks for, so the number of names kept is
//!   limited ([`MAX_PLACES`]), and so are the length of a request and the number of open tunnels.
//! - What this is not: a check of what is sent. A fenced program can send anything it can read to a listed place.
//! - The socket file is made in a folder that must already be this user's alone.
//! - Dropping the [`Proxy`] ends the listening. A tunnel that is open ends when one of its two sides closes it, so stop
//!   the session too.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::Duration;

// The parts of the crate, whose items are named as the crate's own.
mod keyed;
pub use keyed::*;
mod local;
pub use local::*;

const MAX_HEAD: usize = 8192;
/// The longest line of a chunked body: a chunk's size, or a trailer.
const MAX_CHUNK_LINE: usize = 4096;
const MAX_TUNNELS: usize = 64;
/// How many different places are counted by name; the rest are counted together under [`OTHER_PLACES`].
pub const MAX_PLACES: usize = 256;
pub const OTHER_PLACES: &str = "(other places)";
const NOT_A_TUNNEL: &str = "(not a tunnel request)";
const TOO_MANY: &str = "(too many tunnels)";

/// Read a list of allowed places, `host:port,host:port`. A host is letters, digits, dots and dashes only.
pub fn parse_places(text: &str) -> Result<Vec<(String, u16)>, String> {
    let mut out = Vec::new();
    for item in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (host, port) = item
            .rsplit_once(':')
            .ok_or(format!("an allowed place is host:port (got {item:?})"))?;
        let port = match port.parse::<u16>() {
            Ok(port) if port != 0 => port,
            _ => return Err(format!("not a port number in {item:?}")),
        };
        if !host_is_plain(host) {
            return Err(format!("not a plain host name in {item:?}"));
        }
        out.push((host.to_ascii_lowercase(), port));
    }
    Ok(out)
}

fn host_is_plain(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && !host.starts_with(['.', '-'])
}

/// The one place a session's plain requests go, when it has one.
enum Way {
    /// A model server that speaks plain HTTP and wants no key: joined as it is.
    Plain(String, u16),
    Keyed(Keyed),
}

/// How often each place was asked for: (passed, refused).
type Counts = Arc<Mutex<BTreeMap<String, (u64, u64)>>>;

pub struct Proxy {
    stop: Arc<AtomicBool>,
    path: PathBuf,
    /// The socket file this proxy made (device, inode). Another proxy may be started at the same path before
    /// this one ends (a session's next sandbox, while the turn that ran in the last one is still ending); the file
    /// at the path is then that proxy's, and this one leaves it.
    made: Option<(u64, u64)>,
    counts: Counts,
    /// The places a tunnel may go to. It only grows ([`Proxy::allow_also`]); each connection reads it once, when
    /// it is taken.
    allow: Arc<RwLock<Vec<(String, u16)>>>,
}

/// The device and inode of the file at `path`, without following a link.
fn file_id(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path)
        .ok()
        .map(|m| (m.dev(), m.ino()))
}

/// What the first line of a proxy request asks for.
#[derive(Debug, PartialEq, Eq)]
enum Ask {
    Connect(String, u16),
    Other(String),
}

/// Is this the first line of a plain request to this proxy itself: a method, a path that starts with `/` and names no
/// place, and HTTP/1.x? Only such a request goes to a session's model server.
fn asks_this_place(line: &str) -> bool {
    let mut words = line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (words.next(), words.next(), words.next(), words.next())
    else {
        return false;
    };
    !method.is_empty()
        && method.len() <= 16
        && method.bytes().all(|b| b.is_ascii_uppercase())
        && method != "CONNECT"
        && target.starts_with('/')
        && !target.starts_with("//")
        && target.bytes().all(|b| b.is_ascii_graphic())
        && version.starts_with("HTTP/1.")
}

/// Read the request line. Only `CONNECT host:port HTTP/1.x` with a plain host name is a tunnel request.
fn parse_request_line(line: &str) -> Ask {
    let mut words = line.split(' ');
    let (method, target, version) = (words.next(), words.next(), words.next());
    let (Some(method), Some(target), Some(version)) = (method, target, version) else {
        return Ask::Other("not a request line".into());
    };
    if words.next().is_some() || !version.starts_with("HTTP/1.") {
        return Ask::Other("not a request line".into());
    }
    if method != "CONNECT" {
        return Ask::Other(format!("{method} is not CONNECT"));
    }
    let Some((host, port)) = target.rsplit_once(':') else {
        return Ask::Other("the target is not host:port".into());
    };
    match port.parse::<u16>() {
        Ok(port) if port != 0 && host_is_plain(host) => {
            Ask::Connect(host.to_ascii_lowercase(), port)
        }
        _ => Ask::Other("the target is not a plain host and a port".into()),
    }
}

fn refuse(mut conn: &UnixStream, code: &str, why: &str) {
    let body = format!("workroom: {why}\n");
    let _ = conn.write_all(
        format!(
            "HTTP/1.1 {code}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    );
}

fn pump(mut from: impl Read, mut to: impl Write) {
    let mut buf = [0u8; 16384];
    loop {
        match from.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if to.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
        }
    }
}

/// Whether an address is this machine's own, or one a machine reaches without a router: loopback, "every address",
/// link-local (where clouds answer metadata requests, 169.254.169.254), multicast and broadcast. A listed *name* that
/// resolves to one of these is refused ([`reach_listed`]): a page on this machine, Workroom's own among them, trusts a
/// connection from this user's programs, and the proxy is one.
pub fn is_inner(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(a) => {
            a.is_loopback()
                || a.is_unspecified()
                || a.is_link_local()
                || a.is_multicast()
                || a.is_broadcast()
                || a.octets()[0] == 0
                // Alibaba Cloud's metadata service, in the shared address space rather than link-local.
                || a.octets() == [100, 100, 100, 200]
        }
        // An IPv4 address written in the old "compatible" form (::a.b.c.d), as the IPv4 address it names.
        IpAddr::V6(a) if a.segments()[..6] == [0; 6] && !a.is_loopback() && !a.is_unspecified() => {
            let [.., hi, lo] = a.segments();
            is_inner(IpAddr::V4(std::net::Ipv4Addr::from(
                (u32::from(hi) << 16) | u32::from(lo),
            )))
        }
        IpAddr::V6(a) => {
            a.is_loopback()
                || a.is_unspecified()
                || a.is_multicast()
                || (a.segments()[0] & 0xffc0) == 0xfe80
                // Clouds' metadata services on IPv6: Amazon's (fd00:ec2::254) and Google's (fd20:ce::254).
                || a.segments() == [0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254]
                || a.segments() == [0xfd20, 0x00ce, 0, 0, 0, 0, 0, 0x0254]
        }
    }
}

/// Whether an address is one of this machine's own, on any of its interfaces (its address on the local network, a
/// container bridge's): the kernel lets a socket be bound only to an address of its own. A service of this machine
/// that listens on every address is reached on those as on 127.0.0.1.
pub fn is_this_machine(ip: IpAddr) -> bool {
    std::net::UdpSocket::bind(SocketAddr::new(ip, 0)).is_ok()
}

/// Whether a listed host says by itself that `ip`, one of its addresses, is meant: an address written out, or a
/// loopback address of `localhost` and its subdomains. Only so is a host reached on an [`is_inner`] address; a person
/// who lists one chose it. A `localhost` name says "loopback" and nothing more: a resolver that answers one with a
/// link-local or a network address of this machine is not followed.
fn names_itself(host: &str, ip: IpAddr) -> bool {
    if host.parse::<IpAddr>().is_ok() {
        return true;
    }
    (host == "localhost" || host.ends_with(".localhost")) && ip.to_canonical().is_loopback()
}

/// Why a listed place is not reached, or the connection to it, by each address its name has in turn: a name that
/// does not say it is this machine ([`names_itself`]) is never joined to an [`is_inner`] address. A name's addresses come from DNS, which the
/// person does not hold: a listed domain that starts to resolve to 127.0.0.1 must not open a tunnel to this machine.
fn reach_listed(host: &str, port: u16) -> Result<TcpStream, String> {
    let place = format!("{host}:{port}");
    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|_| format!("{place} could not be reached"))?
        .collect();
    usable(host, port, &addrs)?
        .into_iter()
        .find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(15)).ok())
        .ok_or(format!("{place} could not be reached"))
}

/// The addresses of a listed `host` that [`reach_listed`] may join: those it names itself ([`names_itself`]), and
/// those that are not [`is_inner`]. Refused when the name has addresses and every one is inner.
fn usable(host: &str, port: u16, addrs: &[SocketAddr]) -> Result<Vec<SocketAddr>, String> {
    let kept: Vec<SocketAddr> = addrs
        .iter()
        .copied()
        .filter(|a| names_itself(host, a.ip()) || !(is_inner(a.ip()) || is_this_machine(a.ip())))
        .collect();
    match addrs.first() {
        Some(first) if kept.is_empty() => Err(format!(
            "refused: {host}:{port} resolves to an address of this machine or a link-local one ({}); list the \
             address itself if that is meant",
            first.ip()
        )),
        _ => Ok(kept),
    }
}

/// Pass bytes both ways between the fenced side and the far side until one of them closes.
fn join(conn: UnixStream, far: TcpStream) {
    let (Ok(conn_up), Ok(far_down)) = (conn.try_clone(), far.try_clone()) else {
        return;
    };
    let up = std::thread::spawn(move || {
        pump(&conn_up, &far_down);
        let _ = far_down.shutdown(Shutdown::Write);
    });
    pump(&far, &conn);
    let _ = conn.shutdown(Shutdown::Write);
    let _ = up.join();
}

fn serve_one(
    conn: UnixStream,
    allow: &[(String, u16)],
    server: Option<&Way>,
    local: Option<&Local>,
    counts: &Counts,
) {
    let _ = conn.set_read_timeout(Some(Duration::from_secs(10)));
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    // One byte at a time: nothing after the head may be taken from the stream before the tunnel is up.
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= MAX_HEAD {
            count(counts, NOT_A_TUNNEL, false);
            return refuse(
                &conn,
                "431 Request Header Fields Too Large",
                "the request head is too long",
            );
        }
        match (&conn).read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            _ => return,
        }
    }
    let text = String::from_utf8_lossy(&head);
    let line = text.split("\r\n").next().unwrap_or_default();
    if local_path_of(line).is_some() {
        return match local {
            Some(local) => serve_local(conn, head, local, counts),
            None => {
                count(counts, LOCAL_PLACE, false);
                refuse(&conn, "404 Not Found", "this session has no Workroom tools")
            }
        };
    }
    let (host, port) = match parse_request_line(line) {
        Ask::Connect(host, port) => (host, port),
        Ask::Other(_) if server.is_some() && asks_this_place(line) => {
            let (host, port) = match server {
                Some(Way::Plain(host, port)) => (host, port),
                Some(Way::Keyed(keyed)) => return serve_keyed(conn, &head, keyed, counts),
                None => return,
            };
            let place = format!("{host}:{port}");
            // The same rule as a listed place: a name is never joined to an address of this machine. Workroom's page
            // trusts this user's programs, and a name whose DNS answer turned to 127.0.0.1 would reach it.
            let mut far = match reach_listed(host, *port) {
                Ok(far) => far,
                Err(why) => {
                    count(counts, &place, false);
                    return if why.starts_with("refused") {
                        refuse(
                            &conn,
                            "403 Forbidden",
                            &format!(
                                "refused: the model server's name {host} resolves to an address of this machine or a \
                                 link-local one; write the address itself in the account's base_url if that is meant"
                            ),
                        )
                    } else {
                        refuse(
                            &conn,
                            "502 Bad Gateway",
                            &format!("the model server {place} could not be reached"),
                        )
                    };
                }
            };
            // The head goes on as it was read: nothing in it chose the place, and nothing is added to it.
            if far.write_all(&head).is_err() {
                count(counts, &place, false);
                return refuse(
                    &conn,
                    "502 Bad Gateway",
                    &format!("the model server {place} closed the connection"),
                );
            }
            count(counts, &place, true);
            let _ = conn.set_read_timeout(None);
            return join(conn, far);
        }
        Ask::Other(why) => {
            count(counts, NOT_A_TUNNEL, false);
            return refuse(
                &conn,
                "403 Forbidden",
                &format!("refused: {why}; only CONNECT to a listed place passes"),
            );
        }
    };
    let place = format!("{host}:{port}");
    if !allow.iter().any(|(h, p)| *h == host && *p == port) {
        count(counts, &place, false);
        return refuse(
            &conn,
            "403 Forbidden",
            &format!("refused: {place} is not on this session's list"),
        );
    }
    let far = match reach_listed(&host, port) {
        Ok(far) => far,
        Err(why) => {
            // Allowed, but nothing passed: it is counted with the refusals so "passed" means a tunnel that opened.
            count(counts, &place, false);
            let code = if why.starts_with("refused") {
                "403 Forbidden"
            } else {
                "502 Bad Gateway"
            };
            return refuse(&conn, code, &why);
        }
    };
    count(counts, &place, true);
    let _ = conn.set_read_timeout(None);
    if (&conn)
        .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
        .is_err()
    {
        return;
    }
    join(conn, far);
}

/// A lock that a thread which panicked while holding it does not poison for the others: what it guards is still
/// used, as everywhere in Workroom (`engine::lock`).
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn count(counts: &Counts, place: &str, passed: bool) {
    let mut c = lock(counts);
    let place = if c.len() >= MAX_PLACES && !c.contains_key(place) {
        OTHER_PLACES
    } else {
        place
    };
    let entry = c.entry(place.to_string()).or_insert((0, 0));
    if passed {
        entry.0 += 1;
    } else {
        entry.1 += 1;
    }
}

impl Proxy {
    /// Listen on `sock` (a new socket file, for this user alone) and pass tunnels to the listed places only.
    pub fn start(sock: &Path, allow: Vec<(String, u16)>) -> std::io::Result<Proxy> {
        Proxy::start_with_server(sock, allow, None)
    }

    /// The same, with the session's model server when it has one: a plain request to the proxy itself is joined to
    /// that one place. It is not on the list of tunnels unless the list names it too.
    pub fn start_with_server(
        sock: &Path,
        allow: Vec<(String, u16)>,
        server: Option<(String, u16)>,
    ) -> std::io::Result<Proxy> {
        Proxy::start_way(
            sock,
            allow,
            server.map(|(host, port)| Way::Plain(host, port)),
        )
    }

    /// The same, with the session's place with a key: a plain request to the proxy itself goes there over TLS
    /// that this proxy speaks, with the key's header set and the program's own credentials taken out. It is not
    /// on the list of tunnels unless the list names it too, and a key account's list does not.
    pub fn start_keyed(
        sock: &Path,
        allow: Vec<(String, u16)>,
        keyed: Keyed,
    ) -> std::io::Result<Proxy> {
        Proxy::start_way(sock, allow, Some(Way::Keyed(keyed)))
    }

    /// Any of the above, with Workroom's own path answered by `local` ([`LOCAL_PATH`]) when it is given.
    pub fn start_local(
        sock: &Path,
        allow: Vec<(String, u16)>,
        server: Option<(String, u16)>,
        keyed: Option<Keyed>,
        local: Option<Local>,
    ) -> std::io::Result<Proxy> {
        let way = match keyed {
            Some(keyed) => Some(Way::Keyed(keyed)),
            None => server.map(|(host, port)| Way::Plain(host, port)),
        };
        Proxy::start_way_local(sock, allow, way, local)
    }

    fn start_way(
        sock: &Path,
        allow: Vec<(String, u16)>,
        server: Option<Way>,
    ) -> std::io::Result<Proxy> {
        Proxy::start_way_local(sock, allow, server, None)
    }

    fn start_way_local(
        sock: &Path,
        allow: Vec<(String, u16)>,
        server: Option<Way>,
        local: Option<Local>,
    ) -> std::io::Result<Proxy> {
        let _ = std::fs::remove_file(sock);
        let listener = UnixListener::bind(sock)?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(sock, std::fs::Permissions::from_mode(0o600))?;
        let made = file_id(sock);
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let counts: Counts = Arc::new(Mutex::new(BTreeMap::new()));
        let (stop2, counts2) = (stop.clone(), counts.clone());
        let allow = Arc::new(RwLock::new(allow));
        let allowed = allow.clone();
        let server = Arc::new(server);
        let local = Arc::new(local);
        let open = Arc::new(AtomicUsize::new(0));
        std::thread::spawn(move || {
            while !stop2.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((conn, _)) => {
                        let _ = conn.set_nonblocking(false);
                        if open.load(Ordering::Relaxed) >= MAX_TUNNELS {
                            count(&counts2, TOO_MANY, false);
                            refuse(
                                &conn,
                                "503 Service Unavailable",
                                "too many tunnels are open",
                            );
                            continue;
                        }
                        let allow = allow.read().unwrap_or_else(|e| e.into_inner()).clone();
                        let (counts, open) = (counts2.clone(), open.clone());
                        let (server, local) = (server.clone(), local.clone());
                        open.fetch_add(1, Ordering::Relaxed);
                        std::thread::spawn(move || {
                            serve_one(
                                conn,
                                &allow,
                                server.as_ref().as_ref(),
                                local.as_ref().as_ref(),
                                &counts,
                            );
                            open.fetch_sub(1, Ordering::Relaxed);
                        });
                    }
                    // Nothing is waiting, or one connection could not be taken (it is gone, or this process has too
                    // many files open). Neither ends the proxy: the session would lose its network without a word.
                    Err(_) => std::thread::sleep(Duration::from_millis(50)),
                }
            }
        });
        Ok(Proxy {
            stop,
            path: sock.to_path_buf(),
            made,
            counts,
            allow: allowed,
        })
    }

    /// More places a tunnel may go to, from the next connection on: a place that is known only once the program
    /// in the sandbox has said what it takes (a remote tool of an agent that speaks ACP). Nothing is ever taken
    /// off the list here; a narrower list is a new proxy.
    pub fn allow_also(&self, places: &[(String, u16)]) {
        let mut allow = self.allow.write().unwrap_or_else(|e| e.into_inner());
        for place in places {
            if !allow.contains(place) {
                allow.push(place.clone());
            }
        }
    }

    /// The counts so far: for each place, how many requests passed and how many were refused.
    pub fn summary(&self) -> BTreeMap<String, (u64, u64)> {
        lock(&self.counts).clone()
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Only the socket this proxy made: a file put at the path since then belongs to whoever put it there.
        if self.made.is_some() && file_id(&self.path) == self.made {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests;
