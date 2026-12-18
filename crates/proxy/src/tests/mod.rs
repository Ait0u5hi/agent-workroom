use super::*;

mod keyed;
mod local;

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
    let proxy = Proxy::start_with_server(&sock, Vec::new(), Some(("127.1".into(), port))).unwrap();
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
        let proxy = Proxy::start_with_server(&sock, Vec::new(), Some((own.into(), port))).unwrap();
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
