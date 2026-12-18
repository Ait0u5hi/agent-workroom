//! The HTTP API and the page. It listens on 127.0.0.1 unless told another address, takes changes only as JSON from
//! its own page, and holds no logic of its own (`engine.rs` has it).
//!
//! A request straight from the user who started it, on this machine and addressed to this machine, is let in as
//! it always was. Any other request (another machine, another account here, a proxy, another host name) needs the
//! page password: without one it is refused, and with one it gets the sign-in page until its browser signs in. On
//! another address with no password yet, the start prints a one-time setup link: until it is used, a request from
//! elsewhere gets only the page that chooses the password.
//!
//! One address is answered without the page password, to anyone who can reach the port: `POST /hooks/ID`, a
//! webhook (`engine/intake.rs`). The request's signature, made with that hook's key, is what lets it in. It is
//! handled before the password is asked for and reaches nothing else: no route of `/api/`, no file of the page.
//!
//!   workroom start [--home DIR] [--host ADDRESS] [--port N]

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::doctor;
use crate::engine::{no, now, Config, Engine, Refusal, R};
use crate::password;
use crate::settings::{self, Settings};

pub const DEFAULT_PORT: u16 = 7480;
const MAX_HEAD: usize = 64 * 1024;
const MAX_BODY: usize = 2 * 1024 * 1024;
/// The most a request may carry from a browser that has not signed in, or come from this user: a password or a setup
/// code, and nothing larger. A body is read before the request is answered, so without this anyone who reaches the
/// port could have the server hold [`MAX_BODY`] for each of their connections.
const MAX_BODY_SIGNED_OUT: usize = 16 * 1024;
/// The most connections served at once. One more is closed at once: a page and its live updates take a few, and
/// anyone who reaches the port could otherwise open one thread each until the machine runs out.
const MAX_OPEN: usize = 256;
/// The most of them one address holds at once, unless it is this user's own program on this machine: a page and its
/// live updates take a few, a few browsers behind one router a few more.
const MAX_OPEN_PER_ADDRESS: usize = 32;
/// The connections kept for this user's own programs on this machine: all other addresses together hold at most
/// `MAX_OPEN - KEPT_FOR_ME`, so the page on this machine always gets in.
const KEPT_FOR_ME: usize = 32;

const INDEX_HTML: &str = include_str!("../web/index.html");
/// The page's React program (the whole page but its markup), built from `web-app/` and committed, so building Workroom
/// needs no Node.
const UI_JS: &str = include_str!("../web/ui.js");
const UI_CSS: &str = include_str!("../web/ui.css");
/// The licences of the packages whose code is in ui.js and ui.css, written by its build.
const UI_LICENCES: &str = include_str!("../web/ui-licences.txt");
const SIGNIN_HTML: &str = include_str!("../web/signin.html");
const SIGNIN_JS: &str = include_str!("../web/signin.js");
const SIGNIN_CSS: &str = include_str!("../web/signin.css");
/// The design system's colours: a copy exported from the design source and pinned in `web/design/DESIGN-SOURCE` (see
/// `web/design/README.md`). ui.css carries it built in; the sign-in page loads it from here. Never edited here.
const DESIGN_THEME: &str = include_str!("../web/design/theme.css");

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                (Some(a), Some(b)) => {
                    out.push(a * 16 + b);
                    i += 3;
                }
                _ => {
                    out.push(b'%');
                    i += 1;
                }
            },
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The id of the hook a path names, when it names one: `/hooks/ID`.
fn hook_of(path: &str) -> Option<&str> {
    path.strip_prefix("/hooks/")
}

/// A request that could not be read: the answer's status, why, and the hook it was for when it was for one.
type Unread = (u16, &'static str, Option<String>);

/// Read one request: the head up to the blank line, then as many body bytes as it declares. `most` says, from the
/// path and the head, how long a body it may have.
fn read_request(
    stream: &mut TcpStream,
    most: &dyn Fn(&str, &HashMap<String, String>) -> usize,
) -> Result<Request, Unread> {
    let mut hook = None;
    read_request_for(stream, &mut hook, most).map_err(|(status, why)| (status, why, hook))
}

/// `most` says, from the path and the head, how long a body this request may have ([`MAX_BODY`] at most).
fn read_request_for(
    stream: &mut TcpStream,
    too_large_for: &mut Option<String>,
    most: &dyn Fn(&str, &HashMap<String, String>) -> usize,
) -> Result<Request, (u16, &'static str)> {
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    // The head must come whole within HEAD_SECS of the connection, however slowly its bytes arrive: otherwise anyone
    // who reaches the port could hold every one of the MAX_OPEN connections with a byte now and then.
    let started = Instant::now();
    let head_end = loop {
        if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if data.len() > MAX_HEAD {
            return Err((431, "the request head is too long"));
        }
        if !wait_at_most(stream, started, HEAD_SECS) {
            return Err((408, "the request took too long to arrive"));
        }
        match stream.read(&mut buf) {
            Err(e) if timed_out(&e) => return Err((408, "the request took too long to arrive")),
            Ok(0) | Err(_) => return Err((400, "the request ended early")),
            Ok(n) => data.extend_from_slice(&buf[..n]),
        }
    };
    let head = String::from_utf8_lossy(&data[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    if method.is_empty() || !target.starts_with('/') {
        return Err((400, "not an HTTP request"));
    }
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let length: usize = match headers.get("content-length") {
        Some(text) => text
            .parse()
            .map_err(|_| (400, "content-length is not a number"))?,
        None => 0,
    };
    let path_of = target.split_once('?').map_or(target, |(path, _)| path);
    let limit = most(path_of, &headers).min(MAX_BODY);
    if let Some(id) = hook_of(path_of).filter(|_| length > limit) {
        *too_large_for = Some(id.to_string());
        // What it sends is read and dropped, up to what any request may hold and for BODY_SECS in all, so that the
        // sender reads the answer and not a connection that closed on it. Nothing of it is kept.
        let dropping = Instant::now();
        let mut left = length
            .min(MAX_BODY)
            .saturating_sub(data.len() - head_end - 4);
        while left > 0 && wait_at_most(stream, dropping, BODY_SECS) {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => left = left.saturating_sub(n),
            }
        }
        return Err((413, "the request is too large"));
    }
    if length > MAX_BODY {
        return Err((413, "the request is too large"));
    }
    if length > limit {
        return Err((413, "the request is too large: sign in first"));
    }
    let mut body = data[head_end + 4..].to_vec();
    // The body too, at a pace a slow phone keeps: some 16 KB a second, and never less than BODY_SECS.
    let body_secs = BODY_SECS + (length / (16 * 1024)) as u64;
    let body_started = Instant::now();
    while body.len() < length {
        if !wait_at_most(stream, body_started, body_secs) {
            return Err((408, "the request took too long to arrive"));
        }
        match stream.read(&mut buf) {
            Err(e) if timed_out(&e) => return Err((408, "the request took too long to arrive")),
            Ok(0) | Err(_) => return Err((400, "the request body ended early")),
            Ok(n) => body.extend_from_slice(&buf[..n]),
        }
    }
    body.truncate(length);
    let (path, query_text) = target.split_once('?').unwrap_or((target, ""));
    let query = query_text
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect();
    Ok(Request {
        method: method.to_string(),
        path: path.to_string(),
        query,
        headers,
        body,
    })
}

/// How long a request's head may take to arrive, from the connection, and its body at least, from the head.
const HEAD_SECS: u64 = 10;
const BODY_SECS: u64 = 10;

/// Set the next read to wait no later than `secs` after `since`; false when that time has passed.
/// A read that waited out the time `wait_at_most` left it: the request is late, not broken.
fn timed_out(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    )
}

fn wait_at_most(stream: &TcpStream, since: Instant, secs: u64) -> bool {
    let Some(left) = Duration::from_secs(secs).checked_sub(since.elapsed()) else {
        return false;
    };
    stream
        .set_read_timeout(Some(left.max(Duration::from_millis(1))))
        .is_ok()
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        _ => "Internal Server Error",
    }
}

/// The page may load only what this server gives it, and no other page may put it in a frame.
const PAGE_RULES: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; \
                          base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn respond(stream: &mut TcpStream, status: u16, content_type: &str, body: &[u8]) {
    respond_with(stream, status, content_type, body, "")
}

/// A response with more header lines, each ending in CRLF.
fn respond_with(stream: &mut TcpStream, status: u16, content_type: &str, body: &[u8], more: &str) {
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: {PAGE_RULES}\r\n\
         {more}Connection: close\r\n\r\n",
        reason(status),
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

/// The page's own files change only with a new build of Workroom. A browser keeps each one and asks each time
/// whether it changed (the ETag), so a page load on a phone does not fetch them again; one that takes gzip gets a copy
/// made once, about a quarter of the size.
struct Kept {
    tag: String,
    gz: Vec<u8>,
}

fn kept(body: &'static str) -> &'static Kept {
    static ALL: OnceLock<Mutex<HashMap<usize, &'static Kept>>> = OnceLock::new();
    let mut all = ALL
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    all.entry(body.as_ptr() as usize).or_insert_with(|| {
        use sha2::{Digest, Sha256};
        let sum = Sha256::digest(body.as_bytes());
        let tag = ledger::hex::hex(&sum[..12]);
        Box::leak(Box::new(Kept {
            tag,
            gz: gzip(body.as_bytes()),
        }))
    })
}

/// Does the browser take gzip? `gzip;q=0` says it does not.
fn takes_gzip(req: &Request) -> bool {
    req.headers.get("accept-encoding").is_some_and(|v| {
        v.split(',').any(|part| {
            let mut bits = part.split(';').map(str::trim);
            let gzip = bits.next().is_some_and(|n| n.eq_ignore_ascii_case("gzip"));
            let q = bits
                .find_map(|b| {
                    b.strip_prefix("q=")
                        .and_then(|q| q.trim().parse::<f32>().ok())
                })
                .unwrap_or(1.0);
            gzip && q > 0.0
        })
    })
}

/// What a request for one of the page's own files gets: the status, the extra header lines and the body.
fn kept_reply(req: &Request, body: &'static str) -> (u16, String, &'static [u8]) {
    let k = kept(body);
    let gz = takes_gzip(req);
    let tag = if gz {
        format!("\"{}-gz\"", k.tag)
    } else {
        format!("\"{}\"", k.tag)
    };
    let same = req
        .headers
        .get("if-none-match")
        .is_some_and(|t| t.split(',').any(|t| t.trim() == tag));
    let mut more = format!("Cache-Control: no-cache\r\nETag: {tag}\r\nVary: Accept-Encoding\r\n");
    if gz {
        more.push_str("Content-Encoding: gzip\r\n");
    }
    let body: &'static [u8] = match (same, gz) {
        (true, _) => b"",
        (false, true) => &k.gz,
        (false, false) => body.as_bytes(),
    };
    (if same { 304 } else { 200 }, more, body)
}

fn respond_kept(stream: &mut TcpStream, req: &Request, content_type: &str, body: &'static str) {
    let (status, more, body) = kept_reply(req, body);
    respond_cached(stream, status, content_type, body, &more, PAGE_RULES)
}

/// Like respond_with, but the caller says how long it may be kept and under which page rules.
fn respond_cached(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
    more: &str,
    rules: &str,
) {
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: {rules}\r\n\
         {more}Connection: close\r\n\r\n",
        reason(status),
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

/// gzip (RFC 1952) around the deflate miniz_oxide makes: a fixed header, then the CRC-32 and the length.
fn gzip(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];
    out.extend(miniz_oxide::deflate::compress_to_vec(data, 9));
    out.extend(crc32(data).to_le_bytes());
    out.extend((data.len() as u32).to_le_bytes());
    out
}

fn crc32(data: &[u8]) -> u32 {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *slot = c;
        }
        t
    });
    !data.iter().fold(!0u32, |c, &b| {
        table[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8)
    })
}

