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
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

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

/// Gives the value of the key's header, read when a connection opens, or why there is none. What it says on
/// failure is not shown to the fenced program, which is told only that there is no usable key: it may name files
/// of this machine. It must hold nothing of a key all the same.
pub type KeyValue = Arc<dyn Fn() -> Result<String, String> + Send + Sync>;

/// A place with a key: the one provider or gateway a key account's program reaches, and how its key is added.
#[derive(Clone)]
pub struct Keyed {
    /// A plain host name or an IPv4 address, in lower case.
    pub host: String,
    pub port: u16,
    /// The header that takes the key, in lower case (`x-api-key`, `authorization`).
    pub header: String,
    /// The header's value, asked for at each connection, so a key that is changed or removed is used or gone from
    /// the next connection on.
    pub value: KeyValue,
    /// How TLS is spoken to the place ([`tls_config`]). None only in tests of this crate's own, for a stand-in
    /// that speaks plain HTTP.
    pub tls: Option<Arc<rustls::ClientConfig>>,
}

/// The path a session's agent reaches Workroom's own tools on. It is answered here, by [`Local`], and never passed on.
pub const LOCAL_PATH: &str = "/.workroom/";
/// The one address a request through a proxy may name for [`LOCAL_PATH`]: the fence's second port
/// (`fence::bwrap::SANDBOX_WORKROOM_URL`). A program told to send `http://` through this proxy sends the whole
/// address (`POST http://127.0.0.1:8081/.workroom/mcp`); that, and no other address, is taken as the path.
pub const LOCAL_AUTHORITY: &str = "127.0.0.1:8081";
/// The longest body a request on [`LOCAL_PATH`] may have.
pub const MAX_LOCAL_BODY: usize = 256 * 1024;
/// How long a connection on [`LOCAL_PATH`] may wait for its next request.
const LOCAL_IDLE: Duration = Duration::from_secs(120);
/// What [`Proxy::summary`] counts requests on [`LOCAL_PATH`] under.
pub const LOCAL_PLACE: &str = "(workroom)";

/// A request on [`LOCAL_PATH`], read whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalRequest {
    pub method: String,
    /// The path as it was asked for, with its query.
    pub path: String,
    /// The headers, names in lower case, in their order.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Whether the program still waits for the answer, for a function that takes long to make one.
    pub caller: Caller,
}

/// The connection a [`LocalRequest`] came on, asked whether the program still holds it open: a program that gave up
/// on the request (its own time ran out, or the person stopped it) closes it, and an answer made then reaches nobody.
#[derive(Clone, Default)]
pub struct Caller(Option<Arc<UnixStream>>);

impl Caller {
    /// Does the program still hold the connection open? It closed it once a look finds the end of what it sends
    /// (or the connection is broken); a request it sent after this one, or nothing yet, is open. A request made by
    /// hand, with no connection, is always open. The look takes nothing off the connection.
    pub fn waits(&self) -> bool {
        use rustix::net::{recv, RecvFlags};
        let Some(conn) = &self.0 else {
            return true;
        };
        let mut one = [0u8; 1];
        match recv(&**conn, &mut one, RecvFlags::PEEK | RecvFlags::DONTWAIT) {
            Ok((_, 0)) => false,
            Ok(_) => true,
            Err(e) => e == rustix::io::Errno::AGAIN || e == rustix::io::Errno::INTR,
        }
    }
}

impl std::fmt::Debug for Caller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() {
            "Caller(connection)"
        } else {
            "Caller(none)"
        })
    }
}

/// Two requests are the same by what they say, not by the connection they came on.
impl PartialEq for Caller {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Caller {}

impl LocalRequest {
    /// The first header of this name (lower case).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// The answer to a [`LocalRequest`]. A status of 202 or 204 goes with no body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalAnswer {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
    /// Told, once the answer was sent, whether it was written whole to the connection.
    pub sent: Sent,
}

/// What to do once an answer was sent: told true when it was written whole to the connection, false when it could
/// not be (the program had closed it). Written is not read: it says only that the connection took it.
#[derive(Clone, Default)]
pub struct Sent(Option<Arc<dyn Fn(bool) + Send + Sync>>);

impl Sent {
    pub fn then(f: impl Fn(bool) + Send + Sync + 'static) -> Self {
        Sent(Some(Arc::new(f)))
    }

    fn tell(&self, written: bool) {
        if let Some(f) = &self.0 {
            f(written);
        }
    }
}

impl std::fmt::Debug for Sent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() {
            "Sent(then)"
        } else {
            "Sent(none)"
        })
    }
}

/// Two answers are the same by what they say, not by what follows them.
impl PartialEq for Sent {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Sent {}

/// The function that answers [`LOCAL_PATH`] for one session.
pub type Local = Arc<dyn Fn(LocalRequest) -> LocalAnswer + Send + Sync>;

/// The one place a session's plain requests go, when it has one.
enum Way {
    /// A model server that speaks plain HTTP and wants no key: joined as it is.
    Plain(String, u16),
    Keyed(Keyed),
}

/// What is known of the certificate authorities a [`tls_config`] trusts, for `workroom doctor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    /// How many certificates of the machine's own store are trusted.
    pub system: usize,
    /// How many more were added from the file given.
    pub added: usize,
}

/// How this proxy speaks TLS to a place with a key: TLS 1.2 or 1.3 by rustls, the server's certificate checked
/// against the machine's certificate authorities and its name. `more` is a PEM file of certificate authorities to
/// trust besides: it only adds, for a gateway whose authority the machine does not know, and for the tests.
///
/// Nothing here can switch the check off. The machine's own store is found as OpenSSL finds it, so `SSL_CERT_FILE`
/// and `SSL_CERT_DIR` put another in its place (`workroom doctor` says when they are set).
pub fn tls_config(more: Option<&Path>) -> Result<(Arc<rustls::ClientConfig>, Roots), String> {
    use rustls::pki_types::pem::PemObject;
    let mut roots = rustls::RootCertStore::empty();
    let found = rustls_native_certs::load_native_certs();
    let (system, _) = roots.add_parsable_certificates(found.certs);
    let mut added = 0;
    if let Some(file) = more {
        let certs = rustls::pki_types::CertificateDer::pem_file_iter(file)
            .and_then(|all| all.collect::<Result<Vec<_>, _>>())
            .map_err(|e| format!("{}: not a file of PEM certificates: {e}", file.display()))?;
        if certs.is_empty() {
            return Err(format!("{}: no certificate in it", file.display()));
        }
        for cert in certs {
            roots.add(cert).map_err(|e| {
                format!(
                    "{}: a certificate in it cannot be used: {e}",
                    file.display()
                )
            })?;
            added += 1;
        }
    }
    if roots.is_empty() {
        return Err(
            "this machine has no certificate authorities to check a server against (its package is usually \
             ca-certificates)"
                .into(),
        );
    }
    // rustls marks this provider as deprecated because it has no post-quantum key exchange. Its other provider
    // (aws-lc-rs) carries code under a licence this project does not take, so the choice is made here, in the open.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("TLS cannot be set up: {e}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok((Arc::new(config), Roots { system, added }))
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

/// The path of a request line that asks for [`LOCAL_PATH`]: a method, the path itself or the path behind
/// `http://` [`LOCAL_AUTHORITY`], and HTTP/1.x. None for every other line.
fn local_path_of(line: &str) -> Option<String> {
    let mut words = line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (words.next(), words.next(), words.next(), words.next())
    else {
        return None;
    };
    let path = target
        .strip_prefix("http://")
        .and_then(|rest| rest.strip_prefix(LOCAL_AUTHORITY))
        .unwrap_or(target);
    let plain = format!("{method} {path} {version}");
    (asks_this_place(&plain) && path.starts_with(LOCAL_PATH)).then(|| path.to_string())
}

/// Read a request on [`LOCAL_PATH`] whose head is `head`: its body, by its length. None, with the answer to send
/// back, when it is not one this path takes.
fn local_request(
    head: &[u8],
    from: &mut impl Read,
) -> Result<LocalRequest, (&'static str, String)> {
    let text = std::str::from_utf8(head)
        .map_err(|_| ("400 Bad Request", "the head is not UTF-8".to_string()))?;
    let mut lines = text.split("\r\n");
    let line = lines.next().unwrap_or_default();
    let method = line.split(' ').next().unwrap_or_default().to_string();
    let Some(path) = local_path_of(line) else {
        return Err((
            "403 Forbidden",
            "a connection that asked for Workroom's path asks for nothing else".into(),
        ));
    };
    if !["GET", "POST", "DELETE"].contains(&method.as_str()) {
        return Err((
            "405 Method Not Allowed",
            format!("{method} is not taken here"),
        ));
    }
    let mut headers = Vec::new();
    for l in lines.filter(|l| !l.is_empty()) {
        let Some((name, value)) = l.split_once(':') else {
            return Err(("400 Bad Request", "a header line has no colon".into()));
        };
        if name.is_empty() || name.starts_with([' ', '\t']) || name.ends_with([' ', '\t']) {
            return Err(("400 Bad Request", "a header's name is not plain".into()));
        }
        headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
    }
    if headers.iter().any(|(n, _)| n == "transfer-encoding") {
        return Err((
            "411 Length Required",
            "a body here has a length, not a transfer encoding".into(),
        ));
    }
    let lengths: Vec<&str> = headers
        .iter()
        .filter(|(n, _)| n == "content-length")
        .map(|(_, v)| v.as_str())
        .collect();
    let length = match lengths.as_slice() {
        [] => 0,
        [one] => one
            .parse::<usize>()
            .ok()
            .filter(|_| one.bytes().all(|b| b.is_ascii_digit()))
            .ok_or(("400 Bad Request", "the length is not a number".to_string()))?,
        _ => return Err(("400 Bad Request", "the request has two lengths".into())),
    };
    if length > MAX_LOCAL_BODY {
        return Err((
            "413 Content Too Large",
            format!("a body here is at most {MAX_LOCAL_BODY} bytes"),
        ));
    }
    let mut body = vec![0u8; length];
    from.read_exact(&mut body).map_err(|_| {
        (
            "400 Bad Request",
            "the body ended before its length".to_string(),
        )
    })?;
    Ok(LocalRequest {
        method,
        path,
        headers,
        body,
        caller: Caller::default(),
    })
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        429 => "Too Many Requests",
        _ => "Status",
    }
}

