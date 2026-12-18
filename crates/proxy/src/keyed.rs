//! The third way out: a place with a key, reached over TLS by this proxy, each request's head rewritten.

use super::*;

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
            let out = std::mem::take(&mut lock(&self.tls).1);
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
                let _writing = lock(&far.writing);
                while !data.is_empty() {
                    {
                        let mut tls = lock(&far.tls);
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
                let _writing = lock(&far.writing);
                {
                    let mut tls = lock(&far.tls);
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
                let mut tls = lock(&far.tls);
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
pub(super) fn read_head(from: &mut impl BufRead) -> Option<Vec<u8>> {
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
pub(super) fn serve_keyed(conn: UnixStream, head: &[u8], keyed: &Keyed, counts: &Counts) {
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