/// The page itself, with a fresh number used once (a nonce) for this response. The page's components may add
/// `<style>` elements (a menu's scroll lock, for one); only elements carrying this response's nonce are applied.
/// Inline `style="…"` attributes stay refused.
fn page_with_nonce(nonce: &str) -> (String, String) {
    let rules = PAGE_RULES.replacen(
        "style-src 'self';",
        &format!("style-src 'self'; style-src-elem 'self' 'nonce-{nonce}';"),
        1,
    );
    (INDEX_HTML.replace("__CSP_NONCE__", nonce), rules)
}

fn respond_page(stream: &mut TcpStream) {
    let Ok(nonce) = password::random_hex::<16>() else {
        return respond(
            stream,
            500,
            "text/plain; charset=utf-8",
            b"no random bytes for the page\n",
        );
    };
    let (page, rules) = page_with_nonce(&nonce);
    respond_cached(
        stream,
        200,
        "text/html; charset=utf-8",
        page.as_bytes(),
        "Cache-Control: no-store\r\n",
        &rules,
    )
}

fn respond_json(stream: &mut TcpStream, status: u16, body: &Value) {
    respond(
        stream,
        status,
        "application/json; charset=utf-8",
        body.to_string().as_bytes(),
    );
}

/// Is this request addressed to this machine's own loopback name, at this port?
fn addressed_here(headers: &HashMap<String, String>, port: u16) -> bool {
    let host = headers.get("host").map(String::as_str).unwrap_or("");
    [format!("127.0.0.1:{port}"), format!("localhost:{port}")]
        .iter()
        .any(|n| n == host)
}

/// Did a proxy pass this request on? A proxy on this machine may run as this user, and it must not lend its
/// connection to whoever it serves.
fn forwarded(headers: &HashMap<String, String>) -> bool {
    [
        "forwarded",
        "x-forwarded-for",
        "x-forwarded-host",
        "x-real-ip",
    ]
    .iter()
    .any(|h| headers.contains_key(*h))
}

/// Who is at the other end of a connection, as far as the kernel says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Peer {
    /// A program of the user who started Workroom, on this machine.
    Me,
    /// Something on this machine that is not shown to be this user: another account, or a connection whose owner
    /// cannot be found.
    Here,
    /// Another machine.
    Away,
}

/// Is this request straight from this user's own browser on this machine? Then it needs no sign-in, as before there
/// was a password. A request through a proxy or addressed to another name is not, even from this user.
fn own(peer: Peer, req: &Request, port: u16) -> bool {
    own_head(peer, &req.headers, port)
}

/// [`own`], from a request's head alone.
fn own_head(peer: Peer, headers: &HashMap<String, String>, port: u16) -> bool {
    peer == Peer::Me && addressed_here(headers, port) && !forwarded(headers)
}

/// Why a request that is not this user's own is refused when there is no page password.
fn without_password(peer: Peer, req: &Request, port: u16) -> &'static str {
    match peer {
        Peer::Me if !addressed_here(&req.headers, port) => {
            "Workroom answers only requests addressed to 127.0.0.1"
        }
        Peer::Me => {
            "a request passed on by a proxy needs a page password: run `workroom password set` on the machine"
        }
        Peer::Here => "this Workroom belongs to another user of this machine",
        Peer::Away => {
            "this Workroom has no page password, so it answers only its own user on its own machine: run \
             `workroom password set` there, or start it again for a new setup link"
        }
    }
}

/// If it changes something, does the request come from Workroom's own page? A page on another site can then not
/// post to it. Its origin must be the very host it is addressed to.
fn admit(req: &Request) -> Result<(), (u16, &'static str)> {
    // A read of the API from another site's page (an image, a script, a form) is refused too: some reads run
    // programs (the accounts' sign-in checks, `doctor`), and no answer is meant for another site. The browser says
    // where a request comes from (`Sec-Fetch-Site`); one that does not say is let through, as before.
    if req.path.starts_with("/api/")
        && req
            .headers
            .get("sec-fetch-site")
            .is_some_and(|s| s == "cross-site" || s == "same-site")
    {
        return Err((403, "the API answers only Workroom's own page"));
    }
    if req.method == "GET" {
        return Ok(());
    }
    if req.method != "POST" {
        return Err((405, "only GET and POST are used here"));
    }
    if !req
        .headers
        .get("content-type")
        .is_some_and(|c| c.starts_with("application/json"))
    {
        return Err((415, "send JSON (content-type: application/json)"));
    }
    if let Some(origin) = req.headers.get("origin") {
        let host = req.headers.get("host").map(String::as_str).unwrap_or("");
        if host.is_empty()
            || (*origin != format!("http://{host}") && *origin != format!("https://{host}"))
        {
            return Err((403, "changes are taken only from Workroom's own page"));
        }
    }
    if req
        .headers
        .get("sec-fetch-site")
        .is_some_and(|s| s != "same-origin" && s != "none")
    {
        return Err((403, "changes are taken only from Workroom's own page"));
    }
    Ok(())
}

fn id_of(text: &str) -> R<i64> {
    text.parse()
        .map_err(|_| no(400, format!("not an id: {text:?}")))
}

/// The body of a change to one setting, the machine's (`POST /api/settings`) or a project's
/// (`POST /api/projects/N/settings`): `{"key": K, "value": "..."}` sets it, `{"key": K, "unset": true}` takes it out
/// of the file (for a project: it then has what every project has).
fn setting_change(body: &Value) -> R<(&str, Option<&str>)> {
    let key = body["key"].as_str().unwrap_or("");
    match (&body["value"], body["unset"].as_bool().unwrap_or(false)) {
        (Value::String(v), false) => Ok((key, Some(v.as_str()))),
        (Value::Null, true) => Ok((key, None)),
        _ => Err(no(
            400,
            "send {\"key\": K, \"value\": \"...\"} to set it, or {\"key\": K, \"unset\": true} to take it out of the file",
        )),
    }
}

/// What a request that was carried out answers. A change (a POST) answers `ok: true` beside what its handler gives,
/// whatever the handler: so every change of the API answers one way (docs/architecture.md, "The HTTP API's
/// answers"). An answer that says `ok` itself, as a check of a folder does, keeps it.
fn carried_out(method: &str, mut answer: Value) -> Value {
    if method == "POST" {
        if let Some(fields) = answer.as_object_mut() {
            fields.entry("ok").or_insert(Value::Bool(true));
        }
    }
    answer
}