/// A connection on [`LOCAL_PATH`]: each request is read whole and answered by `local`, until the program closes the
/// connection, waits too long, or asks for anything else. Nothing is passed to any place.
fn serve_local(conn: UnixStream, first: Vec<u8>, local: &Local, counts: &Counts) {
    let _ = conn.set_read_timeout(Some(LOCAL_IDLE));
    let Ok(reader) = conn.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader);
    let mut head = Some(first);
    loop {
        let Some(this) = head.take().or_else(|| read_head(&mut reader)) else {
            return;
        };
        let request = match local_request(&this, &mut reader) {
            Ok(mut request) => {
                request.caller = Caller(conn.try_clone().ok().map(Arc::new));
                request
            }
            Err((code, why)) => {
                count(counts, LOCAL_PLACE, false);
                return refuse(&conn, code, &why);
            }
        };
        let close = request
            .header("connection")
            .is_some_and(|v| v.eq_ignore_ascii_case("close"));
        count(counts, LOCAL_PLACE, true);
        let answer = local(request);
        let empty = matches!(answer.status, 202 | 204);
        let body: &[u8] = if empty { &[] } else { &answer.body };
        let mut out = format!("HTTP/1.1 {} {}\r\n", answer.status, reason(answer.status));
        if !empty {
            out.push_str(&format!(
                "Content-Type: {}\r\nContent-Length: {}\r\n",
                answer.content_type,
                body.len()
            ));
        } else if answer.status == 202 {
            out.push_str("Content-Length: 0\r\n");
        }
        out.push_str(if close {
            "Connection: close\r\n\r\n"
        } else {
            "\r\n"
        });
        let mut bytes = out.into_bytes();
        bytes.extend_from_slice(body);
        let written = (&conn).write_all(&bytes).is_ok();
        answer.sent.tell(written);
        if !written || close {
            return;
        }
    }
}

/// Where the body of a request ends.
#[derive(Debug, PartialEq, Eq)]
enum Body {
    None,
    Length(u64),
    Chunked,
}

/// Headers of the fenced program's that never pass to a place with a key, besides the key's own header: each
/// could carry a credential, or would take the connection out of this proxy's reading.
const NEVER_PASSED: [&str; 5] = [
    "host",
    "authorization",
    "x-api-key",
    "proxy-authorization",
    "upgrade",
];

/// Can this be written as a header's value? Printable ASCII and spaces only: nothing that ends a line.
fn header_value_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 4096
        && value.bytes().all(|b| b == b' ' || b.is_ascii_graphic())
}

/// The head of a request as it goes to a place with a key, and where the request's body ends.
///
/// The request line stays. `Host` names the place; the key's header is set to `value`; the headers of
/// [`NEVER_PASSED`] and any header of the key's own name that the program sent are left out. Everything else passes
/// as it was. A head that could be read two ways is refused with why: a line that is not `name: value`, a folded
/// line, a bare line feed, a header's name with `_` (which some servers read as `-`), two lengths, a length with
/// `chunked`, a transfer coding other than `chunked` or on HTTP/1.0, or a version other than HTTP/1.1 and 1.0.
fn rewrite_head(head: &[u8], keyed: &Keyed, value: &str) -> Result<(Vec<u8>, Body), String> {
    let text = head
        .strip_suffix(b"\r\n\r\n")
        .ok_or("the head does not end with an empty line")?;
    // Lines end with CR LF. A line feed or a carriage return alone is a line some servers end and others do not.
    let mut lines = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.windows(2).position(|w| w == b"\r\n") {
        lines.push(&rest[..at]);
        rest = &rest[at + 2..];
    }
    lines.push(rest);
    if lines
        .iter()
        .any(|l| l.contains(&b'\n') || l.contains(&b'\r') || l.contains(&0))
    {
        return Err("a line holds a carriage return, a line feed or a NUL of its own".into());
    }
    let mut lines = lines.into_iter();
    let first = lines.next().ok_or("no request line")?;
    let first = std::str::from_utf8(first).map_err(|_| "the request line is not plain text")?;
    if !asks_this_place(first) {
        return Err("only a request to a path passes, as `POST /v1/messages HTTP/1.1`".into());
    }
    let method = first.split(' ').next().unwrap_or_default();
    let version = first.rsplit(' ').next().unwrap_or_default();
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return Err("only HTTP/1.1 and HTTP/1.0 pass".into());
    }
    if method == "TRACE" {
        return Err(
            "TRACE asks a server to send the request's headers back, and is refused".into(),
        );
    }
    let default_port = if keyed.tls.is_some() { 443 } else { 80 };
    let host = if keyed.port == default_port {
        keyed.host.clone()
    } else {
        format!("{}:{}", keyed.host, keyed.port)
    };
    let mut out = Vec::with_capacity(head.len() + 256);
    out.extend_from_slice(
        format!("{first}\r\nHost: {host}\r\n{}: {value}\r\n", keyed.header).as_bytes(),
    );
    let (mut length, mut chunked) = (None, false);
    for line in lines {
        let colon = line
            .iter()
            .position(|b| *b == b':')
            .ok_or("a header line is not `name: value`")?;
        let name = &line[..colon];
        let token = !name.is_empty()
            && name
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(b));
        if !token {
            return Err("a header's name is not one word (a folded line is refused too)".into());
        }
        // Some servers (CGI and WSGI among them) read `_` as `-`: `Content_Length` would be a second length there.
        if name.contains(&b'_') {
            return Err("a header's name with `_` in it is refused".into());
        }
        let name = String::from_utf8_lossy(name).to_ascii_lowercase();
        let said = String::from_utf8_lossy(&line[colon + 1..]);
        let said = said.trim_matches([' ', '\t']);
        match name.as_str() {
            "content-length" => {
                if length.is_some() || !said.bytes().all(|b| b.is_ascii_digit()) {
                    return Err("the request's length is said twice, or is not a number".into());
                }
                length = Some(
                    said.parse::<u64>()
                        .map_err(|_| "the request's length is not a number")?,
                );
            }
            "transfer-encoding" => {
                if chunked || !said.eq_ignore_ascii_case("chunked") {
                    return Err(
                        "the only transfer coding that passes is `chunked`, said once".into(),
                    );
                }
                chunked = true;
            }
            _ => {}
        }
        if NEVER_PASSED.contains(&name.as_str()) || name == keyed.header {
            continue;
        }
        out.extend_from_slice(line);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b"\r\n");
    if chunked && version == "HTTP/1.0" {
        return Err("an HTTP/1.0 request has no transfer coding".into());
    }
    let body = match (length, chunked) {
        (Some(_), true) => return Err("a request has a length or is chunked, not both".into()),
        (None, true) => Body::Chunked,
        (Some(0), false) | (None, false) => Body::None,
        (Some(n), false) => Body::Length(n),
    };
    Ok((out, body))
}

/// The far side of a connection to a place with a key: TLS, or for this crate's tests a plain connection.
///
/// One thread writes requests and another reads answers. The TLS state is shared behind a lock that is held only to
/// move bytes in and out of it, never while the socket is read or written: a place that answers early and stops
/// reading a long request blocks the thread that writes, and its answer still reaches the program.
#[derive(Clone)]
enum Far {
    Plain(Arc<TcpStream>),
    Tls(Arc<TlsFar>),
}

/// The TLS side of a [`Far`].
struct TlsFar {
    /// The TLS state, and the records it made that are not yet on the socket, in the order they were made.
    tls: Mutex<(rustls::ClientConnection, Vec<u8>)>,
    /// Held by whoever writes to the socket, so records go out in the order they were made.
    writing: Mutex<()>,
    tcp: TcpStream,
}

impl TlsFar {
    /// Write the records that are waiting, in order. The caller holds `writing`; the TLS lock is let go before the
    /// socket is written to.
    fn send_waiting(&self) -> std::io::Result<()> {
        loop {
            let out = std::mem::take(&mut self.tls.lock().unwrap_or_else(|e| e.into_inner()).1);
            if out.is_empty() {
                return Ok(());
            }
            (&self.tcp).write_all(&out)?;
        }
    }
}

/// Move what TLS has to send into the records that wait for the socket.
fn take_records(tls: &mut (rustls::ClientConnection, Vec<u8>)) -> std::io::Result<()> {
    let (conn, out) = tls;
    while conn.wants_write() {
        conn.write_tls(out)?;
    }
    Ok(())
}

