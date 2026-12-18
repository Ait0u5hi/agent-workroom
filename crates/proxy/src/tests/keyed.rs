//! A place with a key.

use super::*;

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
                format!("POST /v1/messages HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n{bad}")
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
fn a_key_that_cannot_be_had_is_said_without_it_and_a_changed_key_is_used_by_the_next_connection() {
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
fn an_answer_comes_back_while_a_long_request_is_still_being_sent_to_a_place_that_stopped_reading() {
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