fn route(engine: &Arc<Engine>, req: &Request) -> R<Value> {
    let body: Value = if req.method == "POST" && !req.body.is_empty() {
        serde_json::from_slice(&req.body)
            .map_err(|_| no(400, "the request body is not valid JSON"))?
    } else {
        json!({})
    };
    let parts: Vec<&str> = req.path.trim_matches('/').split('/').collect();
    match (req.method.as_str(), parts.as_slice()) {
        ("GET", ["api", "state"]) => engine.state(),
        ("POST", ["api", "projects"]) => engine.add_project(&body),
        ("POST", ["api", "projects", "check"]) => engine.check_project(&body),
        ("POST", ["api", "projects", "scan"]) => engine.scan_projects(&body),
        ("POST", ["api", "projects", "clone"]) => engine.clone_project(&body),
        ("POST", ["api", "projects", "new-folder"]) => engine.new_folder(&body),
        ("POST", ["api", "folders"]) => engine.list_folders(&body),
        ("POST", ["api", "projects", id, "check-command"]) => {
            engine.set_check_command(id_of(id)?, &body)
        }
        ("POST", ["api", "projects", id, "rules", rule, "remove"]) => {
            engine.remove_project_rule(id_of(id)?, id_of(rule)?)
        }
        ("POST", ["api", "tasks"]) => engine.create_task(&body),
        ("POST", ["api", "proposals", id, "accept"]) => engine.accept_proposal(id_of(id)?, &body),
        ("POST", ["api", "proposals", id, "dismiss"]) => engine.dismiss_proposal(id_of(id)?),
        ("POST", ["api", "chats"]) => engine.create_chat(&body),
        ("GET", ["api", "tasks", id, "carry"]) => engine.carry_chat(id_of(id)?),
        ("GET", ["api", "tasks", id]) => engine.task_view(id_of(id)?),
        ("GET", ["api", "tasks", id, "diff"]) => engine.diff(id_of(id)?),
        // One changed file as it was and as it is, for the Changes view's previews.
        ("GET", ["api", "tasks", id, "file"]) => engine.task_file(
            id_of(id)?,
            req.query.get("path").map_or("", |q| q.as_str()),
            req.query.get("side").map_or("", |q| q.as_str()),
        ),
        // A past task's summary, for the reply box of another task (`engine::referred`).
        ("GET", ["api", "tasks", id, "summary"]) => engine.task_summary_view(id_of(id)?),
        ("POST", ["api", "tasks", id, "start"]) => engine.start_task(id_of(id)?),
        ("POST", ["api", "tasks", id, "prompt"]) => engine.prompt_or_queue(id_of(id)?, &body),
        ("POST", ["api", "tasks", id, "config"]) => engine.set_config(id_of(id)?, &body),
        ("GET", ["api", "tasks", id, "files"]) => {
            engine.task_files(id_of(id)?, req.query.get("q").map_or("", |q| q.as_str()))
        }
        ("POST", ["api", "tasks", id, "queued", q, "now"]) => {
            engine.queued_now(id_of(id)?, id_of(q)?)
        }
        ("POST", ["api", "tasks", id, "queued", q, "move"]) => {
            engine.queued_move(id_of(id)?, id_of(q)?, &body)
        }
        ("POST", ["api", "tasks", id, "queued", q, "edit"]) => {
            engine.queued_edit(id_of(id)?, id_of(q)?, &body)
        }
        ("POST", ["api", "tasks", id, "queued", q, "drop"]) => {
            engine.queued_drop(id_of(id)?, id_of(q)?)
        }
        ("POST", ["api", "tasks", id, "stop"]) => engine.stop(id_of(id)?),
        // Messages between agents (`engine::messages`): an item's, and the person's two acts on a held one.
        ("GET", ["api", "tasks", id, "messages"]) => engine.task_messages(id_of(id)?),
        ("POST", ["api", "messages", id, "release"]) => engine.release_message(id_of(id)?),
        ("POST", ["api", "messages", id, "drop"]) => engine.drop_message(id_of(id)?),
        // The bell's notices (`engine::notices`): read, cleared, nothing else.
        ("GET", ["api", "notices"]) => engine.notices_view(),
        ("GET", ["api", "news"]) => engine.news_view(),
        ("POST", ["api", "notices", what]) => engine.notices_mark(&body, what),
        // Team chats (`engine::rooms`): the person and two to six named agents in one conversation.
        ("GET", ["api", "rooms"]) => engine.rooms_view(),
        ("POST", ["api", "rooms"]) => engine.create_room(&body),
        ("GET", ["api", "rooms", id]) => engine.room_view(id_of(id)?),
        ("POST", ["api", "rooms", id, "say"]) => engine.room_say(id_of(id)?, &body),
        ("POST", ["api", "rooms", id, "stop"]) => engine.room_stop(id_of(id)?),
        ("POST", ["api", "tasks", id, "merge"]) => engine.merge(id_of(id)?, body["head"].as_str()),
        ("POST", ["api", "tasks", id, "update"]) => engine.update(id_of(id)?),
        // Push branch and Open draft PR (`engine::publish`): what would run, then what the person read and pressed.
        ("GET", ["api", "tasks", id, "publish"]) => engine.publish_view(id_of(id)?),
        ("POST", ["api", "tasks", id, "publish"]) => engine.publish(id_of(id)?, &body),
        ("POST", ["api", "tasks", id, "discard"]) => engine.discard(id_of(id)?),
        ("POST", ["api", "tasks", id, "check"]) => engine.run_check(id_of(id)?),
        ("POST", ["api", "permissions", id, "answer"]) => engine.answer(id_of(id)?, &body),
        ("GET", ["api", "record"]) => {
            let task = req.query.get("task").and_then(|t| t.parse().ok());
            let limit = req
                .query
                .get("limit")
                .and_then(|t| t.parse().ok())
                .unwrap_or(500);
            engine.record_entries(task, limit)
        }
        ("GET", ["api", "record", "actions"]) => Ok(crate::record_actions::json()),
        ("GET", ["api", "record", "verify"]) => {
            engine.verify(req.query.get("fresh").is_some_and(|v| v == "1"))
        }
        ("GET", ["api", "consent"]) => engine.consent_view(),
        ("POST", ["api", "consent"]) => engine.accept_consent(body["hash"].as_str().unwrap_or("")),
        ("GET", ["api", "settings"]) => engine.settings_view(),
        ("POST", ["api", "restart"]) => restart(engine),
        ("GET", ["api", "doctor"]) => engine.doctor_view(),
        ("GET", ["api", "agent-programs"]) => engine.agents_view(),
        // Named agents live in an organization, under its path; a project's are those of the organization it is in.
        ("GET", ["api", "projects", id, "agents"]) => engine.named_agents_of_project(id_of(id)?),
        ("GET", ["api", "orgs"]) => engine.orgs_view(),
        ("POST", ["api", "orgs"]) => engine.add_org(&body),
        ("POST", ["api", "orgs", org]) => engine.change_org(org, &body),
        ("POST", ["api", "orgs", org, "remove"]) => engine.remove_org(org),
        ("GET", ["api", "orgs", org, "agents"]) => engine.named_agents(org),
        ("POST", ["api", "orgs", org, "agents"]) => engine.add_named_agent(org, &body),
        ("POST", ["api", "orgs", org, "agents", id]) => engine.change_named_agent(org, id, &body),
        ("POST", ["api", "orgs", org, "agents", id, "remove"]) => {
            engine.remove_named_agent(org, id)
        }
        // Workflows: files of an organization, a person's move of a task, and a project's board. The workflow a
        // project's new tasks get is a key of its settings.
        ("GET", ["api", "orgs", org, "workflows"]) => engine.workflows_view(org),
        // Examples to start a workflow from: the workflow with the named agents and prompt files it names.
        ("GET", ["api", "workflow-examples"]) => engine.workflow_examples(),
        ("POST", ["api", "orgs", org, "workflow-examples", example]) => {
            engine.add_workflow_example(org, example, &body)
        }
        ("POST", ["api", "orgs", org, "workflows"]) => engine.add_workflow(org, &body),
        ("GET", ["api", "orgs", org, "workflows", id]) => engine.workflow_view(org, id),
        ("POST", ["api", "orgs", org, "workflows", id]) => engine.change_workflow(org, id, &body),
        ("POST", ["api", "orgs", org, "workflows", id, "layout"]) => {
            engine.set_workflow_layout(org, id, &body)
        }
        ("POST", ["api", "orgs", org, "workflows", id, "remove"]) => {
            engine.remove_workflow(org, id)
        }
        // Prompt files: what a workflow's steps tell their agents. A path has slashes, so it goes in the query or
        // the body, not in the address's parts.
        ("GET", ["api", "orgs", org, "prompts"]) => match req.query.get("path") {
            Some(path) => engine.prompt_view(org, path),
            None => engine.prompts_view(org),
        },
        ("POST", ["api", "orgs", org, "prompts"]) => engine.write_prompt(org, &body),
        ("POST", ["api", "orgs", org, "prompts", "remove"]) => engine.remove_prompt(org, &body),
        ("POST", ["api", "tasks", id, "move"]) => engine.move_task(id_of(id)?, &body),
        ("POST", ["api", "tasks", id, "outcome"]) => engine.pick_outcome(id_of(id)?, &body),
        ("POST", ["api", "tasks", id, "release"]) => engine.release_task(id_of(id)?),
        ("GET", ["api", "schedules"]) => engine.schedules_view(),
        ("POST", ["api", "schedules", org, workflow, id, "fire"]) => {
            engine.fire_schedule(org, workflow, id)
        }
        ("GET", ["api", "hooks"]) => engine.hooks_view(),
        ("POST", ["api", "hooks"]) => engine.add_hook(&body),
        ("POST", ["api", "hooks", id]) => engine.change_hook(id, &body),
        ("POST", ["api", "hooks", id, "remove"]) => engine.remove_hook(id),
        ("POST", ["api", "hooks", id, "secret"]) => engine.new_hook_key(id),
        ("GET", ["api", "board"]) => {
            let project = req
                .query
                .get("project")
                .ok_or_else(|| no(400, "say which project: /api/board?project=N"))?;
            engine.board(
                id_of(project)?,
                req.query.get("workflow").map(String::as_str),
            )
        }
        ("GET", ["api", "accounts"]) => engine.accounts_view(),
        ("POST", ["api", "accounts"]) => engine.add_account(&body),
        ("POST", ["api", "accounts", id]) => engine.change_account(id, &body),
        ("POST", ["api", "accounts", id, "remove"]) => engine.remove_account(id),
        ("POST", ["api", "accounts", id, "offer"]) => engine.offer_account(id, &body),
        // Budgets: limits of the person's own in the settings file, and what the meter holds.
        ("GET", ["api", "budgets"]) => engine.budgets_view(),
        ("POST", ["api", "budgets"]) => engine.add_budget(&body),
        ("POST", ["api", "budgets", id]) => engine.change_budget(id, &body),
        ("POST", ["api", "budgets", id, "remove"]) => engine.remove_budget(id),
        ("POST", ["api", "budgets", id, "allow"]) => engine.allow_budget(id, &body),
        ("GET", ["api", "usage"]) => engine.usage_view(
            req.query.get("by").map(String::as_str),
            req.query.get("since").map(String::as_str),
            req.query.get("tz").map(String::as_str),
        ),
        // Tools: the MCP servers of this machine, which a named agent's file names by their ids.
        ("GET", ["api", "mcp"]) => engine.mcp_view(),
        ("POST", ["api", "mcp"]) => engine.add_mcp(&body),
        ("POST", ["api", "mcp", id]) => engine.change_mcp(id, &body),
        ("POST", ["api", "mcp", id, "remove"]) => engine.remove_mcp(id),
        // A key account's key: kept outside every sandbox, and in no answer.
        ("POST", ["api", "accounts", id, "key"]) => engine.set_account_key(id, &body),
        ("POST", ["api", "accounts", id, "key", "remove"]) => engine.remove_account_key(id),
        ("POST", ["api", "settings"]) => {
            let (key, value) = setting_change(&body)?;
            engine.change_setting(key, value)
        }
        ("GET", ["api", "projects", id, "settings"]) => engine.project_settings_view(id_of(id)?),
        // A project's settings, and the keys of its table that are not settings: `org`, `workflow`, `intake`.
        ("POST", ["api", "projects", id, "settings"]) => {
            let (key, value) = setting_change(&body)?;
            engine.change_project_setting(id_of(id)?, key, value)
        }
        _ => Err(no(
            404,
            format!("no such endpoint: {} {}", req.method, req.path),
        )),
    }
}