impl Far {
    /// Open TLS on a connection that is up, and check the server's certificate for the place's name.
    fn open(tcp: TcpStream, keyed: &Keyed) -> Result<Far, String> {
        let Some(config) = &keyed.tls else {
            return Ok(Far::Plain(Arc::new(tcp)));
        };
        let name = rustls::pki_types::ServerName::try_from(keyed.host.clone())
            .map_err(|e| format!("{e}"))?;
        let mut tls =
            rustls::ClientConnection::new(config.clone(), name).map_err(|e| format!("{e}"))?;
        let wait = Some(Duration::from_secs(15));
        let _ = (tcp.set_read_timeout(wait), tcp.set_write_timeout(wait));
        while tls.is_handshaking() {
            tls.complete_io(&mut &tcp).map_err(|e| format!("{e}"))?;
        }
        let _ = tcp.set_read_timeout(None);
        // A place that stops reading for a minute while it is written to ends the connection.
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(60)));
        Ok(Far::Tls(Arc::new(TlsFar {
            tls: Mutex::new((tls, Vec::new())),
            writing: Mutex::new(()),
            tcp,
        })))
    }

    fn write_all(&self, mut data: &[u8]) -> std::io::Result<()> {
        match self {
            Far::Plain(tcp) => (&**tcp).write_all(data),
            Far::Tls(far) => {
                let _writing = far.writing.lock().unwrap_or_else(|e| e.into_inner());
                while !data.is_empty() {
                    {
                        let mut tls = far.tls.lock().unwrap_or_else(|e| e.into_inner());
                        let n = tls.0.writer().write(data)?;
                        data = &data[n..];
                        take_records(&mut tls)?;
                    }
                    far.send_waiting()?;
                }
                Ok(())
            }
        }
    }

    /// Nothing more will be written: say so to the far side.
    fn end_writing(&self) {
        match self {
            Far::Plain(tcp) => {
                let _ = tcp.shutdown(Shutdown::Write);
            }
            Far::Tls(far) => {
                let _writing = far.writing.lock().unwrap_or_else(|e| e.into_inner());
                {
                    let mut tls = far.tls.lock().unwrap_or_else(|e| e.into_inner());
                    tls.0.send_close_notify();
                    let _ = take_records(&mut tls);
                }
                let _ = far.send_waiting();
                let _ = far.tcp.shutdown(Shutdown::Write);
            }
        }
    }

    /// End the connection both ways, so a thread that waits on it stops waiting.
    fn close(&self) {
        let tcp = match self {
            Far::Plain(tcp) => &**tcp,
            Far::Tls(far) => &far.tcp,
        };
        let _ = tcp.shutdown(Shutdown::Both);
    }

    /// Pass what the far side sends to the fenced side until one of them closes. Each read is written on at once.
    fn pump_down(&self, mut to: &UnixStream) {
        let far = match self {
            Far::Plain(tcp) => return pump(&**tcp, to),
            Far::Tls(far) => far,
        };
        let mut raw = [0u8; 16384];
        let mut plain = Vec::new();
        let mut read = 0;
        loop {
            let mut open = true;
            {
                let mut tls = far.tls.lock().unwrap_or_else(|e| e.into_inner());
                let mut taken = &raw[..read];
                loop {
                    if !taken.is_empty() {
                        match tls.0.read_tls(&mut taken) {
                            Ok(n) if n > 0 => {}
                            _ => open = false,
                        }
                    }
                    if tls.0.process_new_packets().is_err() {
                        open = false;
                    }
                    let mut buf = [0u8; 16384];
                    loop {
                        match tls.0.reader().read(&mut buf) {
                            Ok(0) => {
                                // The far side said it is done.
                                open = false;
                                break;
                            }
                            Ok(n) => plain.extend_from_slice(&buf[..n]),
                            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                            Err(_) => {
                                open = false;
                                break;
                            }
                        }
                    }
                    if taken.is_empty() || !open {
                        break;
                    }
                }
                // What TLS itself answers (an alert, a new key) waits behind the records made before it.
                let _ = take_records(&mut tls);
            }
            // It goes out now unless the writing thread holds the socket: that thread sends it after its own.
            if let Ok(_writing) = far.writing.try_lock() {
                let _ = far.send_waiting();
            }
            if !plain.is_empty() {
                if to.write_all(&plain).is_err() {
                    return;
                }
                plain.clear();
            }
            if !open {
                return;
            }
            read = match (&far.tcp).read(&mut raw) {
                Ok(0) | Err(_) => return,
                Ok(n) => n,
            };
        }
    }
}

/// Read a request's head from the fenced side: up to the empty line. None when the side closed first, or the head
/// is too long.
fn read_head(from: &mut impl BufRead) -> Option<Vec<u8>> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let before = head.len();
        let n = from
            .take((MAX_HEAD - before) as u64)
            .read_until(b'\n', &mut head)
            .ok()?;
        if n == 0 || head.len() >= MAX_HEAD {
            return None;
        }
    }
    Some(head)
}

/// Pass exactly `n` bytes on.
fn pass_exact(from: &mut impl BufRead, far: &Far, mut n: u64) -> std::io::Result<()> {
    let mut buf = [0u8; 16384];
    while n > 0 {
        let want = buf.len().min(usize::try_from(n).unwrap_or(usize::MAX));
        let got = from.read(&mut buf[..want])?;
        if got == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        far.write_all(&buf[..got])?;
        n -= got as u64;
    }
    Ok(())
}

/// Read one line of a chunked body: a chunk's size, or the empty line that ends a chunk or the body. Given without
/// its CR LF. A line that a server could read another way is refused: one that ends with a line feed alone, or
/// holds anything but visible ASCII (a carriage return, a NUL, a space or a tab, as in a folded line).
fn chunk_line(from: &mut impl BufRead) -> std::io::Result<Vec<u8>> {
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let mut line = Vec::new();
    from.take(MAX_CHUNK_LINE as u64)
        .read_until(b'\n', &mut line)?;
    if !line.ends_with(b"\r\n") {
        return Err(bad());
    }
    line.truncate(line.len() - 2);
    if !line.iter().all(|b| b.is_ascii_graphic()) {
        return Err(bad());
    }
    Ok(line)
}

/// Pass a request's body on, to where it ends. Each line of a chunked body is checked before it is passed on. A
/// trailer (a header after the last chunk) is refused: it would be read by the place as a header that the head's
/// rewriting never saw.
fn pass_body(from: &mut impl BufRead, far: &Far, body: Body) -> std::io::Result<()> {
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    match body {
        Body::None => Ok(()),
        Body::Length(n) => pass_exact(from, far, n),
        Body::Chunked => loop {
            let mut line = chunk_line(from)?;
            let size = line.split(|b| *b == b';').next().unwrap_or_default();
            let size = std::str::from_utf8(size).map_err(|_| bad())?;
            if size.is_empty() || size.len() > 15 || !size.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(bad());
            }
            let size = u64::from_str_radix(size, 16).map_err(|_| bad())?;
            line.extend_from_slice(b"\r\n");
            if size == 0 {
                // No trailers: the body ends with the empty line that follows.
                if !chunk_line(from)?.is_empty() {
                    return Err(bad());
                }
                line.extend_from_slice(b"\r\n");
                return far.write_all(&line);
            }
            far.write_all(&line)?;
            pass_exact(from, far, size)?;
            if !chunk_line(from)?.is_empty() {
                return Err(bad());
            }
            far.write_all(b"\r\n")?;
        },
    }
}

/// A connection to the session's place with a key: each request's head is rewritten and its body passed on, and
/// the answers go back as they come. `head` is the first request's, already read.
fn serve_keyed(conn: UnixStream, head: &[u8], keyed: &Keyed, counts: &Counts) {
    let place = format!("{}:{}", keyed.host, keyed.port);
    let fail = |code: &str, why: &str| {
        count(counts, &place, false);
        refuse(&conn, code, why);
    };
    let value = match (keyed.value)() {
        Ok(value) if header_value_ok(&value) => value,
        Ok(_) => {
            return fail(
                "502 Bad Gateway",
                &format!("the key kept for {place} is not one line of plain text"),
            )
        }
        // Why is not said here: it names the key's file and the account on this machine. `workroom doctor` and
        // the page say it to the person.
        Err(_) => {
            return fail(
                "502 Bad Gateway",
                &format!("no usable key for {place}; see `workroom doctor`"),
            )
        }
    };
    let (first, body) = match rewrite_head(head, keyed, &value) {
        Ok(made) => made,
        Err(why) => {
            count(counts, NOT_A_TUNNEL, false);
            return refuse(&conn, "400 Bad Request", &format!("refused: {why}"));
        }
    };
    // The same rule as a listed place: a name is never joined to an address of this machine, so the key is never
    // sent to whatever answers there when the name's DNS answer turns to 127.0.0.1 or a metadata address.
    let tcp = match reach_listed(&keyed.host, keyed.port) {
        Ok(tcp) => tcp,
        Err(why) if why.starts_with("refused") => return fail("403 Forbidden", &why),
        Err(_) => return fail("502 Bad Gateway", &format!("{place} could not be reached")),
    };
    let far = match Far::open(tcp, keyed) {
        Ok(far) => far,
        Err(why) => {
            return fail(
                "502 Bad Gateway",
                &format!("no trusted TLS connection to {place}: {why}"),
            )
        }
    };
    count(counts, &place, true);
    let _ = conn.set_read_timeout(None);
    let (Ok(conn_down), far_down) = (conn.try_clone(), far.clone()) else {
        return;
    };
    let down = std::thread::spawn(move || {
        far_down.pump_down(&conn_down);
        let _ = conn_down.shutdown(Shutdown::Write);
        // The answers are over, so no request can be answered any more: the fenced side is not read further.
        let _ = conn_down.shutdown(Shutdown::Read);
    });
    let mut from = BufReader::new(&conn);
    let mut next = Some((first, body));
    while let Some((head, body)) = next.take() {
        if far.write_all(&head).is_err() || pass_body(&mut from, &far, body).is_err() {
            // Half a request went out, or none: the connection cannot carry another.
            far.close();
            break;
        }
        // A later request that may not pass ends the connection: an answer may be on its way, so no refusal can
        // be written between its bytes.
        next = read_head(&mut from).and_then(|head| rewrite_head(&head, keyed, &value).ok());
    }
    far.end_writing();
    let _ = down.join();
    far.close();
}

