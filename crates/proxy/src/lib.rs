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
//! tunnel. Without a model server set, such a request is refused as it always was.
//!
//! - The list is compared as text, name and port together. A listed name is looked up outside the fence, at each request.
//! - Every refusal is counted. The fenced program chooses the names it asks for, so the number of names kept is
//!   limited ([`MAX_PLACES`]), and so are the length of a request and the number of open tunnels.
//! - What this is not: a check of what is sent. A fenced program can send anything it can read to a listed place.
//! - The socket file is made in a folder that must already be this user's alone.
//! - Dropping the [`Proxy`] ends the listening. A tunnel that is open ends when one of its two sides closes it, so stop
//!   the session too.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_HEAD: usize = 8192;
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

/// How often each place was asked for: (passed, refused).
type Counts = Arc<Mutex<BTreeMap<String, (u64, u64)>>>;

pub struct Proxy {
    stop: Arc<AtomicBool>,
    path: PathBuf,
    counts: Counts,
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

/// Open a connection to a place, by each address its name has, in turn.
fn reach(host: &str, port: u16) -> Option<TcpStream> {
    (host, port).to_socket_addrs().ok().and_then(|mut addrs| {
        addrs.find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(15)).ok())
    })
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
    server: Option<&(String, u16)>,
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
    let (host, port) = match parse_request_line(line) {
        Ask::Connect(host, port) => (host, port),
        Ask::Other(_) if server.is_some() && asks_this_place(line) => {
            let Some((host, port)) = server else { return };
            let place = format!("{host}:{port}");
            let Some(mut far) = reach(host, *port) else {
                count(counts, &place, false);
                return refuse(
                    &conn,
                    "502 Bad Gateway",
                    &format!("the model server {place} could not be reached"),
                );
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
    let Some(far) = reach(&host, port) else {
        // Allowed, but nothing passed: it is counted with the refusals so "passed" means a tunnel that opened.
        count(counts, &place, false);
        return refuse(
            &conn,
            "502 Bad Gateway",
            &format!("{place} could not be reached"),
        );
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
        let _ = std::fs::remove_file(sock);
        let listener = UnixListener::bind(sock)?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(sock, std::fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let counts: Counts = Arc::new(Mutex::new(BTreeMap::new()));
        let (stop2, counts2) = (stop.clone(), counts.clone());
        let allow = Arc::new(allow);
        let server = Arc::new(server);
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
                        let (allow, counts, open) = (allow.clone(), counts2.clone(), open.clone());
                        let server = server.clone();
                        open.fetch_add(1, Ordering::Relaxed);
                        std::thread::spawn(move || {
                            serve_one(conn, &allow, server.as_ref().as_ref(), &counts);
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
            counts,
        })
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
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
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
}