/// The live stream: every event after `after`, then each new one as it happens, as server-sent events.
fn events(engine: &Arc<Engine>, req: &Request, stream: &mut TcpStream) {
    // Subscribe first, then read what is stored: an event that lands in between arrives twice and is dropped
    // by its number; none is missed.
    let live = engine.subscribe();
    let after: i64 = req
        .headers
        .get("last-event-id")
        .or(req.query.get("after"))
        .and_then(|t| t.parse().ok())
        .unwrap_or(0);
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: {PAGE_RULES}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    let mut last = after;
    let put = |stream: &mut TcpStream, id: i64, text: &str| -> bool {
        stream
            .write_all(format!("id: {id}\ndata: {text}\n\n").as_bytes())
            .and_then(|_| stream.flush())
            .is_ok()
    };
    // What is stored comes in batches; every one of them is sent, not the first alone.
    loop {
        let batch = engine.events_after(last);
        let n = batch.len();
        for e in batch {
            let id = e["id"].as_i64().unwrap_or(0);
            if !put(stream, id, &e.to_string()) {
                return;
            }
            last = last.max(id);
        }
        if n < crate::engine::EVENT_BATCH {
            break;
        }
    }
    loop {
        match live.recv_timeout(Duration::from_secs(15)) {
            Ok(text) => {
                let id = serde_json::from_str::<Value>(&text)
                    .ok()
                    .and_then(|v| v["id"].as_i64())
                    .unwrap_or(0);
                if id != 0 && id <= last {
                    continue;
                }
                if !put(stream, id, &text) {
                    return;
                }
                last = last.max(id);
            }
            Err(RecvTimeoutError::Timeout) => {
                if stream
                    .write_all(b": keep-alive\n\n")
                    .and_then(|_| stream.flush())
                    .is_err()
                {
                    return;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn asset(path: &str) -> Option<(&'static str, &'static str)> {
    match path {
        "/" | "/index.html" => Some(("text/html; charset=utf-8", INDEX_HTML)),
        "/ui.js" => Some(("text/javascript; charset=utf-8", UI_JS)),
        "/ui.css" => Some(("text/css; charset=utf-8", UI_CSS)),
        "/ui-licences.txt" => Some(("text/plain; charset=utf-8", UI_LICENCES)),
        "/signin.js" => Some(("text/javascript; charset=utf-8", SIGNIN_JS)),
        "/signin.css" => Some(("text/css; charset=utf-8", SIGNIN_CSS)),
        "/design/theme.css" => Some(("text/css; charset=utf-8", DESIGN_THEME)),
        _ => None,
    }
}

/// The name of the cookie that carries a signed-in browser's session.
const COOKIE: &str = "workroom_session";
/// How long a sign-in lasts. Every session also ends when the program stops or the password changes.
const SESSION_SECS: i64 = 7 * 24 * 3600;
/// Wrong passwords taken before the page stops checking for a while: in a minute, and in an hour.
/// They are counted for each address a guess comes from (an IPv6 address by its /64, which one network is given
/// whole), so one address cannot lock out another; all addresses together get [`TRIES_PER_HOUR_ALL`], so many
/// addresses cannot guess much faster than one. None of it ever stops this user's own browser on this machine, which
/// needs no password ([`own`]).
const TRIES_PER_MINUTE: usize = 5;
const TRIES_PER_HOUR: usize = 30;
const TRIES_PER_HOUR_ALL: usize = 300;

struct Session {
    expires: i64,
    /// The fingerprint of the password it was made under.
    under: [u8; 32],
}

/// The page password's side of the server: who has signed in, and the recent wrong guesses.
pub(crate) struct Gate {
    /// The settings file, beside which the password is kept. It is read at each sign-in and each signed-in request,
    /// so `workroom password set` or `clear` takes effect at once.
    settings_file: Option<PathBuf>,
    sessions: Mutex<HashMap<[u8; 32], Session>>,
    /// The times of recent wrong guesses, by the address they came from.
    wrong: Mutex<HashMap<String, VecDeque<i64>>>,
    /// While no password is set on an address other machines reach: the fingerprint of the one-time setup code that
    /// was printed at the start. The browser that brings it chooses the password. Used up then, or gone at the stop.
    setup: Mutex<Option<[u8; 32]>>,
    /// Held while a password is checked, so that one is checked at a time.
    checking: Mutex<()>,
}

/// What a browser elsewhere is told while the page waits for its first password.
const NO_PASSWORD_YET: &str =
    "no page password yet: open the one-time setup link printed where Workroom was started";

fn session_key(token: &str) -> [u8; 32] {
    password::fingerprint(token) // leak-gate: allow password module call, no secret
}

fn cookie_of(req: &Request) -> Option<&str> {
    cookie_in(&req.headers)
}

fn cookie_in(headers: &HashMap<String, String>) -> Option<&str> {
    headers.get("cookie")?.split(';').find_map(|pair| {
        let (name, value) = pair.trim().split_once('=')?;
        (name == COOKIE).then_some(value)
    })
}

use ledger::hex::hex;

impl Gate {
    pub(crate) fn new(settings_file: Option<PathBuf>) -> Gate {
        Gate {
            settings_file,
            sessions: Mutex::new(HashMap::new()),
            wrong: Mutex::new(HashMap::new()),
            setup: Mutex::new(None),
            checking: Mutex::new(()),
        }
    }

    /// Make the one-time setup code, in place of any earlier one, and return it to be shown in the terminal alone.
    pub(crate) fn open_setup(&self) -> Result<String, String> {
        let bytes = password::random::<16>()?; // leak-gate: allow password module call, no secret
        let code = hex(&bytes);
        let print = password::fingerprint(&code); // leak-gate: allow password module call, no secret
        *self.setup.lock().unwrap_or_else(|e| e.into_inner()) = Some(print);
        Ok(code)
    }

    /// Is a setup code waiting to be used?
    fn in_setup(&self) -> bool {
        self.setup
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// Too many wrong passwords or codes lately, from this address or from all together? Then nothing is checked
    /// for a while.
    fn too_many(&self, from: &str, at: i64) -> bool {
        too_many_in(
            &mut self.wrong.lock().unwrap_or_else(|e| e.into_inner()),
            from,
            at,
        )
    }

    /// Take one try from `from`: refused (false) when it has too many lately, else counted as wrong at once, under
    /// the same lock, before anything is checked. A right one is then forgiven ([`Gate::forgive`]). So however many
    /// sign-ins arrive together, no more are checked than the limits allow.
    fn take_try(&self, from: &str, at: i64) -> bool {
        let mut wrong = self.wrong.lock().unwrap_or_else(|e| e.into_inner());
        if too_many_in(&mut wrong, from, at) {
            return false;
        }
        wrong.entry(from.to_string()).or_default().push_back(at);
        true
    }

    /// A try taken with [`Gate::take_try`] that was right after all.
    fn forgive(&self, from: &str, at: i64) {
        let mut wrong = self.wrong.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(times) = wrong.get_mut(from) {
            if let Some(i) = times.iter().rposition(|t| *t == at) {
                times.remove(i);
            }
        }
    }

    fn guessed_wrong(&self, from: &str, at: i64) {
        self.wrong
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(from.to_string())
            .or_default()
            .push_back(at);
    }

    /// A new session under this password hash: its token, for the cookie.
    fn new_session(&self, hash: &str, at: i64) -> Result<String, (u16, String)> {
        let bytes = password::random::<32>(); // leak-gate: allow password module call, no secret
        let token = hex(&bytes.map_err(|_| (500, "no random bytes for a session".to_string()))?);
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.retain(|_, s| s.expires > at);
        sessions.insert(
            session_key(&token),
            Session {
                expires: at + SESSION_SECS,
                under: password::fingerprint(hash), // leak-gate: allow password module call, no secret
            },
        );
        Ok(token)
    }

    /// Choose the first password with the setup code. The right code, unused, and an acceptable password: `record` <!-- leak-gate: allow names the password step, no secret -->
    /// writes it down, the password is kept, the code is used up and this browser is signed in. Returns the
    /// session's token.
    fn set_up(
        &self,
        code: &str,
        given: &str,
        from: &str,
        at: i64,
        record: impl FnOnce() -> Result<(), String>,
    ) -> Result<String, (u16, String)> {
        let from = &counted_as(from);
        // Held to the end, so two browsers with the code cannot both choose.
        let mut setup = self.setup.lock().unwrap_or_else(|e| e.into_inner());
        if self.password().is_some() {
            return Err((
                409,
                "a page password is already set: sign in with it".into(),
            ));
        }
        let Some(expected) = *setup else {
            return Err((403, "the setup link was used already, or there is none: start Workroom again for a new one".into()));
        };
        if self.too_many(from, at) {
            return Err((
                429,
                "too many wrong tries: wait a minute and try again".into(),
            ));
        }
        let given_print = password::fingerprint(code); // leak-gate: allow password module call, no secret
        if given_print != expected {
            self.guessed_wrong(from, at);
            return Err((
                403,
                "that is not this start's setup link: use the one printed in the terminal".into(),
            ));
        }
        let fits = password::acceptable(given); // leak-gate: allow password module call, no secret
        fits.map_err(|why| (400, why))?;
        record().map_err(|e| {
            (
                500,
                format!("the new password could not be written to the record: {e}"),
            )
        })?;
        let kept = password::choose(self.settings_file.as_deref(), given); // leak-gate: allow password module call, no secret
        let hash = kept.map_err(|why| (500, why))?;
        *setup = None;
        self.new_session(&hash, at)
    }

    fn password(&self) -> Option<String> {
        password::stored(self.settings_file.as_deref()) // leak-gate: allow password module call, no secret
    }

    /// Has this request's browser signed in under the password that is set now?
    fn signed_in(&self, req: &Request, hash: &str, at: i64) -> bool {
        self.signed_in_with(&req.headers, hash, at)
    }

    fn signed_in_with(&self, headers: &HashMap<String, String>, hash: &str, at: i64) -> bool {
        let Some(token) = cookie_in(headers) else {
            return false;
        };
        let under = password::fingerprint(hash); // leak-gate: allow password module call, no secret
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions
            .get(&session_key(token))
            .is_some_and(|s| s.expires > at && s.under == under)
    }

    /// Check a password. Right: a new session's token. Too many wrong ones lately: refused without a check.
    fn sign_in(
        &self,
        given: &str,
        hash: &str,
        from: &str,
        at: i64,
    ) -> Result<String, (u16, String)> {
        let from = &counted_as(from);
        // Counted before it is checked, and checked one at a time: each check holds some 19 MB for a moment
        // (Argon2id), so many at once from anyone who reaches the port could take the machine's memory.
        if !self.take_try(from, at) {
            return Err((
                429,
                "too many wrong passwords: wait a minute and try again".into(),
            ));
        }
        let right = {
            let _one = self.checking.lock().unwrap_or_else(|e| e.into_inner());
            password::verify(given, hash) // leak-gate: allow password module call, no secret
        };
        if !right {
            return Err((401, "that is not the page password".into()));
        }
        self.forgive(from, at);
        self.new_session(hash, at)
    }

    fn sign_out(&self, req: &Request) {
        if let Some(token) = cookie_of(req) {
            self.sessions
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&session_key(token));
        }
    }
}

/// What a wrong try from `from` is counted under: an address by [`address_key`] (an IPv6 one by its /64), anything
/// else as it is.
fn counted_as(from: &str) -> String {
    from.parse::<IpAddr>().map_or(from.to_string(), address_key)
}

/// [`Gate::too_many`], on the table of wrong tries held already.
fn too_many_in(wrong: &mut HashMap<String, VecDeque<i64>>, from: &str, at: i64) -> bool {
    for times in wrong.values_mut() {
        while times.front().is_some_and(|t| *t <= at - 3600) {
            times.pop_front();
        }
    }
    wrong.retain(|_, times| !times.is_empty());
    let all: usize = wrong.values().map(VecDeque::len).sum();
    let Some(here) = wrong.get(from) else {
        return all >= TRIES_PER_HOUR_ALL;
    };
    let last_minute = here.iter().filter(|t| **t > at - 60).count();
    last_minute >= TRIES_PER_MINUTE || here.len() >= TRIES_PER_HOUR || all >= TRIES_PER_HOUR_ALL
}

/// The cookie line for a new session, or for ending one (`token` empty). Marked Secure when a proxy in front says the
/// browser reached it over HTTPS.
fn session_cookie(req: &Request, token: &str) -> String {
    let secure = req
        .headers
        .get("x-forwarded-proto")
        .is_some_and(|p| p.eq_ignore_ascii_case("https"));
    let age = if token.is_empty() { 0 } else { SESSION_SECS };
    format!(
        "Set-Cookie: {COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={age}{}\r\n",
        if secure { "; Secure" } else { "" }
    )
}

/// The user id that owns the other end of a connection made on this machine, read from the kernel's table of TCP
/// sockets (`/proc/net/tcp`): the row whose own address is the peer's and whose far address is Workroom's.
fn owner_in(table: &str, peer: (Ipv4Addr, u16), here: (Ipv4Addr, u16)) -> Option<u32> {
    let place = |(ip, port): (Ipv4Addr, u16)| {
        format!("{:08X}:{:04X}", u32::from_ne_bytes(ip.octets()), port)
    };
    let (local, remote) = (place(peer), place(here));
    table.lines().skip(1).find_map(|line| {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() > 7 && f[1] == local && f[2] == remote {
            f[7].parse().ok()
        } else {
            None
        }
    })
}

/// Who is at the other end of this connection. On this machine, the kernel's table of sockets names the user that
/// owns it: 127.0.0.1 is reachable by every account here, so the address alone does not say whose browser asks.
fn peer_of(stream: &TcpStream) -> Peer {
    let (Ok(peer), Ok(here)) = (stream.peer_addr(), stream.local_addr()) else {
        return Peer::Here;
    };
    match (peer.ip().to_canonical(), here.ip().to_canonical()) {
        (ip, _) if !ip.is_loopback() => Peer::Away,
        (IpAddr::V4(p), IpAddr::V4(h)) => {
            let Ok(table) = std::fs::read_to_string("/proc/net/tcp") else {
                return Peer::Here;
            };
            if owner_in(&table, (p, peer.port()), (h, here.port()))
                == Some(rustix::process::getuid().as_raw())
            {
                Peer::Me
            } else {
                Peer::Here
            }
        }
        _ => Peer::Here,
    }
}

/// The longest body a request may send, from its head. A body is read before anything is answered: only this user's
/// own request (by the rule that lets it in without a password, [`own`]), or a browser signed in now, may send a
/// large one. A proxy of this user's, or a name that was made to point at 127.0.0.1, is neither.
fn body_limit(
    gate: &Gate,
    peer: Peer,
    headers: &HashMap<String, String>,
    port: u16,
    at: i64,
) -> usize {
    let trusted = own_head(peer, headers, port)
        || gate
            .password()
            .is_some_and(|hash| gate.signed_in_with(headers, &hash, at));
    if trusted {
        MAX_BODY
    } else {
        MAX_BODY_SIGNED_OUT
    }
}

/// The longest body a request to `/hooks/ID` may send: a hook's ([`crate::hooks::MAX_BODY`]) for a hook that is
/// there, and for any other id no more than a request that has not signed in may send. Anyone may send to a hook,
/// so a made-up id must not let a stranger have the server hold more.
fn hook_body_limit(known: bool) -> usize {
    if known {
        crate::hooks::MAX_BODY
    } else {
        MAX_BODY_SIGNED_OUT
    }
}

fn handle(engine: Arc<Engine>, gate: Arc<Gate>, mut stream: TcpStream, peer: Peer, port: u16) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    // Another account on this machine is refused before it says anything, as it always was, unless a password lets
    // it sign in. Where there are hooks its request is read first: a sender on this
    // machine (a tunnel's program, under an account of its own) reaches a hook and nothing else.
    if peer == Peer::Here && gate.password().is_none() && !gate.in_setup() && !engine.has_hooks() {
        return respond_json(
            &mut stream,
            403,
            &json!({"error": without_password(peer, &Request::empty(), port)}),
        );
    }
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let most = |path: &str, headers: &HashMap<String, String>| match hook_of(path) {
        Some(id) => hook_body_limit(engine.has_hook(id)),
        None => body_limit(&gate, peer, headers, port, now()),
    };
    let req = match read_request(&mut stream, &most) {
        Ok(req) => req,
        Err((status, why, hook)) => {
            if let Some(id) = hook {
                engine.hook_too_large(&id);
            }
            return respond_json(&mut stream, status, &json!({"error": why}));
        }
    };
    // A webhook: answered before the password is asked for, to anyone, and let in by its signature alone.
    if let Some(id) = hook_of(&req.path) {
        let header = |name: &str| req.headers.get(name).map(String::as_str);
        let (status, said) = if req.method == "POST" {
            engine.hook_receive(
                id,
                header("webhook-id"),
                header("webhook-timestamp"),
                header("webhook-signature"),
                &req.body,
            )
        } else {
            (405, json!({"error": "a hook takes POST"}))
        };
        return respond_json(&mut stream, status, &said);
    }
    if !own(peer, &req, port) {
        let Some(hash) = gate.password() else {
            if gate.in_setup() {
                let from = stream_peer(&stream);
                return setting_up(&engine, &gate, &req, &mut stream, &from);
            }
            return respond_json(
                &mut stream,
                403,
                &json!({"error": without_password(peer, &req, port)}),
            );
        };
        if !gate.signed_in(&req, &hash, now()) {
            let from = stream_peer(&stream);
            return signed_out(&engine, &gate, &req, &mut stream, &hash, &from);
        }
    }
    if let Err((status, why)) = admit(&req) {
        return respond_json(&mut stream, status, &json!({"error": why}));
    }
    if req.method == "POST" && req.path == "/api/signout" {
        gate.sign_out(&req);
        let _ = engine.rec(
            "person",
            "page.sign_out",
            "page",
            json!({"from": stream_peer(&stream)}),
        );
        return respond_with(
            &mut stream,
            200,
            "application/json; charset=utf-8",
            b"{\"ok\":true,\"signed_in\":false}",
            &session_cookie(&req, ""),
        );
    }
    if req.method == "GET" && req.path == "/api/events" {
        let _ = stream.set_read_timeout(None);
        return events(&engine, &req, &mut stream);
    }
    if req.method == "GET" && req.path == "/api/health" {
        // Its own status: 503 when Workroom cannot go on with its work, so a monitor needs read nothing else.
        let health = engine.health();
        let status = if health["status"] == "fail" { 503 } else { 200 };
        return respond_json(&mut stream, status, &health);
    }
    if req.path.starts_with("/api/") {
        return match route(&engine, &req) {
            Ok(v) => respond_json(&mut stream, 200, &carried_out(&req.method, v)),
            Err(Refusal { status, text, api }) => {
                let mut answer = json!({"error": text});
                if let Some(api) = api {
                    answer["api"] = api;
                }
                respond_json(&mut stream, status, &answer)
            }
        };
    }
    match asset(&req.path).filter(|_| req.method == "GET") {
        Some(_) if matches!(req.path.as_str(), "/" | "/index.html") => respond_page(&mut stream),
        Some((kind, text)) => respond_kept(&mut stream, &req, kind, text),
        None => respond(
            &mut stream,
            404,
            "text/plain; charset=utf-8",
            b"not found\n",
        ),
    }
}

fn stream_peer(stream: &TcpStream) -> String {
    stream
        .peer_addr()
        .map(|a| a.ip().to_canonical().to_string())
        .unwrap_or_default()
}

/// A request that needs the password and has not signed in: the sign-in page and what it needs, the sign-in
/// itself, and nothing else.
fn signed_out(
    engine: &Arc<Engine>,
    gate: &Gate,
    req: &Request,
    stream: &mut TcpStream,
    hash: &str,
    from: &str,
) {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/" | "/index.html") => respond(
            stream,
            200,
            "text/html; charset=utf-8",
            SIGNIN_HTML.as_bytes(),
        ),
        ("GET", "/signin.js" | "/signin.css" | "/design/theme.css") => {
            if let Some((kind, text)) = asset(&req.path) {
                respond(stream, 200, kind, text.as_bytes())
            }
        }
        ("GET", "/api/signin") => respond_json(stream, 200, &json!({"password_set": true})),
        ("POST", "/api/setup") => respond_json(
            stream,
            409,
            &json!({"error": "a page password is already set: sign in with it"}),
        ),
        ("POST", "/api/signin") => {
            if let Err((status, why)) = admit(req) {
                return respond_json(stream, status, &json!({"error": why}));
            }
            let given: Value = serde_json::from_slice(&req.body).unwrap_or_default();
            match gate.sign_in(given["password"].as_str().unwrap_or(""), hash, from, now()) {
                Ok(token) => {
                    // A sign-in that is not in the record does not count.
                    if let Err(e) =
                        engine.rec("person", "page.sign_in", "page", json!({"from": from}))
                    {
                        gate.sign_out(&Request::with_cookie(&token));
                        return respond_json(
                            stream,
                            500,
                            &json!({"error": format!("the sign-in could not be written to the record: {e}")}),
                        );
                    }
                    respond_with(
                        stream,
                        200,
                        "application/json; charset=utf-8",
                        b"{\"ok\":true,\"signed_in\":true}",
                        &session_cookie(req, &token),
                    )
                }
                Err((status, why)) => respond_json(stream, status, &json!({"error": why})),
            }
        }
        (_, path) if path.starts_with("/api/") => {
            respond_json(stream, 401, &json!({"error": "sign in first"}))
        }
        _ => respond(stream, 401, "text/plain; charset=utf-8", b"sign in first\n"),
    }
}

/// A request from elsewhere while the page waits for its first password: the page that chooses it, what that page
/// needs, the choosing itself with the setup code, and nothing else.
fn setting_up(
    engine: &Arc<Engine>,
    gate: &Gate,
    req: &Request,
    stream: &mut TcpStream,
    from: &str,
) {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/" | "/index.html") => respond(
            stream,
            200,
            "text/html; charset=utf-8",
            SIGNIN_HTML.as_bytes(),
        ),
        ("GET", "/signin.js" | "/signin.css" | "/design/theme.css") => {
            if let Some((kind, text)) = asset(&req.path) {
                respond(stream, 200, kind, text.as_bytes())
            }
        }
        ("GET", "/api/signin") => respond_json(stream, 200, &json!({"password_set": false})),
        ("POST", "/api/setup") => {
            if let Err((status, why)) = admit(req) {
                return respond_json(stream, status, &json!({"error": why}));
            }
            let given: Value = serde_json::from_slice(&req.body).unwrap_or_default();
            let chosen = gate.set_up(
                given["code"].as_str().unwrap_or(""),
                given["password"].as_str().unwrap_or(""),
                from,
                now(),
                || {
                    engine
                        .rec(
                            "person",
                            "page.password_chosen",
                            "page",
                            json!({"from": from, "with": "setup link"}),
                        )
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                },
            );
            match chosen {
                Ok(token) => respond_with(
                    stream,
                    200,
                    "application/json; charset=utf-8",
                    b"{\"ok\":true,\"signed_in\":true}",
                    &session_cookie(req, &token),
                ),
                Err((status, why)) => respond_json(stream, status, &json!({"error": why})),
            }
        }
        (_, path) if path.starts_with("/api/") => {
            respond_json(stream, 401, &json!({"error": NO_PASSWORD_YET}))
        }
        _ => respond(
            stream,
            401,
            "text/plain; charset=utf-8",
            format!("{NO_PASSWORD_YET}\n").as_bytes(),
        ),
    }
}