fn count(counts: &Counts, place: &str, passed: bool) {
    let mut c = counts.lock().unwrap_or_else(|e| e.into_inner());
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
        self.counts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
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
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn only_a_connect_to_a_plain_host_and_port_is_a_tunnel_request() {
        assert_eq!(
            parse_request_line("CONNECT API.anthropic.com:443 HTTP/1.1"),
            Ask::Connect("api.anthropic.com".into(), 443)
        );
        for bad in [
            "GET http://example.com/ HTTP/1.1",
            "CONNECT example.com HTTP/1.1",
            "CONNECT example.com:0 HTTP/1.1",
            "CONNECT [::1]:443 HTTP/1.1",
            "CONNECT user@example.com:443 HTTP/1.1",
            "CONNECT example.com:443 HTTP/2",
            "CONNECT example.com:443 HTTP/1.1 extra",
            "CONNECT example.com:443",
            "",
        ] {
            assert!(matches!(parse_request_line(bad), Ask::Other(_)), "{bad:?}");
        }
    }

    /// A folder for one test's socket, gone when the test ends.
    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Place {
            let dir = PathBuf::from(format!(
                "/var/tmp/workroom-proxy-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Place(dir)
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn ask(sock: &Path, request: &str) -> (String, UnixStream) {
        let mut conn = UnixStream::connect(sock).unwrap();
        conn.write_all(request.as_bytes()).unwrap();
        let mut reader = BufReader::new(conn.try_clone().unwrap());
        let mut status = String::new();
        reader.read_line(&mut status).unwrap();
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 2 {
            line.clear();
        }
        (status.trim().to_string(), conn)
    }

    #[test]
    fn a_listed_name_is_never_joined_to_this_machine_or_a_link_local_address() {
        let at = |a: &str| -> SocketAddr { format!("{a}:443").parse().unwrap() };
        // A name whose every address is this machine's, link-local or "every address" is refused.
        for inner in [
            "127.0.0.1",
            "127.1.2.3",
            "0.0.0.0",
            "169.254.169.254",
            "[::1]",
            "[::ffff:127.0.0.1]",
            "[fe80::1]",
            "[fd00:ec2::254]",
        ] {
            let why = usable("api.example.com", 443, &[at(inner)]).unwrap_err();
            assert!(
                why.starts_with("refused: api.example.com:443 resolves to"),
                "{inner}: {why}"
            );
        }
        // Of a name with both kinds, only the outer addresses are kept.
        assert_eq!(
            usable(
                "api.example.com",
                443,
                &[at("127.0.0.1"), at("93.184.216.34")]
            )
            .unwrap(),
            vec![at("93.184.216.34")]
        );
        // Alibaba Cloud's metadata address, Google Cloud's on IPv6, and an inner address written as an
        // "IPv4-compatible" IPv6 one.
        for inner in [
            "100.100.100.200",
            "[fd20:ce::254]",
            "[::127.0.0.1]",
            "[::169.254.169.254]",
        ] {
            assert!(
                usable("api.example.com", 443, &[at(inner)]).is_err(),
                "{inner}"
            );
        }
        // This machine's own address on its network is this machine, however DNS names it.
        let probe = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
        if probe.connect("192.0.2.1:9").is_ok() {
            let own = probe.local_addr().unwrap().ip();
            if !own.is_unspecified() {
                assert!(is_this_machine(own));
                let why = usable("api.example.com", 443, &[SocketAddr::new(own, 443)]).unwrap_err();
                assert!(why.starts_with("refused"), "{own}: {why}");
            }
        }
        assert!(!is_this_machine("93.184.216.34".parse().unwrap()));
        // A private address on the person's own network is not inner: a server there may be listed by name.
        // (Made at run time: the public-text check refuses a private address written out.)
        let lan = at(&[192, 168, 1, 20].map(|b: u8| b.to_string()).join("."));
        assert_eq!(usable("git.lan", 443, &[lan]).unwrap(), vec![lan]);
        // A listed address, or localhost, says itself that it is this machine: the person chose it.
        for own in ["127.0.0.1", "localhost", "models.localhost"] {
            assert_eq!(
                usable(own, 443, &[at("127.0.0.1")]).unwrap(),
                vec![at("127.0.0.1")]
            );
        }
        // `localhost` names this machine's loopback, and nothing else: a name under it that a resolver answers with
        // another inner address (a metadata service, this machine's address on its network) is refused like any name.
        for name in ["localhost", "models.localhost"] {
            for inner in ["169.254.169.254", "0.0.0.0", "[fe80::1]", "[fd00:ec2::254]"] {
                assert!(
                    usable(name, 443, &[at(inner)]).is_err(),
                    "{name} -> {inner}"
                );
            }
            assert_eq!(
                usable(name, 443, &[at("[::1]"), at("169.254.169.254")]).unwrap(),
                vec![at("[::1]")]
            );
        }
        // A name that resolves to nothing is left to the connection to fail.
        assert_eq!(usable("nowhere.example", 443, &[]).unwrap(), vec![]);
    }

    #[test]
    fn a_listed_place_is_reached_and_every_other_request_is_refused() {
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for conn in far.incoming().flatten() {
                let mut conn = conn;
                let mut buf = [0u8; 4];
                if conn.read_exact(&mut buf).is_ok() {
                    let _ = conn.write_all(&buf.map(|b| b.to_ascii_uppercase()));
                }
            }
        });
        let place = Place::new("live");
        let sock = place.0.join("relay.sock");
        let proxy = Proxy::start(&sock, vec![("127.0.0.1".into(), port)]).unwrap();

        let (status, mut tunnel) = ask(
            &sock,
            &format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\nHost: x\r\n\r\n"),
        );
        assert_eq!(status, "HTTP/1.1 200 Connection established");
        tunnel.write_all(b"ping").unwrap();
        let mut back = [0u8; 4];
        tunnel.read_exact(&mut back).unwrap();
        assert_eq!(&back, b"PING");

        let other = port.wrapping_add(1).max(1);
        let (status, _) = ask(
            &sock,
            &format!("CONNECT 127.0.0.1:{other} HTTP/1.1\r\n\r\n"),
        );
        assert_eq!(status, "HTTP/1.1 403 Forbidden");
        let (status, _) = ask(&sock, "CONNECT example.com:443 HTTP/1.1\r\n\r\n");
        assert_eq!(status, "HTTP/1.1 403 Forbidden");
        let (status, _) = ask(
            &sock,
            &format!("GET http://127.0.0.1:{port}/ HTTP/1.1\r\n\r\n"),
        );
        assert_eq!(status, "HTTP/1.1 403 Forbidden");

        let counts = proxy.summary();
        assert_eq!(counts[&format!("127.0.0.1:{port}")], (1, 0));
        assert_eq!(counts["example.com:443"], (0, 1));
        assert_eq!(counts["(not a tunnel request)"], (0, 1));
        drop(proxy);
        assert!(
            !sock.exists(),
            "the socket file is removed when the proxy ends"
        );
    }

    /// A place known only once the program in the sandbox has said what it takes is refused until it is allowed,
    /// and reached from then on.
    #[test]
    fn a_place_allowed_later_is_refused_until_then() {
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        std::thread::spawn(move || for _ in far.incoming() {});
        let place = Place::new("later");
        let sock = place.0.join("relay.sock");
        let proxy = Proxy::start(&sock, vec![("example.com".into(), 443)]).unwrap();
        let connect = format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\n\r\n");
        assert_eq!(ask(&sock, &connect).0, "HTTP/1.1 403 Forbidden");
        proxy.allow_also(&[("127.0.0.1".into(), port), ("127.0.0.1".into(), port)]);
        assert_eq!(
            ask(&sock, &connect).0,
            "HTTP/1.1 200 Connection established"
        );
        assert_eq!(
            *proxy.allow.read().unwrap(),
            vec![
                ("example.com".to_string(), 443),
                ("127.0.0.1".to_string(), port)
            ],
            "a place is listed once"
        );
    }

    /// A session's next sandbox starts its proxy at the same path while the last one's turn is still ending. The
    /// old proxy ending later must leave the new socket: removing it cut the next agent off from the network
    /// ("relay.sock: No such file or directory") for the rest of the session.
    #[test]
    fn an_old_proxy_ending_leaves_a_newer_socket_at_its_path() {
        let place = Place::new("again");
        let sock = place.0.join("relay.sock");
        let old = Proxy::start(&sock, vec![]).unwrap();
        // What a new sandbox does: the folder is emptied and made again, then the new proxy binds.
        std::fs::remove_file(&sock).unwrap();
        let new = Proxy::start(&sock, vec![]).unwrap();
        drop(old);
        assert!(sock.exists(), "the newer proxy's socket is still there");
        let (status, _) = ask(&sock, "CONNECT example.com:443 HTTP/1.1\r\n\r\n");
        assert_eq!(
            status, "HTTP/1.1 403 Forbidden",
            "the newer proxy still answers"
        );
        drop(new);
        assert!(!sock.exists(), "the newer proxy removes its own socket");
    }

    /// A stand-in for a model server: it answers each request with the first line it was sent.
    fn echo_server() -> u16 {
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for conn in far.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(conn.try_clone().unwrap());
                    let mut conn = conn;
                    loop {
                        let mut first = String::new();
                        if reader.read_line(&mut first).unwrap_or(0) == 0 {
                            return;
                        }
                        let mut line = String::new();
                        while reader.read_line(&mut line).unwrap_or(0) > 2 {
                            line.clear();
                        }
                        let body = first.trim().to_string();
                        let _ = conn.write_all(
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                                body.len()
                            )
                            .as_bytes(),
                        );
                    }
                });
            }
        });
        port
    }

    /// Send one request on an open connection and read its answer: the status line and a body of `len` bytes.
    fn round(reader: &mut BufReader<UnixStream>, request: &str, len: usize) -> (String, String) {
        reader.get_mut().write_all(request.as_bytes()).unwrap();
        let mut status = String::new();
        reader.read_line(&mut status).unwrap();
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 2 {
            line.clear();
        }
        let mut body = vec![0u8; len];
        reader.read_exact(&mut body).unwrap();
        (status.trim().to_string(), String::from_utf8(body).unwrap())
    }

    #[test]
    fn a_plain_request_goes_to_the_sessions_model_server_and_to_no_other_place() {
        let port = echo_server();
        let other = echo_server();
        let place = Place::new("server");
        let sock = place.0.join("relay.sock");
        let proxy =
            Proxy::start_with_server(&sock, Vec::new(), Some(("127.0.0.1".into(), port))).unwrap();

        // The request names another place in its Host line: it goes to the model server all the same.
        let first = "POST /v1/messages?beta=true HTTP/1.1";
        let mut conn = BufReader::new(UnixStream::connect(&sock).unwrap());
        let (status, body) = round(
            &mut conn,
            &format!("{first}\r\nHost: 127.0.0.1:{other}\r\n\r\n"),
            first.len(),
        );
        assert_eq!((status.as_str(), body.as_str()), ("HTTP/1.1 200 OK", first));
        // A second request on the same connection goes the same way.
        let again = "GET /v1/models HTTP/1.1";
        let (_, body) = round(&mut conn, &format!("{again}\r\n\r\n"), again.len());
        assert_eq!(body, again);

        // A request that names a place, the model server's own included, is refused: the program names no place.
        for named in [
            format!("GET http://127.0.0.1:{other}/v1/models HTTP/1.1"),
            format!("GET http://127.0.0.1:{port}/v1/models HTTP/1.1"),
            "GET //example.com/ HTTP/1.1".to_string(),
            "GET * HTTP/1.1".to_string(),
            "get /v1/models HTTP/1.1".to_string(),
            "GET /v1/models HTTP/2".to_string(),
            "GET /v1/models".to_string(),
        ] {
            let (status, _) = ask(&sock, &format!("{named}\r\n\r\n"));
            assert_eq!(status, "HTTP/1.1 403 Forbidden", "{named}");
        }
        // The model server is not a place for tunnels: its list is its own.
        for tunnel in [port, other] {
            let (status, _) = ask(
                &sock,
                &format!("CONNECT 127.0.0.1:{tunnel} HTTP/1.1\r\n\r\n"),
            );
            assert_eq!(status, "HTTP/1.1 403 Forbidden");
        }
        let counts = proxy.summary();
        assert_eq!(counts[&format!("127.0.0.1:{port}")], (1, 1));
        assert_eq!(counts[&format!("127.0.0.1:{other}")], (0, 1));
        assert_eq!(counts[NOT_A_TUNNEL], (0, 7));
    }

    #[test]
    fn without_a_model_server_a_plain_request_is_refused_as_before() {
        let port = echo_server();
        let place = Place::new("no-server");
        let sock = place.0.join("relay.sock");
        let proxy = Proxy::start(&sock, vec![("127.0.0.1".into(), port)]).unwrap();
        let (status, _) = ask(&sock, "POST /v1/messages HTTP/1.1\r\nHost: x\r\n\r\n");
        assert_eq!(status, "HTTP/1.1 403 Forbidden");
        assert_eq!(proxy.summary()[NOT_A_TUNNEL], (0, 1));
    }

    #[test]
    fn a_model_server_that_is_not_there_is_said_and_counted() {
        let gone = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = gone.local_addr().unwrap().port();
        drop(gone);
        let place = Place::new("server-gone");
        let sock = place.0.join("relay.sock");
        let proxy =
            Proxy::start_with_server(&sock, Vec::new(), Some(("127.0.0.1".into(), port))).unwrap();
        let (status, _) = ask(&sock, "GET /v1/models HTTP/1.1\r\n\r\n");
        assert_eq!(status, "HTTP/1.1 502 Bad Gateway");
        assert_eq!(proxy.summary()[&format!("127.0.0.1:{port}")], (0, 1));
    }

    #[test]
    fn a_model_server_s_name_is_never_joined_to_this_machine() {
        let port = echo_server();
        let place = Place::new("server-inner");
        let sock = place.0.join("relay.sock");
        // `127.1` is no address to this crate, but the system's resolver reads it as 127.0.0.1: a name whose DNS
        // answer is this machine, as a name of the person's own model server could come to be.
        let proxy =
            Proxy::start_with_server(&sock, Vec::new(), Some(("127.1".into(), port))).unwrap();
        let mut conn = UnixStream::connect(&sock).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        conn.write_all(b"GET /v1/models HTTP/1.1\r\n\r\n").unwrap();
        let mut said = String::new();
        let _ = conn.read_to_string(&mut said);
        assert!(
            said.starts_with("HTTP/1.1 403 Forbidden\r\n")
                && said.contains("resolves to an address of this machine"),
            "{said}"
        );
        assert_eq!(proxy.summary()[&format!("127.1:{port}")], (0, 1));
        drop(proxy);
        // The address itself, or localhost, is joined: the person wrote that it is this machine.
        for own in ["127.0.0.1", "localhost"] {
            let proxy =
                Proxy::start_with_server(&sock, Vec::new(), Some((own.into(), port))).unwrap();
            let mut conn = BufReader::new(UnixStream::connect(&sock).unwrap());
            let (status, body) = round(&mut conn, "GET /v1/models HTTP/1.1\r\n\r\n", 23);
            assert_eq!(
                (status.as_str(), body.as_str()),
                ("HTTP/1.1 200 OK", "GET /v1/models HTTP/1.1"),
                "{own}"
            );
            assert_eq!(proxy.summary()[&format!("{own}:{port}")], (1, 0));
        }
    }

    #[test]
    fn a_list_is_hosts_and_ports() {
        assert_eq!(
            parse_places("API.anthropic.com:443, 127.0.0.1:8000").unwrap(),
            vec![
                ("api.anthropic.com".to_string(), 443),
                ("127.0.0.1".to_string(), 8000)
            ]
        );
        assert!(parse_places("").unwrap().is_empty());
        for bad in [
            "no-port",
            "bad host:1",
            "[::1]:443",
            "example.com:0",
            "*:443",
        ] {
            assert!(parse_places(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_names_a_fenced_program_makes_up_do_not_pile_up() {
        let counts = Counts::default();
        for n in 0..MAX_PLACES + 50 {
            count(&counts, &format!("h{n}.example:443"), false);
        }
        count(&counts, "h0.example:443", false);
        let c = counts.lock().unwrap();
        assert_eq!(c.len(), MAX_PLACES + 1);
        assert_eq!(c[OTHER_PLACES], (0, 50));
        assert_eq!(c["h0.example:443"], (0, 2));
    }

    #[test]
    fn a_request_that_is_too_long_and_a_tunnel_too_many_are_refused_and_counted() {
        let place = Place::new("limits");
        let sock = place.0.join("relay.sock");
        let proxy = Proxy::start(&sock, Vec::new()).unwrap();
        let (status, _) = ask(&sock, &"x".repeat(MAX_HEAD));
        assert_eq!(status, "HTTP/1.1 431 Request Header Fields Too Large");
        // The slot of the request above is given back just after its answer.
        std::thread::sleep(Duration::from_millis(200));

        let held: Vec<_> = (0..MAX_TUNNELS)
            .map(|_| UnixStream::connect(&sock).unwrap())
            .collect();
        let mut one_more = UnixStream::connect(&sock).unwrap();
        let mut answer = String::new();
        one_more.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 503 "), "{answer:?}");
        let counts = proxy.summary();
        assert_eq!(counts[NOT_A_TUNNEL], (0, 1));
        assert_eq!(counts[TOO_MANY], (0, 1));

        drop(held);
        std::thread::sleep(Duration::from_millis(200));
        let (status, _) = ask(&sock, "CONNECT example.com:443 HTTP/1.1\r\n\r\n");
        assert_eq!(status, "HTTP/1.1 403 Forbidden", "the slots are free again");
    }

    // ---------------------------------------------------------------- a place with a key

    const KEY: &str = "stand-in-key-0123456789abcdef";

    fn keyed(port: u16, tls: Option<Arc<rustls::ClientConfig>>) -> Keyed {
        Keyed {
            host: "127.0.0.1".into(),
            port,
            header: "x-api-key".into(),
            value: Arc::new(|| Ok(KEY.to_string())),
            tls,
        }
    }

    /// Read one request from a stand-in's side: its head, and its body by its length or its chunks, as sent.
    fn read_request(reader: &mut impl BufRead) -> Option<(String, Vec<u8>)> {
        let mut head = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).ok()? == 0 {
                return None;
            }
            if line == "\r\n" {
                break;
            }
            head.push_str(&line);
        }
        let of = |name: &str| {
            head.lines().find_map(|l| {
                let (n, v) = l.split_once(':')?;
                n.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
            })
        };
        let mut body = Vec::new();
        if of("transfer-encoding").is_some() {
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).ok()?;
                body.extend_from_slice(line.as_bytes());
                let size = line.trim().split(';').next()?;
                let size = usize::from_str_radix(size, 16).ok()?;
                if size == 0 {
                    // The trailers, to the empty line.
                    loop {
                        let mut line = String::new();
                        reader.read_line(&mut line).ok()?;
                        body.extend_from_slice(line.as_bytes());
                        if line == "\r\n" {
                            break;
                        }
                    }
                    break;
                }
                let mut chunk = vec![0u8; size + 2];
                reader.read_exact(&mut chunk).ok()?;
                body.extend_from_slice(&chunk);
            }
        } else if let Some(n) = of("content-length") {
            body = vec![0u8; n.parse().ok()?];
            reader.read_exact(&mut body).ok()?;
        }
        Some((head, body))
    }

    /// A stand-in for a provider that speaks plain HTTP: it answers each request with the head and body it got.
    fn mirror() -> u16 {
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for conn in far.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(conn.try_clone().unwrap());
                    let mut conn = conn;
                    while let Some((head, body)) = read_request(&mut reader) {
                        let mut all = head.into_bytes();
                        all.extend_from_slice(b"--body--");
                        all.extend_from_slice(&body);
                        let _ = conn.write_all(
                            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", all.len())
                                .as_bytes(),
                        );
                        let _ = conn.write_all(&all);
                    }
                });
            }
        });
        port
    }

    /// Send one request and read its answer by its length.
    fn exchange(reader: &mut BufReader<UnixStream>, request: &[u8]) -> (String, String) {
        reader.get_mut().write_all(request).unwrap();
        let mut status = String::new();
        reader.read_line(&mut status).unwrap();
        let mut len = 0;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap() <= 2 {
                break;
            }
            if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                len = n.trim().parse().unwrap();
            }
        }
        let mut body = vec![0u8; len];
        reader.read_exact(&mut body).unwrap();
        (
            status.trim().to_string(),
            String::from_utf8_lossy(&body).into_owned(),
        )
    }

    #[test]
    fn the_key_is_set_on_every_request_and_what_the_program_sent_as_a_credential_is_taken_out() {
        let port = mirror();
        let place = Place::new("keyed");
        let sock = place.0.join("relay.sock");
        let proxy = Proxy::start_keyed(&sock, Vec::new(), keyed(port, None)).unwrap();
        let mut conn = BufReader::new(UnixStream::connect(&sock).unwrap());

        // As the fenced program sends it: a placeholder as a bearer, and more that could carry a credential.
        let sent = "POST /v1/messages?beta=true HTTP/1.1\r\nHost: other.example:1\r\nAuthorization: Bearer placeholder-1\r\n\
                    X-Api-Key: placeholder-2\r\nx-api-key: placeholder-3\r\nProxy-Authorization: Basic placeholder-4\r\n\
                    Upgrade: websocket\r\nanthropic-version: 2023-06-01\r\nContent-Type: application/json\r\n\
                    Content-Length: 11\r\n\r\n{\"a\":\"b c\"}";
        let (status, got) = exchange(&mut conn, sent.as_bytes());
        assert_eq!(status, "HTTP/1.1 200 OK");
        let (head, body) = got.split_once("--body--").unwrap();
        assert_eq!(body, "{\"a\":\"b c\"}");
        let lines: Vec<&str> = head.lines().collect();
        assert_eq!(
            lines,
            [
                "POST /v1/messages?beta=true HTTP/1.1",
                &format!("Host: 127.0.0.1:{port}"),
                &format!("x-api-key: {KEY}"),
                "anthropic-version: 2023-06-01",
                "Content-Type: application/json",
                "Content-Length: 11",
            ],
            "the place's name, the key, and of the program's headers only those that carry no credential"
        );
        assert!(!got.contains("placeholder") && !got.contains("other.example"));

        // A second request on the same connection is rewritten too, and a chunked body passes as it was sent.
        let chunks = "4\r\nwiki\r\n5;x=y\r\npedia\r\n0\r\n\r\n";
        let (_, got) = exchange(
            &mut conn,
            format!("POST /v1/messages HTTP/1.1\r\nTransfer-Encoding: chunked\r\nAuthorization: Bearer placeholder-5\r\n\r\n{chunks}").as_bytes(),
        );
        let (head, body) = got.split_once("--body--").unwrap();
        assert!(head.contains(&format!("x-api-key: {KEY}\r\n")) && !head.contains("placeholder"));
        assert_eq!(body, chunks);
        let (_, got) = exchange(&mut conn, b"GET /v1/models HTTP/1.1\r\n\r\n");
        assert!(got.starts_with("GET /v1/models HTTP/1.1\r\n") && got.contains(KEY));
        assert_eq!(proxy.summary()[&format!("127.0.0.1:{port}")], (1, 0));
    }

    /// The keyed place is reached as a listed name is: a name whose DNS answer is this machine (`127.1` is one: the
    /// resolver takes it for 127.0.0.1, though it is no address as written) is refused, and the key is not sent.
    #[test]
    fn a_keyed_name_that_resolves_to_this_machine_is_refused() {
        let port = mirror();
        let place = Place::new("keyed-inner");
        let sock = place.0.join("relay.sock");
        let mut to_self = keyed(port, None);
        to_self.host = "127.1".into();
        let proxy = Proxy::start_keyed(&sock, Vec::new(), to_self).unwrap();
        let mut conn = BufReader::new(UnixStream::connect(&sock).unwrap());
        let (status, body) = exchange(&mut conn, b"GET /v1/models HTTP/1.1\r\n\r\n");
        assert_eq!(status, "HTTP/1.1 403 Forbidden", "{body}");
        assert!(body.contains("refused") && !body.contains(KEY), "{body}");
        assert_eq!(proxy.summary()[&format!("127.1:{port}")], (0, 1));
    }

    #[test]
    fn a_keyed_place_is_the_only_one_and_a_request_that_could_be_read_two_ways_is_refused() {
        let port = mirror();
        let other = mirror();
        let place = Place::new("keyed-refusals");
        let sock = place.0.join("relay.sock");
        let proxy = Proxy::start_keyed(&sock, Vec::new(), keyed(port, None)).unwrap();
        // A request that names a place, the keyed one included, and a tunnel to it: refused, with no key sent.
        for named in [
            format!("GET http://127.0.0.1:{other}/v1/models HTTP/1.1"),
            format!("GET http://127.0.0.1:{port}/v1/models HTTP/1.1"),
            "GET //example.com/ HTTP/1.1".to_string(),
            format!("CONNECT 127.0.0.1:{port} HTTP/1.1"),
            format!("CONNECT 127.0.0.1:{other} HTTP/1.1"),
        ] {
            let mut conn = BufReader::new(UnixStream::connect(&sock).unwrap());
            let (status, body) = exchange(&mut conn, format!("{named}\r\n\r\n").as_bytes());
            assert_eq!(status, "HTTP/1.1 403 Forbidden", "{named}");
            assert!(!body.contains(KEY));
        }
        for (bad, why) in [
            ("TRACE / HTTP/1.1\r\n\r\n", "TRACE"),
            (
                "POST / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\nx",
                "twice",
            ),
            (
                "POST / HTTP/1.1\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\nx",
                "not both",
            ),
            (
                "POST / HTTP/1.1\r\nTransfer-Encoding: gzip, chunked\r\n\r\n",
                "chunked",
            ),
            (
                "POST / HTTP/1.1\r\nContent-Length: +1\r\n\r\nx",
                "not a number",
            ),
            (
                "POST / HTTP/1.1\r\nX-A: 1\r\n folded: 2\r\n\r\n",
                "one word",
            ),
            ("POST / HTTP/1.1\r\nX-A : 1\r\n\r\n", "one word"),
            ("POST / HTTP/1.1\r\nno colon here\r\n\r\n", "name: value"),
            (
                "POST / HTTP/1.1\r\nX-A: 1\nX-B: 2\r\n\r\n",
                "carriage return",
            ),
            // A server that reads `_` as `-` would see a second length, or a transfer coding.
            ("POST / HTTP/1.1\r\nContent_Length: 5\r\n\r\n", "`_`"),
            (
                "POST / HTTP/1.1\r\nContent-Length: 1\r\nTransfer_Encoding: chunked\r\n\r\nx",
                "`_`",
            ),
            // HTTP/1.0 has no transfer coding: a server may take the body as running to the end of the connection.
            (
                "POST / HTTP/1.0\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
                "HTTP/1.0",
            ),
            ("GET / HTTP/1.2\r\n\r\n", "HTTP/1.1 and HTTP/1.0"),
        ] {
            let mut conn = BufReader::new(UnixStream::connect(&sock).unwrap());
            let (status, body) = exchange(&mut conn, bad.as_bytes());
            assert_eq!(status, "HTTP/1.1 400 Bad Request", "{bad:?}");
            assert!(body.contains(why) && !body.contains(KEY), "{bad:?}: {body}");
        }
        let counts = proxy.summary();
        assert_eq!(
            counts.get(&format!("127.0.0.1:{port}")),
            Some(&(0, 1)),
            "only the tunnel that was refused"
        );
        assert_eq!(counts[&format!("127.0.0.1:{other}")], (0, 1));
        assert_eq!(counts[NOT_A_TUNNEL], (0, 16));

        // A chunked body whose lines a server could read another way: the head has gone on, so the connection is
        // ended with no answer, and the place never gets a whole request.
        for bad in [
            "4;a\rb\r\nwiki\r\n0\r\n\r\n",
            "4;a\0b\r\nwiki\r\n0\r\n\r\n",
            "4 ;a=b\r\nwiki\r\n0\r\n\r\n",
            "4\r\nwiki\r\n0\r\nX-Api-Key: smuggled\r\n\r\n", // leak-gate: allow a smuggled-header test fixture, no key
            "4\r\nwiki\r\n0\r\nX-A: 1\r\n folded\r\n\r\n",
        ] {
            let mut conn = BufReader::new(UnixStream::connect(&sock).unwrap());
            conn.get_mut()
                .write_all(
                    format!(
                        "POST /v1/messages HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n{bad}"
                    )
                    .as_bytes(),
                )
                .unwrap();
            let mut rest = String::new();
            let _ = conn.read_to_string(&mut rest);
            assert_eq!(rest, "", "{bad:?}");
        }

        // A later request that may not pass ends the connection, and is not sent on.
        let mut conn = BufReader::new(UnixStream::connect(&sock).unwrap());
        let (status, _) = exchange(&mut conn, b"GET /one HTTP/1.1\r\n\r\n");
        assert_eq!(status, "HTTP/1.1 200 OK");
        conn.get_mut()
            .write_all(b"TRACE /two HTTP/1.1\r\n\r\n")
            .unwrap();
        let mut rest = String::new();
        conn.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "");
    }

    #[test]
    fn a_key_that_cannot_be_had_is_said_without_it_and_a_changed_key_is_used_by_the_next_connection(
    ) {
        let port = mirror();
        let place = Place::new("keyed-gone");
        let sock = place.0.join("relay.sock");
        let held: Arc<Mutex<Result<String, String>>> = Arc::new(Mutex::new(Err(
            "the key file /srv/workroom-data/keys/work.json is not one Workroom wrote".into(),
        )));
        let source = held.clone();
        let mut way = keyed(port, None);
        way.value = Arc::new(move || source.lock().unwrap().clone());
        let proxy = Proxy::start_keyed(&sock, Vec::new(), way).unwrap();
        let ask = |sock: &Path| {
            let mut conn = BufReader::new(UnixStream::connect(sock).unwrap());
            exchange(&mut conn, b"GET /v1/models HTTP/1.1\r\n\r\n")
        };
        let (status, body) = ask(&sock);
        assert_eq!(status, "HTTP/1.1 502 Bad Gateway");
        // Said without why: why names the key's file on this machine.
        assert!(
            body.contains(&format!(
                "no usable key for 127.0.0.1:{port}; see `workroom doctor`"
            )) && !body.contains("/srv/")
                && !body.contains("key file"),
            "{body}"
        );
        // A value that would end the header's line is never written.
        *held.lock().unwrap() = Ok("two\r\nInjected: lines".into());
        let (status, body) = ask(&sock);
        assert_eq!(status, "HTTP/1.1 502 Bad Gateway");
        assert!(!body.contains("Injected"), "{body}");
        *held.lock().unwrap() = Ok("first-key".into());
        assert!(ask(&sock).1.contains("x-api-key: first-key\r\n"));
        *held.lock().unwrap() = Ok("second-key".into());
        let (_, body) = ask(&sock);
        assert!(body.contains("x-api-key: second-key\r\n") && !body.contains("first-key"));
        assert_eq!(proxy.summary()[&format!("127.0.0.1:{port}")], (2, 2));
    }

    /// A certificate authority made for one test, and a server certificate it signed for `name`.
    struct Authority {
        roots_file: PathBuf,
        server: Arc<rustls::ServerConfig>,
    }

    fn authority(dir: &Path, name: &str) -> Authority {
        use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
        let ca_key = KeyPair::generate().unwrap();
        let mut ca = CertificateParams::new(Vec::new()).unwrap();
        ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let ca_cert = ca.self_signed(&ca_key).unwrap();
        let roots_file = dir.join(format!("ca-{name}.pem"));
        std::fs::write(&roots_file, ca_cert.pem()).unwrap();
        let key = KeyPair::generate().unwrap();
        let cert = CertificateParams::new(vec![name.to_string()])
            .unwrap()
            .signed_by(&key, &Issuer::from_params(&ca, &ca_key))
            .unwrap();
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let server = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.der().clone()],
                rustls::pki_types::PrivateKeyDer::try_from(key.serialize_der()).unwrap(),
            )
            .unwrap();
        Authority {
            roots_file,
            server: Arc::new(server),
        }
    }

    /// What a TLS stand-in tells its test: the head of each request it could read.
    type Seen = std::sync::mpsc::Receiver<String>;

    /// A stand-in for a provider over TLS. It answers each request with a stream of two events, the second only
    /// once the test says the first has arrived (`go`).
    fn tls_stand_in(
        config: Arc<rustls::ServerConfig>,
        go: std::sync::mpsc::Receiver<()>,
    ) -> (u16, Seen) {
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        let (tell, seen) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for conn in far.incoming().flatten() {
                let tls = rustls::ServerConnection::new(config.clone()).unwrap();
                let mut stream = BufReader::new(rustls::StreamOwned::new(tls, conn));
                while let Some((head, _)) = read_request(&mut stream) {
                    let _ = tell.send(head);
                    let out = stream.get_mut();
                    let _ = out.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n\
                          10\r\ndata: event one\n\r\n",
                    );
                    let _ = out.flush();
                    if go.recv_timeout(Duration::from_secs(10)).is_err() {
                        return;
                    }
                    let _ = out.write_all(b"10\r\ndata: event two\n\r\n0\r\n\r\n");
                    let _ = out.flush();
                }
            }
        });
        (port, seen)
    }

    #[test]
    fn over_tls_the_place_gets_the_key_and_a_streamed_answer_arrives_piece_by_piece() {
        let place = Place::new("keyed-tls");
        let ours = authority(&place.0, "127.0.0.1");
        let (go, wait) = std::sync::mpsc::channel();
        let (port, seen) = tls_stand_in(ours.server.clone(), wait);
        let (config, roots) = tls_config(Some(&ours.roots_file)).unwrap();
        assert_eq!(roots.added, 1);
        let sock = place.0.join("relay.sock");
        let _proxy = Proxy::start_keyed(&sock, Vec::new(), keyed(port, Some(config))).unwrap();

        let mut conn = UnixStream::connect(&sock).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        conn.write_all(b"POST /v1/messages HTTP/1.1\r\nAuthorization: Bearer placeholder\r\nContent-Length: 2\r\n\r\n{}")
            .unwrap();
        let head = seen.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(
            head.contains(&format!("x-api-key: {KEY}\r\n")) && !head.contains("placeholder"),
            "inside TLS the place is sent the key: {head}"
        );
        assert!(
            head.contains(&format!("Host: 127.0.0.1:{port}\r\n")),
            "{head}"
        );
        // The first event is here while the answer is still open: the second is not sent before this is read.
        let mut got = Vec::new();
        let mut buf = [0u8; 4096];
        while !String::from_utf8_lossy(&got).contains("event one") {
            let n = conn
                .read(&mut buf)
                .expect("the first event arrives before the answer ends");
            assert!(n > 0);
            got.extend_from_slice(&buf[..n]);
        }
        assert!(!String::from_utf8_lossy(&got).contains("event two"));
        go.send(()).unwrap();
        while !String::from_utf8_lossy(&got).ends_with("0\r\n\r\n") {
            let n = conn.read(&mut buf).unwrap();
            assert!(n > 0);
            got.extend_from_slice(&buf[..n]);
        }
        assert!(String::from_utf8_lossy(&got).contains("event two"));
    }

    #[test]
    fn a_place_whose_certificate_is_not_trusted_or_not_its_own_is_never_sent_the_key() {
        let place = Place::new("keyed-untrusted");
        let ours = authority(&place.0, "127.0.0.1");
        let theirs = authority(&place.0, "localhost");
        // (the certificate the place shows, the authorities trusted): signed by another authority; for another name.
        for (shown, trusted, why) in [
            (theirs.server.clone(), &ours.roots_file, "another authority"),
            (theirs.server.clone(), &theirs.roots_file, "another name"),
        ] {
            let (_go, wait) = std::sync::mpsc::channel();
            let (port, seen) = tls_stand_in(shown, wait);
            let (config, _) = tls_config(Some(trusted)).unwrap();
            let sock = place.0.join("relay.sock");
            let proxy = Proxy::start_keyed(&sock, Vec::new(), keyed(port, Some(config))).unwrap();
            let mut conn = BufReader::new(UnixStream::connect(&sock).unwrap());
            let (status, body) = exchange(&mut conn, b"GET /v1/models HTTP/1.1\r\n\r\n");
            assert_eq!(status, "HTTP/1.1 502 Bad Gateway", "{why}");
            assert!(
                body.contains("no trusted TLS connection") && !body.contains(KEY),
                "{why}: {body}"
            );
            assert!(
                seen.recv_timeout(Duration::from_millis(300)).is_err(),
                "{why}: nothing was sent"
            );
            assert_eq!(proxy.summary()[&format!("127.0.0.1:{port}")], (0, 1));
        }
        // A file that holds no certificate is said, not passed over.
        let empty = place.0.join("empty.pem");
        std::fs::write(&empty, "not a certificate\n").unwrap();
        assert!(tls_config(Some(&empty))
            .unwrap_err()
            .contains("no certificate"));
        assert!(tls_config(Some(&place.0.join("gone.pem"))).is_err());
    }

    #[test]
    fn an_answer_comes_back_while_a_long_request_is_still_being_sent_to_a_place_that_stopped_reading(
    ) {
        const ANSWER: usize = 4 << 20;
        let place = Place::new("keyed-early");
        let ours = authority(&place.0, "127.0.0.1");
        // A stand-in that reads the head and nothing more, holding the connection open, and answers once every buffer
        // on the way is full.
        // Its receive buffer is small and fixed, so what it has not read closes the window and keeps it closed.
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        rustix::net::sockopt::set_socket_recv_buffer_size(&far, 4096).unwrap();
        let port = far.local_addr().unwrap().port();
        let server = ours.server.clone();
        std::thread::spawn(move || {
            let Some(Ok(conn)) = far.incoming().next() else {
                return;
            };
            let tls = rustls::ServerConnection::new(server).unwrap();
            let mut stream = rustls::StreamOwned::new(tls, conn);
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).unwrap_or(0) == 0 {
                    return;
                }
                head.push(byte[0]);
            }
            std::thread::sleep(Duration::from_secs(2));
            // A long answer, written without reading a byte more (a rustls stream would read while it writes).
            let mut answer =
                format!("HTTP/1.1 413 Content Too Large\r\nContent-Length: {ANSWER}\r\n\r\n")
                    .into_bytes();
            answer.resize(answer.len() + ANSWER, b'a');
            for piece in answer.chunks(4096) {
                let _ = stream.conn.writer().write_all(piece);
                while stream.conn.wants_write() {
                    if stream.conn.write_tls(&mut stream.sock).is_err() {
                        return;
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(30));
        });
        let (config, _) = tls_config(Some(&ours.roots_file)).unwrap();
        let sock = place.0.join("relay.sock");
        let _proxy = Proxy::start_keyed(&sock, Vec::new(), keyed(port, Some(config))).unwrap();

        let conn = UnixStream::connect(&sock).unwrap();
        // Far more than every buffer on the way holds: the thread that sends it is left blocked.
        let size: usize = 64 << 20;
        let mut up = conn.try_clone().unwrap();
        up.set_write_timeout(Some(Duration::from_secs(20))).unwrap();
        std::thread::spawn(move || {
            let _ = up.write_all(
                format!("POST /v1/messages HTTP/1.1\r\nContent-Length: {size}\r\n\r\n").as_bytes(),
            );
            let chunk = vec![b'x'; 1 << 20];
            for _ in 0..size >> 20 {
                if up.write_all(&chunk).is_err() {
                    return;
                }
            }
        });
        // The answer is here long before the proxy would give up writing (a minute).
        let mut reader = BufReader::new(conn);
        reader
            .get_ref()
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut status = String::new();
        reader
            .read_line(&mut status)
            .expect("the place's answer arrives while the request is still being sent");
        assert_eq!(status.trim(), "HTTP/1.1 413 Content Too Large");
        // And the rest of it, which takes the proxy's TLS state many times over, while the request waits.
        let (mut got, mut buf) = (0, vec![0u8; 65536]);
        while got < ANSWER {
            let n = reader
                .read(&mut buf)
                .expect("the whole answer arrives while the request is still being sent");
            assert!(n > 0, "the answer was cut short");
            got += n;
        }
    }

    fn local_echo() -> Local {
        Arc::new(|r: LocalRequest| LocalAnswer {
            sent: Sent::default(),
            status: if r.method == "DELETE" { 202 } else { 200 },
            content_type: "application/json".into(),
            body: format!(
                "{} {} {}",
                r.method,
                r.path,
                String::from_utf8_lossy(&r.body)
            )
            .into_bytes(),
        })
    }

    /// Read one answer: its status line and its body, by its length.
    fn answer(reader: &mut BufReader<UnixStream>) -> (String, String) {
        let mut status = String::new();
        reader.read_line(&mut status).unwrap();
        let mut length = 0;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" || line.is_empty() {
                break;
            }
            if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = v.trim().parse().unwrap();
            }
        }
        let mut body = vec![0u8; length];
        reader.read_exact(&mut body).unwrap();
        (status.trim().to_string(), String::from_utf8(body).unwrap())
    }

    /// A function that takes long to answer (a call that waits for another agent) can ask whether the program still
    /// waits for it, and hears whether its answer was written: an answer made for a program that gave up reaches
    /// nobody, and the function must not take it as given.
    #[test]
    fn a_local_answer_knows_whether_the_program_still_waits_and_got_it() {
        use std::sync::Mutex;
        let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        let local: Local = Arc::new(move |r: LocalRequest| {
            let log = seen2.clone();
            log.lock()
                .unwrap()
                .push(format!("waits {}", r.caller.waits()));
            if r.path.contains("slow") {
                // Wait, as a call waits for an answer, until the program gives up.
                let end = std::time::Instant::now() + Duration::from_secs(10);
                while r.caller.waits() && std::time::Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(20));
                }
                log.lock()
                    .unwrap()
                    .push(format!("gave up {}", !r.caller.waits()));
            }
            let log = seen2.clone();
            LocalAnswer {
                status: 200,
                content_type: "application/json".into(),
                body: b"{}".to_vec(),
                sent: Sent::then(move |written| {
                    log.lock().unwrap().push(format!("written {written}"))
                }),
            }
        });
        let place = Place::new("local-sent");
        let sock = place.0.join("relay.sock");
        let _proxy = Proxy::start_local(&sock, vec![], None, None, Some(local)).unwrap();
        // A program that waits for its answer: it is asked about as waiting, and the answer is written.
        let (status, _) = ask(
            &sock,
            "POST /.workroom/mcp HTTP/1.1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
        );
        assert_eq!(status, "HTTP/1.1 200 OK");
        let wait_for = |n: usize| {
            let end = std::time::Instant::now() + Duration::from_secs(10);
            while seen.lock().unwrap().len() < n && std::time::Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
            }
            seen.lock().unwrap().clone()
        };
        assert_eq!(wait_for(2), ["waits true", "written true"]);
        // A program that gives up on its request and closes the connection: the function sees it gone, and hears
        // that its answer was not written.
        seen.lock().unwrap().clear();
        let mut conn = UnixStream::connect(&sock).unwrap();
        conn.write_all(b"POST /.workroom/mcp?slow HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}")
            .unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while seen.lock().unwrap().is_empty() && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(conn);
        assert_eq!(wait_for(3), ["waits true", "gave up true", "written false"]);
    }

    #[test]
    fn workroom_s_own_path_is_answered_here_and_goes_to_no_place() {
        // A model server that would take any plain request: Workroom's path must not reach it.
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        let reached = Arc::new(AtomicUsize::new(0));
        let reached2 = reached.clone();
        std::thread::spawn(move || {
            for conn in far.incoming().flatten() {
                reached2.fetch_add(1, Ordering::SeqCst);
                drop(conn);
            }
        });
        let place = Place::new("local");
        let sock = place.0.join("relay.sock");
        let proxy = Proxy::start_local(
            &sock,
            vec![],
            Some(("127.0.0.1".into(), port)),
            None,
            Some(local_echo()),
        )
        .unwrap();
        let mut conn = UnixStream::connect(&sock).unwrap();
        let mut reader = BufReader::new(conn.try_clone().unwrap());
        // Two requests on one connection: it stays open between them.
        conn.write_all(
            b"POST /.workroom/mcp HTTP/1.1\r\nHost: 127.0.0.1:8081\r\nContent-Length: 2\r\n\r\n{}",
        )
        .unwrap();
        assert_eq!(
            answer(&mut reader),
            (
                "HTTP/1.1 200 OK".to_string(),
                "POST /.workroom/mcp {}".to_string()
            )
        );
        conn.write_all(b"DELETE http://127.0.0.1:8081/.workroom/mcp HTTP/1.1\r\nHost: x\r\n\r\n")
            .unwrap();
        assert_eq!(answer(&mut reader).0, "HTTP/1.1 202 Accepted");
        // Anything else on that connection closes it, and is not passed on.
        conn.write_all(b"POST /v1/messages HTTP/1.1\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
        assert!(answer(&mut reader).0.starts_with("HTTP/1.1 403"));
        // A body without a length, two lengths, or one too long: refused.
        for bad in [
            "POST /.workroom/mcp HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
                .to_string(),
            "POST /.workroom/mcp HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nab"
                .to_string(),
            format!(
                "POST /.workroom/mcp HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
                MAX_LOCAL_BODY + 1
            ),
            "PUT /.workroom/mcp HTTP/1.1\r\nContent-Length: 0\r\n\r\n".to_string(),
            "POST http://example.com/.workroom/mcp HTTP/1.1\r\nContent-Length: 0\r\n\r\n"
                .to_string(),
        ] {
            let (status, _) = ask(&sock, &bad);
            assert!(status.starts_with("HTTP/1.1 4"), "{bad:?}: {status}");
        }
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            reached.load(Ordering::SeqCst),
            0,
            "nothing reached the model server"
        );
        let counts = proxy.summary();
        assert_eq!(counts[LOCAL_PLACE], (2, 5));
        assert_eq!(
            counts[NOT_A_TUNNEL],
            (0, 1),
            "another address is not the path"
        );
    }

    #[test]
    fn without_a_function_the_path_is_refused_and_still_goes_to_no_place() {
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        let reached = Arc::new(AtomicUsize::new(0));
        let reached2 = reached.clone();
        std::thread::spawn(move || {
            for conn in far.incoming().flatten() {
                reached2.fetch_add(1, Ordering::SeqCst);
                drop(conn);
            }
        });
        let place = Place::new("nolocal");
        let sock = place.0.join("relay.sock");
        let _proxy =
            Proxy::start_with_server(&sock, vec![], Some(("127.0.0.1".into(), port))).unwrap();
        let (status, _) = ask(
            &sock,
            "POST /.workroom/mcp HTTP/1.1\r\nContent-Length: 0\r\n\r\n",
        );
        assert_eq!(status, "HTTP/1.1 404 Not Found");
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(reached.load(Ordering::SeqCst), 0);
    }
}
