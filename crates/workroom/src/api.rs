//! The HTTP API and the page. It listens on 127.0.0.1 only, answers only requests addressed to this machine,
//! takes changes only as JSON from its own page, and holds no logic of its own (`engine.rs` has it).
//!
//!   workroom start [--home DIR] [--port N]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use crate::doctor;
use crate::engine::{no, Config, Engine, Refusal, R};
use crate::settings::{self, Settings};
use agent::entry;

pub const DEFAULT_PORT: u16 = 7480;
const MAX_HEAD: usize = 64 * 1024;
const MAX_BODY: usize = 2 * 1024 * 1024;

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_JS: &str = include_str!("../web/app.js");
const STYLE_CSS: &str = include_str!("../web/style.css");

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

/// Read one request: the head up to the blank line, then as many body bytes as it declares.
fn read_request(stream: &mut TcpStream) -> Result<Request, (u16, &'static str)> {
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    let head_end = loop {
        if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if data.len() > MAX_HEAD {
            return Err((431, "the request head is too long"));
        }
        match stream.read(&mut buf) {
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
    if length > MAX_BODY {
        return Err((413, "the request is too large"));
    }
    let mut body = data[head_end + 4..].to_vec();
    while body.len() < length {
        match stream.read(&mut buf) {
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

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        431 => "Request Header Fields Too Large",
        _ => "Internal Server Error",
    }
}

/// The page may load only what this server gives it, and no other page may put it in a frame.
const PAGE_RULES: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; \
                          base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn respond(stream: &mut TcpStream, status: u16, content_type: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: {PAGE_RULES}\r\n\
         Connection: close\r\n\r\n",
        reason(status),
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn respond_json(stream: &mut TcpStream, status: u16, body: &Value) {
    respond(
        stream,
        status,
        "application/json; charset=utf-8",
        body.to_string().as_bytes(),
    );
}

/// Is this request addressed to this machine, and, if it changes something, does it come from Workroom's own page?
/// A page on another site can then neither read from this server nor post to it.
fn admit(req: &Request, port: u16) -> Result<(), (u16, &'static str)> {
    let names = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let host = req.headers.get("host").map(String::as_str).unwrap_or("");
    if !names.iter().any(|n| n == host) {
        return Err((403, "Workroom answers only requests addressed to 127.0.0.1"));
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
        if !names.iter().any(|n| *origin == format!("http://{n}")) {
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
        .map_err(|_| no(404, format!("not an id: {text}")))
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
        ("POST", ["api", "projects", id, "check-command"]) => {
            engine.set_check_command(id_of(id)?, &body)
        }
        ("POST", ["api", "tasks"]) => engine.create_task(&body),
        ("GET", ["api", "tasks", id]) => engine.task_view(id_of(id)?),
        ("GET", ["api", "tasks", id, "diff"]) => engine.diff(id_of(id)?),
        ("POST", ["api", "tasks", id, "start"]) => engine.start_task(id_of(id)?),
        ("POST", ["api", "tasks", id, "prompt"]) => {
            engine.prompt(id_of(id)?, body["text"].as_str().unwrap_or(""))
        }
        ("POST", ["api", "tasks", id, "stop"]) => engine.stop(id_of(id)?),
        ("POST", ["api", "tasks", id, "review"]) => engine.review(id_of(id)?),
        ("POST", ["api", "tasks", id, "sendback"]) => {
            engine.send_back(id_of(id)?, body["text"].as_str().unwrap_or(""))
        }
        ("POST", ["api", "tasks", id, "merge"]) => engine.merge(
            id_of(id)?,
            body["anyway"].as_bool().unwrap_or(false),
            body["head"].as_str(),
        ),
        ("POST", ["api", "tasks", id, "update"]) => engine.update(id_of(id)?),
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
        ("GET", ["api", "record", "verify"]) => {
            engine.verify(req.query.get("fresh").is_some_and(|v| v == "1"))
        }
        ("GET", ["api", "consent"]) => engine.consent_view(),
        ("POST", ["api", "consent"]) => engine.accept_consent(body["hash"].as_str().unwrap_or("")),
        ("GET", ["api", "settings"]) => engine.settings_view(),
        ("GET", ["api", "doctor"]) => engine.doctor_view(),
        ("POST", ["api", "settings"]) => {
            let key = body["key"].as_str().unwrap_or("");
            match (&body["value"], body["unset"].as_bool().unwrap_or(false)) {
                (Value::String(v), false) => engine.change_setting(key, Some(v)),
                (Value::Null, true) => engine.change_setting(key, None),
                _ => Err(no(
                    400,
                    "send {\"key\": K, \"value\": \"...\"} to set a setting, or {\"key\": K, \"unset\": true} to take it out of the file",
                )),
            }
        }
        ("GET", ["api", "projects", id, "settings"]) => engine.project_settings_view(id_of(id)?),
        ("POST", ["api", "projects", id, "settings"]) => {
            let key = body["key"].as_str().unwrap_or("");
            match (&body["value"], body["unset"].as_bool().unwrap_or(false)) {
                (Value::String(v), false) => engine.change_project_setting(id_of(id)?, key, Some(v)),
                (Value::Null, true) => engine.change_project_setting(id_of(id)?, key, None),
                _ => Err(no(
                    400,
                    "send {\"key\": K, \"value\": \"...\"} to give the project its own value, or {\"key\": K, \"unset\": true} to use the one every project has",
                )),
            }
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
        "/app.js" => Some(("text/javascript; charset=utf-8", APP_JS)),
        "/style.css" => Some(("text/css; charset=utf-8", STYLE_CSS)),
        _ => None,
    }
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

/// Only this user's programs may use the page. 127.0.0.1 is reachable by every account on the machine, so the
/// address alone does not say whose browser is asking. A connection whose owner cannot be found is refused.
fn same_user(stream: &TcpStream, port: u16) -> bool {
    let Ok(std::net::SocketAddr::V4(peer)) = stream.peer_addr() else {
        return false;
    };
    let Ok(table) = std::fs::read_to_string("/proc/net/tcp") else {
        return false;
    };
    owner_in(
        &table,
        (*peer.ip(), peer.port()),
        (Ipv4Addr::LOCALHOST, port),
    ) == Some(rustix::process::getuid().as_raw())
}

fn handle(engine: Arc<Engine>, mut stream: TcpStream, port: u16) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    if !same_user(&stream, port) {
        return respond_json(
            &mut stream,
            403,
            &json!({"error": "this Workroom belongs to another user of this machine"}),
        );
    }
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let req = match read_request(&mut stream) {
        Ok(req) => req,
        Err((status, why)) => return respond_json(&mut stream, status, &json!({"error": why})),
    };
    if let Err((status, why)) = admit(&req, port) {
        return respond_json(&mut stream, status, &json!({"error": why}));
    }
    if req.method == "GET" && req.path == "/api/events" {
        let _ = stream.set_read_timeout(None);
        return events(&engine, &req, &mut stream);
    }
    if req.path.starts_with("/api/") {
        return match route(&engine, &req) {
            Ok(v) => respond_json(&mut stream, 200, &v),
            Err(Refusal { status, text }) => {
                respond_json(&mut stream, status, &json!({"error": text}))
            }
        };
    }
    match asset(&req.path).filter(|_| req.method == "GET") {
        Some((kind, text)) => respond(&mut stream, 200, kind, text.as_bytes()),
        None => respond(
            &mut stream,
            404,
            "text/plain; charset=utf-8",
            b"not found\n",
        ),
    }
}

struct Args {
    home: Option<String>,
    port: Option<u16>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut out = Args {
        home: None,
        port: None,
    };
    let mut it = args.iter();
    while let Some(word) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match word.as_str() {
            "--home" => out.home = Some(value("--home")?),
            "--port" => {
                out.port = Some(
                    value("--port")?
                        .parse()
                        .map_err(|_| "--port needs a number".to_string())?,
                )
            }
            other => {
                return Err(format!(
                    "unknown word {other}; usage: workroom start [--home DIR] [--port N]"
                ))
            }
        }
    }
    Ok(out)
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}

fn start(args: &[String]) -> Result<(), String> {
    let args = parse_args(args)?;
    let settings = Settings::load()?;
    let flags: Vec<(&'static str, String)> = [
        args.home.clone().map(|h| ("home", h)),
        args.port.map(|p| ("port", p.to_string())),
    ]
    .into_iter()
    .flatten()
    .collect();
    let settings_at_start = settings.resolve(&flags);
    let user_home = env("HOME").map(PathBuf::from);
    let home = settings::home_folder(args.home, &settings).ok_or(
        "no home folder: give --home DIR, set WORKROOM_HOME, or set home in the settings file",
    )?;
    std::fs::create_dir_all(&home).map_err(|e| format!("cannot make {}: {e}", home.display()))?;
    let home =
        std::fs::canonicalize(&home).map_err(|e| format!("cannot use {}: {e}", home.display()))?;
    let port = settings::port(args.port, &settings)?;
    let exe =
        std::env::current_exe().map_err(|e| format!("cannot find this program's own path: {e}"))?;
    let fence_bin = exe.with_file_name("workroom-fence");
    // What every agent needs from this machine. A task would fail without it, later and with less to go on.
    let machine = doctor::machine(&fence_bin, &doctor::Places::system());
    if doctor::blocking(&machine) > 0 {
        let failed: Vec<doctor::Check> = machine
            .into_iter()
            .filter(|c| c.level == doctor::Level::Fail)
            .collect();
        return Err(format!(
            "this machine is not ready for agents:\n{}Run `workroom doctor` for every check.",
            doctor::render(&failed)
        ));
    }
    let agent = entry::agent_from_lookup(user_home.as_deref(), &home, &|name| settings.var(name))?;
    let projects = settings::project_agents(&settings, user_home.as_deref(), &home)?;
    let project_settings_at_start = settings
        .project_dirs()
        .into_iter()
        .map(|dir| {
            let values = settings.project_values(&dir);
            (dir, values)
        })
        .collect();
    // The page listens on this machine only: the address is not a setting.
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|e| {
        format!("cannot listen on 127.0.0.1:{port}: {e} (is another Workroom running? try --port)")
    })?;
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    let program = agent.program.display().to_string();
    let engine = Engine::open(
        home.clone(),
        Config {
            fence_bin,
            program_bin: exe,
            agent,
            projects,
            flags,
            settings_at_start,
            project_settings_at_start,
        },
    )?;
    println!(
        "Workroom {} is at http://127.0.0.1:{port}/",
        env!("CARGO_PKG_VERSION")
    );
    println!("  home:  {}", home.display());
    println!("  agent: {program} (in a bubblewrap sandbox)");
    println!("  check the record: {}", engine.verify_command());
    if engine.require_consent().is_err() {
        println!("  before an agent starts: read \"Before you start\" on the page, or run `workroom setup`");
    }
    for conn in listener.incoming() {
        let Ok(stream) = conn else { continue };
        let engine = engine.clone();
        let _ = std::thread::Builder::new()
            .name("http".into())
            .spawn(move || handle(engine, stream, port));
    }
    Ok(())
}

/// `workroom start`: serve the page until the process is ended.
pub fn main(args: &[String]) -> ExitCode {
    match start(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("workroom start: {why}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn this_users_own_connection_is_let_in() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let _client = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let (server_side, _) = listener.accept().unwrap();
        assert!(same_user(&server_side, port));
        assert!(
            !same_user(&server_side, port.wrapping_add(1)),
            "a connection that is not in the table for this port is refused"
        );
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
    fn only_requests_addressed_to_this_machine_are_answered() {
        assert!(admit(&req("GET", &[("host", "127.0.0.1:7480")]), 7480).is_ok());
        assert!(admit(&req("GET", &[("host", "localhost:7480")]), 7480).is_ok());
        for host in ["evil.example:7480", "127.0.0.1:7481", "127.0.0.1", ""] {
            assert_eq!(
                admit(&req("GET", &[("host", host)]), 7480).unwrap_err().0,
                403,
                "{host}"
            );
        }
    }

    #[test]
    fn a_change_is_taken_only_as_json_from_its_own_page() {
        let host = ("host", "127.0.0.1:7480");
        let json = ("content-type", "application/json");
        assert!(admit(&req("POST", &[host, json]), 7480).is_ok());
        assert!(admit(
            &req("POST", &[host, json, ("origin", "http://127.0.0.1:7480")]),
            7480
        )
        .is_ok());
        assert_eq!(admit(&req("POST", &[host]), 7480).unwrap_err().0, 415);
        assert_eq!(
            admit(&req("POST", &[host, ("content-type", "text/plain")]), 7480)
                .unwrap_err()
                .0,
            415
        );
        assert_eq!(
            admit(
                &req("POST", &[host, json, ("origin", "http://evil.example")]),
                7480
            )
            .unwrap_err()
            .0,
            403
        );
        assert_eq!(
            admit(
                &req("POST", &[host, json, ("sec-fetch-site", "cross-site")]),
                7480
            )
            .unwrap_err()
            .0,
            403
        );
        assert_eq!(
            admit(&req("DELETE", &[host, json]), 7480).unwrap_err().0,
            405
        );
    }

    #[test]
    fn a_query_value_is_decoded() {
        assert_eq!(percent_decode("a%20b+c%2F"), "a b c/");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }
}