impl Request {
    /// A request with nothing in it, for a refusal made before one is read.
    fn empty() -> Request {
        Request {
            method: String::new(),
            path: String::new(),
            query: HashMap::new(),
            headers: HashMap::new(),
            body: Vec::new(),
        }
    }

    fn with_cookie(token: &str) -> Request {
        let mut r = Request::empty();
        r.headers
            .insert("cookie".into(), format!("{COOKIE}={token}"));
        r
    }
}

struct Args {
    home: Option<String>,
    host: Option<String>,
    port: Option<u16>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut out = Args {
        home: None,
        host: None,
        port: None,
    };
    let mut words = crate::cmdline::Words::new(args);
    while let Some(word) = words.next() {
        match word {
            "--home" => out.home = Some(words.value(word)?),
            "--host" => out.host = Some(words.value(word)?),
            "--port" => {
                out.port = Some(
                    words
                        .value(word)?
                        .parse()
                        .map_err(|_| "--port needs a number".to_string())?,
                )
            }
            other => {
                return Err(format!(
                    "unknown word {other}; usage: workroom start [--home DIR] [--host ADDRESS] [--port N]"
                ))
            }
        }
    }
    Ok(out)
}

/// How this program was started: the words after `start`, and the port it listens on. A restart from the page starts it
/// again with them.
static STARTED: OnceLock<(Vec<String>, u16)> = OnceLock::new();

/// The port the page listens on, once it does (the one it was given, or the one the system chose for `--port 0`).
pub(crate) fn listening_port() -> Option<u16> {
    STARTED.get().map(|s| s.1)
}

/// Start this program again, in this process, with the same words and environment, so that saved settings are used.
/// Refused while an agent or a check is at work, and when the settings would stop the next start: the page would
/// then be gone until someone starts it in a terminal. Answers first, then replaces the process.
fn restart(engine: &Arc<Engine>) -> R<Value> {
    if let Some(busy) = engine.restart_blocked()? {
        return Err(no(409, format!("Not restarted: {busy}.")));
    }
    let (words, listening) = STARTED.get().cloned().ok_or(no(
        500,
        "Not restarted: how this program was started is not known",
    ))?;
    let given = parse_args(&words).map_err(|e| no(500, format!("Not restarted: {e}")))?;
    let s = Settings::load().map_err(|e| no(409, format!("Not restarted: {e}")))?;
    settings::check_all(&s, None).map_err(|e| no(409, format!("Not restarted: {e}")))?;
    let host = settings::host(given.host.clone(), &s)
        .map_err(|e| no(409, format!("Not restarted: {e}")))?;
    // A start on any free port (`--port 0`) comes back on the port it has now, so the page finds it again.
    let mut words = words;
    if given.port == Some(0) {
        if let Some(i) = words.iter().position(|w| w == "--port") {
            words[i + 1] = listening.to_string();
        }
    }
    let port = match given.port {
        Some(0) => listening,
        _ => settings::port(given.port, &s).map_err(|e| no(409, format!("Not restarted: {e}")))?,
    };
    if port != listening {
        TcpListener::bind((host, port)).map_err(|e| {
            no(
                409,
                format!("Not restarted: the new port {port} cannot be listened on ({e})"),
            )
        })?;
    }
    let exe = std::env::current_exe().map_err(|e| no(500, format!("Not restarted: {e}")))?;
    // A program replaced on disk while it ran is named "PATH (deleted)": the new one at PATH is started.
    let exe = PathBuf::from(
        exe.to_string_lossy()
            .trim_end_matches(" (deleted)")
            .to_string(),
    );
    let me = engine.clone();
    std::thread::Builder::new()
        .name("restart".into())
        .spawn(move || {
            // Long enough for the answer to reach the page.
            std::thread::sleep(Duration::from_millis(300));
            match me.prepare_restart("settings saved on the page") {
                Ok(_held) => {
                    use std::os::unix::process::CommandExt;
                    println!("Workroom starts again, as asked on the page.");
                    let e = std::process::Command::new(&exe)
                        .arg("start")
                        .args(&words)
                        .exec();
                    eprintln!("workroom: the restart failed: {e}");
                    std::process::exit(1);
                }
                Err(e) => eprintln!("workroom: {}", e.text),
            }
        })
        .map_err(|e| no(500, format!("Not restarted: {e}")))?;
    Ok(json!({"restarting": true, "port": port}))
}

fn start(words: &[String]) -> Result<(), String> {
    let args = parse_args(words)?;
    let settings = Settings::load()?;
    let flags: Vec<(&'static str, String)> = [
        args.home.clone().map(|h| ("home", h)),
        args.host.clone().map(|h| ("host", h)),
        args.port.map(|p| ("port", p.to_string())),
    ]
    .into_iter()
    .flatten()
    .collect();
    let settings_at_start = settings.resolve(&flags);
    let user_home = crate::paths::user_home();
    let home = crate::paths::data_folder(args.home, &settings)?;
    let port = settings::port(args.port, &settings)?;
    // Another address than this machine's own asks every other browser for the page password, with no flag to go
    // without one. With none set yet, the start prints a one-time link to choose it.
    let host = settings::host(args.host.clone(), &settings)?;
    let exe =
        std::env::current_exe().map_err(|e| format!("cannot find this program's own path: {e}"))?;
    let fence_bin = exe.with_file_name("workroom-fence");
    // What every agent needs from this machine. A task would fail without it, later and with less to go on.
    let machine = doctor::machine(&fence_bin, &doctor::Places::system());
    if doctor::blocking(&machine) > 0 {
        let failed: Vec<doctor::Check> = machine
            .into_iter()
            .filter(|c| c.status == doctor::Status::Fail)
            .collect();
        return Err(format!(
            "this machine is not ready for agents:\n{}Run `workroom doctor` for every check.",
            doctor::render(&failed)
        ));
    }
    let agents = settings::Agents::of(&settings, user_home.as_deref(), &home)?;
    for why in &agents.left_out {
        eprintln!("workroom: warning: {why}");
    }
    let listener = TcpListener::bind((host, port)).map_err(|e| {
        format!(
            "cannot listen on {}: {e} (is another Workroom running? try --port)",
            shown_at(host, port)
        )
    })?;
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    let _ = STARTED.set((words.to_vec(), port));
    let program = agents.every.program.display().to_string();
    let engine = Engine::open(
        home.clone(),
        Config {
            fence_bin,
            program_bin: exe,
            agents,
            flags,
            settings_at_start,
        },
    )?;
    // 0.0.0.0 takes 127.0.0.1 as well, so this machine's own browser keeps its usual address.
    let here = match host {
        IpAddr::V4(v4) if v4.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        _ => host,
    };
    println!(
        "Workroom {} is at http://{}/",
        env!("CARGO_PKG_VERSION"),
        shown_at(here, port)
    );
    let gate = Arc::new(Gate::new(settings.path.clone()));
    if !host.is_loopback() {
        println!(
            "  open to other machines on {}: a browser there signs in with the page password",
            shown_at(host, port)
        );
        if gate.password().is_none() {
            let code = gate.open_setup()?;
            let at = outward(host).map_or("THIS-MACHINE".to_string(), |ip| shown_at(ip, port));
            println!("  no page password yet: open this link once, in the browser you will use, to choose one");
            println!(
                "  (it works until it is used or Workroom stops; only this terminal shows it):"
            );
            println!("  http://{at}/#setup={code}");
        }
    }
    println!("  home:  {}", home.display());
    println!("  agent: {program} (in a bubblewrap sandbox)");
    println!("  check the record: {}", engine.verify_command());
    if engine.require_consent().is_err() {
        println!("  before an agent starts: read \"Before you start\" on the page, or run `workroom setup`");
    }
    let open = Arc::new(Slots::default());
    for conn in listener.incoming() {
        let Ok(stream) = conn else { continue };
        // Over the cap, the connection is closed unanswered: answering would take the thread it has no room for.
        // Who it is decides how many it may hold: this user's own programs on this machine have room kept for
        // them; any other address has its share. (A proxy on this machine running as this user is counted as this
        // user: whoever it serves shares that room, and the proxy's own limits are what holds them apart.)
        let peer = peer_of(&stream);
        let from = match peer {
            Peer::Me => None,
            _ => Some(
                stream
                    .peer_addr()
                    .map_or(String::new(), |a| address_key(a.ip())),
            ),
        };
        let Some(slot) = open.take(from.as_deref()) else {
            continue;
        };
        let (engine, gate) = (engine.clone(), gate.clone());
        let _ = std::thread::Builder::new()
            .name("http".into())
            .spawn(move || {
                let _slot = slot;
                handle(engine, gate, stream, peer, port)
            });
    }
    Ok(())
}

/// The connections being served, by whom.
#[derive(Default)]
struct Slots {
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    /// Every connection served now.
    all: usize,
    /// Those from addresses not this user's own, by [`address_key`].
    by: HashMap<String, usize>,
}

/// One of the [`MAX_OPEN`] connections served at once, given back when dropped.
struct Slot {
    slots: Arc<Slots>,
    from: Option<String>,
}

impl Slots {
    /// A slot for a connection from `from`: None for this user's own program on this machine, which may take every
    /// slot; else the address it comes from ([`address_key`]), which holds at most [`MAX_OPEN_PER_ADDRESS`], while
    /// all such addresses together leave [`KEPT_FOR_ME`] free.
    fn take(self: &Arc<Self>, from: Option<&str>) -> Option<Slot> {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        if held.all >= MAX_OPEN {
            return None;
        }
        if let Some(from) = from {
            let others: usize = held.by.values().sum();
            let here = held.by.get(from).copied().unwrap_or(0);
            if others >= MAX_OPEN - KEPT_FOR_ME || here >= MAX_OPEN_PER_ADDRESS {
                return None;
            }
            *held.by.entry(from.to_string()).or_default() += 1;
        }
        held.all += 1;
        Some(Slot {
            slots: self.clone(),
            from: from.map(str::to_string),
        })
    }

    #[cfg(test)]
    fn open(&self) -> usize {
        self.held.lock().unwrap_or_else(|e| e.into_inner()).all
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut held = self.slots.held.lock().unwrap_or_else(|e| e.into_inner());
        held.all -= 1;
        if let Some(from) = &self.from {
            if let Some(n) = held.by.get_mut(from) {
                *n -= 1;
                if *n == 0 {
                    held.by.remove(from);
                }
            }
        }
    }
}

/// The address a connection is counted under: an IPv4 address as it is, an IPv6 one by its /64, the block one
/// network is given, so that the many addresses of one network count as one.
fn address_key(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            let s = v6.segments();
            format!("{}/64", Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0))
        }
    }
}

/// The address other machines most likely reach this one at, for the setup link: the address given, or for "every
/// address" the one this machine's default route leaves from. Asking the kernel which address a UDP socket would
/// use sends nothing. None when there is no such route.
fn outward(host: IpAddr) -> Option<IpAddr> {
    if !host.is_unspecified() {
        return Some(host);
    }
    // documentation addresses (RFC 5737, RFC 3849): never answered, only routed
    let (any, probe): (IpAddr, IpAddr) = match host {
        IpAddr::V4(_) => (
            Ipv4Addr::UNSPECIFIED.into(),
            Ipv4Addr::new(192, 0, 2, 1).into(),
        ),
        IpAddr::V6(_) => (
            Ipv6Addr::UNSPECIFIED.into(),
            Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1).into(),
        ),
    };
    let socket = UdpSocket::bind((any, 0)).ok()?;
    socket.connect((probe, 9)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

/// An address and port as a browser writes them: an IPv6 address in brackets.
fn shown_at(host: IpAddr, port: u16) -> String {
    match host {
        IpAddr::V6(v6) => format!("[{v6}]:{port}"),
        IpAddr::V4(v4) => format!("{v4}:{port}"),
    }
}

/// `workroom start`: serve the page until the process is ended.
pub fn main(args: &[String]) -> ExitCode {
    match start(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => crate::cmdline::failed("start", why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_reads_its_options_and_says_what_is_wrong_with_them() {
        let read =
            |words: &[&str]| parse_args(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>());
        let a = read(&["--port", "0", "--home", "--host", "--host", "::1"]).unwrap();
        assert_eq!(
            (a.home.as_deref(), a.host.as_deref(), a.port),
            (Some("--host"), Some("::1"), Some(0))
        );
        let why = |words: &[&str]| read(words).err().unwrap();
        assert_eq!(why(&["--home"]), "--home needs a value");
        assert_eq!(why(&["--port"]), "--port needs a value");
        assert_eq!(why(&["--port", "x"]), "--port needs a number");
        assert_eq!(
            why(&["x"]),
            "unknown word x; usage: workroom start [--home DIR] [--host ADDRESS] [--port N]"
        );
    }

    #[test]
    fn a_connection_is_owned_by_the_user_the_kernel_names_for_it() {
        // two clients of a Workroom on port 7480 (0x1D38): port 40000 (0x9C40) is uid 1000's, port 40001 is uid 1001's
        let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
             0: 0100007F:1D38 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 11 1 0 100 0 0 10 0\n\
             1: 0100007F:9C40 0100007F:1D38 01 00000000:00000000 00:00000000 00000000  1000        0 12 1 0 20 4 30 10 -1\n\
             2: 0100007F:9C41 0100007F:1D38 01 00000000:00000000 00:00000000 00000000  1001        0 13 1 0 20 4 30 10 -1\n";
        let lo = Ipv4Addr::LOCALHOST;
        if cfg!(target_endian = "little") {
            assert_eq!(owner_in(table, (lo, 40000), (lo, 7480)), Some(1000));
            assert_eq!(owner_in(table, (lo, 40001), (lo, 7480)), Some(1001));
        }
        assert_eq!(owner_in(table, (lo, 40002), (lo, 7480)), None);
        assert_eq!(owner_in(table, (lo, 40000), (lo, 7481)), None);
    }

    #[test]
    fn every_change_answers_ok() {
        let view = json!({"settings": [], "said": "saved"});
        assert_eq!(carried_out("POST", view.clone())["ok"], json!(true));
        assert_eq!(
            carried_out("GET", view.clone()),
            view,
            "a read is answered as its handler gives it"
        );
        let check = json!({"ok": false, "checks": []});
        assert_eq!(
            carried_out("POST", check.clone()),
            check,
            "an answer's own ok is kept"
        );
        assert_eq!(carried_out("POST", json!([1, 2])), json!([1, 2]));
    }

    #[test]
    fn a_setting_change_is_read_one_way_for_the_machine_and_a_project() {
        let set = json!({"key": "workflow", "value": "build"});
        assert_eq!(setting_change(&set).unwrap(), ("workflow", Some("build")));
        let unset = json!({"key": "org", "unset": true});
        assert_eq!(setting_change(&unset).unwrap(), ("org", None));
        for wrong in [
            json!({"key": "org"}),
            json!({"key": "org", "value": 3}),
            json!({"key": "org", "value": "x", "unset": true}),
        ] {
            assert_eq!(setting_change(&wrong).unwrap_err().status, 400, "{wrong}");
        }
    }

    #[test]
    fn this_users_own_connection_is_let_in() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let _client = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let (server_side, _) = listener.accept().unwrap();
        assert_eq!(peer_of(&server_side), Peer::Me);
    }

    fn req(method: &str, headers: &[(&str, &str)]) -> Request {
        Request {
            method: method.into(),
            path: "/api/state".into(),
            query: HashMap::new(),
            headers: headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            body: Vec::new(),
        }
    }

    #[test]
    fn only_this_users_own_requests_to_this_machine_go_without_a_password() {
        assert!(own(
            Peer::Me,
            &req("GET", &[("host", "127.0.0.1:7480")]),
            7480
        ));
        assert!(own(
            Peer::Me,
            &req("GET", &[("host", "localhost:7480")]),
            7480
        ));
        for host in ["evil.example:7480", "127.0.0.1:7481", "127.0.0.1", ""] {
            let r = req("GET", &[("host", host)]);
            assert!(!own(Peer::Me, &r, 7480), "{host}");
            assert_eq!(
                without_password(Peer::Me, &r, 7480),
                "Workroom answers only requests addressed to 127.0.0.1"
            );
        }
        // a proxy on this machine, running as this user, does not lend it its connection
        for h in [
            "x-forwarded-for",
            "forwarded",
            "x-real-ip",
            "x-forwarded-host",
        ] {
            let r = req("GET", &[("host", "127.0.0.1:7480"), (h, "203.0.113.9")]);
            assert!(!own(Peer::Me, &r, 7480), "{h}");
            assert!(without_password(Peer::Me, &r, 7480).contains("workroom password set"));
        }
        let r = req("GET", &[("host", "127.0.0.1:7480")]);
        assert!(
            !own(Peer::Here, &r, 7480),
            "another account on this machine"
        );
        assert!(!own(Peer::Away, &r, 7480), "another machine");
        assert!(without_password(Peer::Here, &r, 7480).contains("another user"));
        assert!(without_password(Peer::Away, &r, 7480).contains("no page password"));
    }

    #[test]
    fn a_change_is_taken_only_as_json_from_its_own_page() {
        let host = ("host", "127.0.0.1:7480");
        let json = ("content-type", "application/json");
        assert!(admit(&req("GET", &[host])).is_ok());
        assert!(admit(&req("POST", &[host, json])).is_ok());
        assert!(admit(&req(
            "POST",
            &[host, json, ("origin", "http://127.0.0.1:7480")]
        ))
        .is_ok());
        assert_eq!(admit(&req("POST", &[host])).unwrap_err().0, 415);
        assert_eq!(
            admit(&req("POST", &[host, ("content-type", "text/plain")]))
                .unwrap_err()
                .0,
            415
        );
        assert_eq!(
            admit(&req(
                "POST",
                &[host, json, ("origin", "http://evil.example")]
            ))
            .unwrap_err()
            .0,
            403
        );
        assert_eq!(
            admit(&req(
                "POST",
                &[host, json, ("sec-fetch-site", "cross-site")]
            ))
            .unwrap_err()
            .0,
            403
        );
        assert_eq!(admit(&req("DELETE", &[host, json])).unwrap_err().0, 405);
        // A read of the API from another site's page (an image pointed at it) is refused; the page's own reads and
        // a request that does not say where it comes from are not.
        for from in ["cross-site", "same-site"] {
            assert_eq!(
                admit(&req("GET", &[host, ("sec-fetch-site", from)]))
                    .unwrap_err()
                    .0,
                403
            );
        }
        for from in ["same-origin", "none"] {
            assert!(admit(&req("GET", &[host, ("sec-fetch-site", from)])).is_ok());
        }
        // behind a proxy, the page's own origin is the name the browser used
        let away = ("host", "workroom.example.org");
        assert!(admit(&req(
            "POST",
            &[away, json, ("origin", "https://workroom.example.org")]
        ))
        .is_ok());
        assert!(admit(&req(
            "POST",
            &[away, json, ("origin", "http://workroom.example.org")]
        ))
        .is_ok());
        assert_eq!(
            admit(&req(
                "POST",
                &[away, json, ("origin", "https://evil.example")]
            ))
            .unwrap_err()
            .0,
            403
        );
        assert_eq!(
            admit(&req("POST", &[json, ("origin", "http://")]))
                .unwrap_err()
                .0,
            403,
            "no host, no origin to match"
        );
    }

    #[test]
    fn a_browser_signs_in_with_the_password_and_its_session_ends_when_the_password_changes() {
        let gate = Gate::new(None);
        let hash = password::hash("the page password").unwrap();
        let t0 = 1_000_000;
        assert_eq!(
            gate.sign_in("not it", &hash, "192.0.2.1", t0)
                .unwrap_err()
                .0,
            401
        );
        let token = gate
            .sign_in("the page password", &hash, "192.0.2.1", t0)
            .unwrap();
        assert_eq!(token.len(), 64);
        let mut with = req(
            "GET",
            &[("cookie", &format!("theme=dark; {COOKIE}={token}"))],
        );
        assert!(gate.signed_in(&with, &hash, t0));
        assert!(!gate.signed_in(&req("GET", &[]), &hash, t0), "no cookie");
        with.headers
            .insert("cookie".into(), format!("{COOKIE}={}", "0".repeat(64)));
        assert!(!gate.signed_in(&with, &hash, t0), "a made-up token");
        let with = Request::with_cookie(&token);
        let other = password::hash("a new page password").unwrap();
        assert!(
            !gate.signed_in(&with, &other, t0),
            "a changed password ends it"
        );
        assert!(
            !gate.signed_in(&with, &hash, t0 + SESSION_SECS),
            "a session lasts a week"
        );
        gate.sign_out(&with);
        assert!(!gate.signed_in(&with, &hash, t0), "signed out");
    }

    #[test]
    fn wrong_passwords_are_checked_only_so_often() {
        let gate = Gate::new(None);
        let hash = password::hash("the page password").unwrap();
        let t0 = 1_000_000;
        for i in 0..TRIES_PER_MINUTE {
            assert_eq!(
                gate.sign_in("guess", &hash, "192.0.2.1", t0 + i as i64)
                    .unwrap_err()
                    .0,
                401
            );
        }
        assert_eq!(
            gate.sign_in("the page password", &hash, "192.0.2.1", t0 + 10)
                .unwrap_err()
                .0,
            429,
            "not even the right one is checked for now"
        );
        assert!(
            gate.sign_in("the page password", &hash, "192.0.2.1", t0 + 70)
                .is_ok(),
            "a minute later it is"
        );
    }

    #[test]
    fn one_address_guessing_wrong_does_not_lock_out_another() {
        let gate = Gate::new(None);
        let hash = password::hash("the page password").unwrap();
        let t0 = 1_000_000;
        for i in 0..TRIES_PER_MINUTE {
            let _ = gate.sign_in("guess", &hash, "192.0.2.66", t0 + i as i64);
        }
        assert_eq!(
            gate.sign_in("the page password", &hash, "192.0.2.66", t0 + 10)
                .unwrap_err()
                .0,
            429,
            "the guessing address waits"
        );
        assert!(
            gate.sign_in("the page password", &hash, "192.0.2.7", t0 + 10)
                .is_ok(),
            "another address signs in"
        );
        // Many addresses together still get no more than so many guesses an hour.
        let gate = Gate::new(None);
        for i in 0..TRIES_PER_HOUR_ALL {
            gate.guessed_wrong(&format!("guesser-{i}"), t0);
        }
        assert_eq!(
            gate.sign_in("the page password", &hash, "192.0.2.7", t0 + 1)
                .unwrap_err()
                .0,
            429
        );
        assert!(
            gate.sign_in("the page password", &hash, "192.0.2.7", t0 + 3601)
                .is_ok(),
            "an hour later they are forgotten"
        );
    }

    /// One IPv6 network has more addresses than anyone could guess from: its guesses are counted together, by its
    /// /64, and another network's are not.
    #[test]
    fn wrong_passwords_from_one_ipv6_network_are_counted_together() {
        let gate = Gate::new(None);
        let hash = password::hash("the page password").unwrap();
        let t0 = 1_000_000;
        for i in 0..TRIES_PER_MINUTE {
            let from = format!("2001:db8:1:2::{:x}", i + 1);
            assert_eq!(gate.sign_in("guess", &hash, &from, t0).unwrap_err().0, 401);
        }
        assert_eq!(
            gate.sign_in("guess", &hash, "2001:db8:1:2:ffff::99", t0 + 1)
                .unwrap_err()
                .0,
            429,
            "a new address of the same network waits too"
        );
        assert!(gate
            .sign_in("the page password", &hash, "2001:db8:1:3::1", t0 + 1)
            .is_ok());
        // The same for the setup code.
        let gate = Gate::new(None);
        let code = gate.open_setup().unwrap();
        for i in 0..TRIES_PER_MINUTE {
            let from = format!("2001:db8:1:2::{:x}", i + 1);
            let _ = gate.set_up("guess", "a long enough password", &from, t0, || Ok(()));
        }
        assert_eq!(
            gate.set_up(
                &code,
                "a long enough password",
                "2001:db8:1:2::77",
                t0 + 1,
                || Ok(())
            )
            .unwrap_err()
            .0,
            429
        );
    }

    #[test]
    fn a_browser_that_has_not_signed_in_may_send_only_a_small_body() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        let send = |len: usize, cookie: &str| {
            let mut c = TcpStream::connect(at).unwrap();
            let head = format!(
                "POST /api/signin HTTP/1.1\r\nHost: x\r\nCookie: {cookie}\r\nContent-Length: {len}\r\n\r\n"
            );
            c.write_all(head.as_bytes()).unwrap();
            c.shutdown(std::net::Shutdown::Write).unwrap();
            // Only the head: a request refused for its length is refused before its body is read.
            let (mut s, _) = listener.accept().unwrap();
            let most = |_: &str, h: &HashMap<String, String>| {
                if cookie_in(h) == Some("good") {
                    MAX_BODY
                } else {
                    MAX_BODY_SIGNED_OUT
                }
            };
            read_request(&mut s, &most)
                .err()
                .map(|(status, why, _)| (status, why))
        };
        assert_eq!(
            send(MAX_BODY_SIGNED_OUT + 1, &format!("{COOKIE}=bad")),
            Some((413, "the request is too large: sign in first"))
        );
        let signed = send(MAX_BODY_SIGNED_OUT + 1, &format!("{COOKIE}=good"));
        assert_ne!(
            signed.map(|e| e.0),
            Some(413),
            "a signed-in browser may send more"
        );
    }

    /// The large body is this user's own request's alone, by the same rule that lets it in without a password
    /// ([`own`]): not this user's program passing on another's (a proxy), nor one addressed to another name.
    #[test]
    fn only_a_request_that_is_this_users_own_may_send_a_large_body() {
        let gate = Gate::new(None);
        let headers = |h: &[(&str, &str)]| req("POST", h).headers;
        let here = ("host", "127.0.0.1:7480");
        assert_eq!(
            body_limit(&gate, Peer::Me, &headers(&[here]), 7480, 0),
            MAX_BODY
        );
        for (peer, h) in [
            (
                Peer::Me,
                headers(&[here, ("x-forwarded-for", "203.0.113.9")]),
            ),
            (Peer::Me, headers(&[here, ("forwarded", "for=203.0.113.9")])),
            (Peer::Me, headers(&[("host", "rebound.example:7480")])),
            (Peer::Me, headers(&[])),
            (Peer::Here, headers(&[here])),
            (Peer::Away, headers(&[here])),
        ] {
            assert_eq!(
                body_limit(&gate, peer, &h, 7480, 0),
                MAX_BODY_SIGNED_OUT,
                "{peer:?} {h:?}"
            );
        }
    }

    #[test]
    fn only_so_many_connections_are_served_at_once() {
        let open = Arc::new(Slots::default());
        let slots: Vec<Slot> = (0..MAX_OPEN).map(|_| open.take(None).unwrap()).collect();
        assert!(open.take(None).is_none(), "one more is closed");
        drop(slots);
        assert_eq!(open.open(), 0);
        assert!(open.take(None).is_some(), "and taken again once they end");
    }

    /// One address that holds its connections open (a byte now and then, as slowly as the deadlines let it) gets
    /// only its share; other addresses together leave room that only this user's own connections may take.
    #[test]
    fn one_address_cannot_hold_every_connection_and_this_user_always_gets_one() {
        let open = Arc::new(Slots::default());
        let slow = address_key("192.0.2.66".parse().unwrap());
        let held: Vec<Slot> = std::iter::from_fn(|| open.take(Some(&slow)))
            .take(MAX_OPEN)
            .collect();
        assert_eq!(
            held.len(),
            MAX_OPEN_PER_ADDRESS,
            "one address gets its share"
        );
        assert!(
            open.take(Some("192.0.2.7")).is_some(),
            "another address still gets in"
        );
        assert!(open.take(None).is_some(), "and this user");
        // The addresses of one IPv6 network count as one.
        let a = address_key("2001:db8:1:2::1".parse().unwrap());
        let b = address_key("2001:db8:1:2:ffff::9".parse().unwrap());
        assert_eq!(a, b);
        assert_ne!(a, address_key("2001:db8:1:3::1".parse().unwrap()));
        assert_eq!(
            address_key("::ffff:192.0.2.9".parse().unwrap()),
            "192.0.2.9"
        );
        // Many addresses together fill all but the room kept for this user.
        let open = Arc::new(Slots::default());
        let mut others = Vec::new();
        for i in 0.. {
            let from = format!("198.51.100.{i}");
            match open.take(Some(&from)) {
                Some(slot) => others.push(slot),
                None => break,
            }
        }
        assert_eq!(others.len(), MAX_OPEN - KEPT_FOR_ME);
        let mine: Vec<Slot> = std::iter::from_fn(|| open.take(None))
            .take(MAX_OPEN)
            .collect();
        assert_eq!(
            mine.len(),
            KEPT_FOR_ME,
            "this user's own connections get the room kept"
        );
        assert!(open.take(None).is_none() && open.take(Some("203.0.113.1")).is_none());
        drop(others);
        drop(mine);
        assert_eq!(open.open(), 0);
    }

    /// Many sign-ins that arrive together are counted before any is checked: no more are checked than the limit, and
    /// a right one is not counted against its address.
    #[test]
    fn sign_ins_that_arrive_together_are_checked_no_more_than_the_limit() {
        let gate = Arc::new(Gate::new(None));
        let hash = password::hash("the page password").unwrap();
        let t0 = 1_000_000;
        let answers: Vec<u16> = (0..20)
            .map(|_| {
                let (gate, hash) = (gate.clone(), hash.clone());
                std::thread::spawn(move || {
                    gate.sign_in("guess", &hash, "192.0.2.5", t0).unwrap_err().0
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect();
        assert_eq!(
            answers.iter().filter(|a| **a == 401).count(),
            TRIES_PER_MINUTE
        );
        assert_eq!(
            answers.iter().filter(|a| **a == 429).count(),
            20 - TRIES_PER_MINUTE
        );
        let other = Gate::new(None);
        for i in 0..TRIES_PER_MINUTE + 2 {
            assert!(other
                .sign_in("the page password", &hash, "192.0.2.6", t0 + i as i64)
                .is_ok());
        }
    }

    /// A request whose head comes a byte now and then is let go after HEAD_SECS, not held for as long as it trickles.
    #[test]
    fn a_request_that_comes_too_slowly_is_let_go() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let client = std::thread::spawn(move || {
            let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
            for _ in 0..(HEAD_SECS + 5) {
                if c.write_all(b"G").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let started = Instant::now();
        let got = read_request(&mut stream, &|_, _| MAX_BODY);
        assert_eq!(got.err().map(|e| e.0), Some(408));
        assert!(started.elapsed() < Duration::from_secs(HEAD_SECS + 2));
        drop(stream);
        client.join().unwrap();
    }

    /// A connection that sends nothing is late too, not broken: its read waits out the time left and ends in 408.
    #[test]
    fn a_request_that_never_comes_is_late_not_broken() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let client = std::thread::spawn(move || {
            let c = TcpStream::connect(("127.0.0.1", port)).unwrap();
            std::thread::sleep(Duration::from_secs(HEAD_SECS + 3));
            drop(c);
        });
        let (mut stream, _) = listener.accept().unwrap();
        let got = read_request(&mut stream, &|_, _| MAX_BODY);
        assert_eq!(got.err().map(|e| e.0), Some(408));
        drop(stream);
        client.join().unwrap();
    }

    /// A body too large for a hook is read and dropped so that its sender reads the answer, but only for BODY_SECS
    /// in all: a sender that trickles it is not waited for.
    #[test]
    fn a_body_too_large_for_a_hook_that_comes_slowly_is_let_go() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let client = std::thread::spawn(move || {
            let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let _ = c.write_all(b"POST /hooks/any HTTP/1.1\r\nContent-Length: 1000000\r\n\r\n");
            for _ in 0..(BODY_SECS + 5) {
                if c.write_all(b"x").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        let (mut stream, _) = listener.accept().unwrap();
        let started = Instant::now();
        let got = read_request(&mut stream, &|_, _| MAX_BODY_SIGNED_OUT);
        assert_eq!(
            got.err().map(|e| (e.0, e.2)),
            Some((413, Some("any".into())))
        );
        assert!(
            started.elapsed() < Duration::from_secs(BODY_SECS + 2),
            "{:?}",
            started.elapsed()
        );
        drop(stream);
        client.join().unwrap();
    }

    #[test]
    fn the_setup_link_chooses_the_first_password_once() {
        let dir = std::env::temp_dir().join(format!("workroom-setup-{}", std::process::id()));
        let cfg = dir.join("config.toml");
        let gate = Gate::new(Some(cfg.clone()));
        let t0 = 1_000_000;
        let ok = || Ok(());
        assert!(!gate.in_setup());
        assert_eq!(
            gate.set_up("anything", "a long enough password", "192.0.2.1", t0, ok)
                .unwrap_err()
                .0,
            403,
            "no setup link was printed"
        );
        let code = gate.open_setup().unwrap();
        assert_eq!(code.len(), 32);
        assert!(gate.in_setup());
        assert_eq!(
            gate.set_up(
                "0123456789abcdef0123456789abcdef",
                "a long enough password",
                "192.0.2.1",
                t0,
                ok
            )
            .unwrap_err()
            .0,
            403,
            "a made-up code"
        );
        assert_eq!(
            gate.set_up(&code, "short", "192.0.2.1", t0, ok)
                .unwrap_err()
                .0,
            400
        );
        let refused = gate.set_up(&code, "a long enough password", "192.0.2.1", t0, || {
            Err("disk full".into())
        });
        assert_eq!(refused.unwrap_err().0, 500);
        assert!(
            gate.password().is_none(),
            "a choice the record does not hold is not kept"
        );
        let token = gate
            .set_up(&code, "a long enough password", "192.0.2.1", t0, ok)
            .unwrap();
        let hash = gate.password().expect("the password is kept");
        assert!(password::verify("a long enough password", &hash)); // leak-gate: allow test password, no secret
        assert!(
            gate.signed_in(&Request::with_cookie(&token), &hash, t0),
            "and the browser that chose it is signed in"
        );
        assert!(!gate.in_setup(), "the code is used up");
        assert_eq!(
            gate.set_up(&code, "another long password", "192.0.2.1", t0, ok)
                .unwrap_err()
                .0,
            409
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn wrong_setup_codes_are_checked_only_so_often() {
        let gate = Gate::new(None);
        let code = gate.open_setup().unwrap();
        let t0 = 1_000_000;
        for i in 0..TRIES_PER_MINUTE {
            assert_eq!(
                gate.set_up(
                    "guess",
                    "a long enough password",
                    "192.0.2.1",
                    t0 + i as i64,
                    || Ok(())
                )
                .unwrap_err()
                .0,
                403
            );
        }
        assert_eq!(
            gate.set_up(
                &code,
                "a long enough password",
                "192.0.2.1",
                t0 + 10,
                || Ok(())
            )
            .unwrap_err()
            .0,
            429
        );
    }

    #[test]
    fn the_setup_link_names_an_address_others_can_reach() {
        let given: IpAddr = "192.0.2.20".parse().unwrap();
        assert_eq!(outward(given), Some(given));
        if let Some(ip) = outward(IpAddr::V4(Ipv4Addr::UNSPECIFIED)) {
            assert!(!ip.is_loopback() && !ip.is_unspecified(), "{ip}");
        }
    }

    #[test]
    fn a_session_cookie_is_kept_from_scripts_and_other_sites() {
        let c = session_cookie(&req("POST", &[]), "abc");
        assert!(
            c.starts_with(
                "Set-Cookie: workroom_session=abc; Path=/; HttpOnly; SameSite=Strict; Max-Age="
            ),
            "{c}"
        );
        assert!(!c.contains("Secure"));
        let c = session_cookie(&req("POST", &[("x-forwarded-proto", "https")]), "abc");
        assert!(c.contains("; Secure"), "{c}");
        assert!(session_cookie(&req("POST", &[]), "").contains("Max-Age=0"));
    }

    #[test]
    fn the_page_gets_a_fresh_nonce_that_only_style_elements_may_use() {
        let (page, rules) = page_with_nonce("abc123");
        assert!(page.contains(r#"<meta name="csp-nonce" content="abc123">"#));
        assert!(!page.contains("__CSP_NONCE__"));
        assert!(rules.contains("style-src-elem 'self' 'nonce-abc123';"));
        assert!(
            rules.contains("style-src 'self';"),
            "inline style attributes stay refused"
        );
        assert!(
            rules.contains("script-src 'self';"),
            "scripts never take the nonce"
        );
        assert!(!rules.contains("unsafe"));
    }

    #[test]
    fn the_pages_files_are_kept_and_sent_gzipped_to_a_browser_that_takes_it() {
        let r = |h: &[(&str, &str)]| req("GET", h);
        let (status, more, body) = kept_reply(&r(&[]), UI_JS);
        assert_eq!((status, body), (200, UI_JS.as_bytes()));
        assert!(!more.contains("gzip") && more.contains("Vary: Accept-Encoding"));
        let (status, more, gz) = kept_reply(&r(&[("accept-encoding", "gzip, deflate, br")]), UI_JS);
        assert_eq!(status, 200);
        assert!(more.contains("Content-Encoding: gzip"));
        assert!(
            gz.len() < UI_JS.len() / 2,
            "{} of {}",
            gz.len(),
            UI_JS.len()
        );
        assert_eq!(gz[..3], [0x1f, 0x8b, 8]);
        let raw = miniz_oxide::inflate::decompress_to_vec(&gz[10..gz.len() - 8]).unwrap();
        assert_eq!(raw, UI_JS.as_bytes());
        let tail = &gz[gz.len() - 8..];
        assert_eq!(tail[..4], crc32(UI_JS.as_bytes()).to_le_bytes());
        assert_eq!(tail[4..], (UI_JS.len() as u32).to_le_bytes());
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        // the gzip copy and the plain copy each answer only to their own tag
        let tag = more
            .lines()
            .find_map(|l| l.strip_prefix("ETag: "))
            .unwrap()
            .to_string();
        let (status, _, body) = kept_reply(
            &r(&[("accept-encoding", "gzip"), ("if-none-match", &tag)]),
            UI_JS,
        );
        assert_eq!((status, body.len()), (304, 0));
        let (status, _, _) = kept_reply(&r(&[("if-none-match", &tag)]), UI_JS);
        assert_eq!(status, 200);
        let (_, more, _) = kept_reply(&r(&[("accept-encoding", "gzip;q=0, identity")]), UI_JS);
        assert!(!more.contains("Content-Encoding"));
    }

    #[test]
    fn a_query_value_is_decoded() {
        assert_eq!(percent_decode("a%20b+c%2F"), "a b c/");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }
}
