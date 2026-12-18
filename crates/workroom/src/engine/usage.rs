//! What each account says of its own use, for `GET /api/accounts`: only what the program, or the person's own model
//! server, answers when asked. Workroom reads no token and no sign-in file for it, keeps nothing between two
//! requests, and never acts on it: no task is moved to another account because one is used up.
//!
//! - Claude Code: `claude auth status`, already asked for the account's sign-in (`agents_page.rs`). Kept: whether it
//!   is signed in, how, and until when. The program has no command that says how much of a plan is used.
//! - Antigravity CLI: `agy usage --json`, from version 1.5.22 on. Kept from its answer: quota numbers (used, limit,
//!   remaining, and the same as a share), the time a quota starts again, and the short name of the quota they belong
//!   to. Everything else, such as the account, is dropped unread ([`parse_agy_usage`]). The shape of that answer
//!   was not seen from a real program when this was written, so the reader goes by the names of the fields, wherever
//!   they are, and says "unknown" when it finds none.
//! - A local-model account: whether its server answers `GET /v1/models` within three seconds ([`server_answers`]),
//!   its status, and, from a list in its answer, the names of the models it offers and whether the account's model is
//!   one of them. An HTTPS server is not asked: this check speaks no TLS.
//! - Anything else is unknown, and shown as unknown.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Instant;

use agent::server::{ModelServer, Scheme, PLACEHOLDER_TOKEN};

use super::agents_page::ask;
use super::*;

/// The first version of Antigravity CLI that has `agy usage --json`.
const AGY_USAGE_SINCE: (u64, u64, u64) = (1, 5, 22);
/// How long a model server is given to answer.
const SERVER_TIME: Duration = Duration::from_secs(3);
/// The most of a model server's answer that is read, and the most model names kept from it.
const MAX_MODELS_ANSWER: usize = 256 << 10;
const MAX_MODELS_LISTED: usize = 50;
/// How long `agy usage --json` is given.
const USAGE_TIME: Duration = Duration::from_secs(15);
/// The most quotas kept from one answer, and how deep the answer is read.
const MAX_QUOTAS: usize = 32;
const MAX_DEPTH: usize = 8;

fn unknown(why: impl Into<String>) -> Value {
    json!({"known": false, "why": why.into()})
}

/// The first `N.N.N` in a program's version line.
pub(super) fn version_of(line: &str) -> Option<(u64, u64, u64)> {
    line.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .find_map(|word| {
            let mut parts = word.split('.').map(|p| p.parse::<u64>().ok());
            match (parts.next()??, parts.next()??, parts.next()??) {
                v if word.split('.').count() >= 3 => Some(v),
                _ => None,
            }
        })
}

/// A field's name with its case and its `_` and `-` taken out, so `resetTime`, `reset_time` and `RESET-TIME` are one.
fn plain(key: &str) -> String {
    key.chars()
        .filter(|c| *c != '_' && *c != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

/// The name a quota number is kept under, from the name of its field.
fn number_name(key: &str) -> Option<&'static str> {
    Some(match plain(key).as_str() {
        "used" | "usage" | "consumed" => "used",
        "limit" | "total" | "quota" | "max" => "limit",
        "remaining" | "left" => "remaining",
        "remainingfraction" | "fractionremaining" => "remaining_fraction",
        "usedfraction" | "fractionused" => "used_fraction",
        "remainingpercent" | "percentremaining" => "remaining_percent",
        "usedpercent" | "percentused" => "used_percent",
        _ => return None,
    })
}

/// A short name of a quota: letters, digits, spaces and `. _ - / :`, and nothing that could be an address.
fn quota_name(text: &str) -> Option<String> {
    let text = text.trim();
    let ok = !text.is_empty()
        && text.len() <= 60
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " ._-/:".contains(c));
    ok.then(|| text.to_string())
}

/// A time a quota starts again: a number (seconds, as the program gives it) or a short text of a date and time.
fn reset_time(v: &Value) -> Option<Value> {
    match v {
        Value::Number(n) if n.as_f64().is_some_and(|f| f.is_finite() && f >= 0.0) => {
            Some(v.clone())
        }
        Value::String(s) => {
            let ok = !s.is_empty()
                && s.len() <= 40
                && s.chars().any(|c| c.is_ascii_digit())
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || " :.+-".contains(c));
            ok.then(|| v.clone())
        }
        _ => None,
    }
}

/// One object of the answer as a quota, when it holds a quota number or a reset time of its own.
fn quota_of(map: &serde_json::Map<String, Value>, named: Option<&str>) -> Option<Value> {
    let mut row = serde_json::Map::new();
    for (key, v) in map {
        if let Some(name) = number_name(key) {
            if let Some(n) = v.as_f64().filter(|f| f.is_finite() && *f >= 0.0) {
                if v.is_number() {
                    row.entry(name).or_insert(json!(n));
                }
            }
        } else if plain(key).contains("reset") {
            if let Some(time) = reset_time(v) {
                row.entry("resets").or_insert(time);
            }
        }
    }
    if row.is_empty() {
        return None;
    }
    let name = ["name", "label", "model", "window", "period", "tier", "plan"]
        .iter()
        .find_map(|k| {
            map.iter()
                .find(|(key, _)| plain(key) == *k)
                .and_then(|(_, v)| v.as_str())
                .and_then(quota_name)
        })
        .or_else(|| named.and_then(quota_name));
    if let Some(name) = name {
        row.insert("name".into(), json!(name));
    }
    Some(Value::Object(row))
}

fn walk(v: &Value, named: Option<&str>, depth: usize, out: &mut Vec<Value>) {
    if depth > MAX_DEPTH || out.len() >= MAX_QUOTAS {
        return;
    }
    match v {
        Value::Object(map) => {
            if let Some(row) = quota_of(map, named) {
                out.push(row);
            }
            for (key, inner) in map {
                walk(inner, Some(key), depth + 1, out);
            }
        }
        // The things of a list are named by the list.
        Value::Array(items) => items.iter().for_each(|i| walk(i, named, depth + 1, out)),
        _ => {}
    }
}

/// What is kept of `agy usage --json`: quota numbers, reset times and the quotas' short names. Nothing else of the
/// answer is in what this gives back.
pub(super) fn parse_agy_usage(text: &str) -> Value {
    let Ok(v) = serde_json::from_str::<Value>(text.trim()) else {
        return unknown("its answer is not JSON");
    };
    let mut quotas = Vec::new();
    walk(&v, None, 0, &mut quotas);
    quotas.truncate(MAX_QUOTAS);
    if quotas.is_empty() {
        return unknown("its answer holds no quota numbers Workroom knows");
    }
    json!({"known": true, "source": "agy usage --json", "quotas": quotas})
}

/// Antigravity CLI's own account of its plan's quota, when its version has the command.
pub(super) fn agy_usage(program: &Path, version_line: Option<&str>) -> Value {
    let (a, b, c) = AGY_USAGE_SINCE;
    match version_line.and_then(version_of) {
        Some(v) if v >= AGY_USAGE_SINCE => {}
        Some((x, y, z)) => {
            return unknown(format!(
                "Antigravity CLI {x}.{y}.{z} cannot say its usage; `agy usage --json` is there from {a}.{b}.{c}"
            ))
        }
        None => {
            return unknown(format!(
                "its version is not known; `agy usage --json` is there from {a}.{b}.{c}"
            ))
        }
    }
    match ask(program, &["usage", "--json"], USAGE_TIME, &[]) {
        Ok(answer) if answer.status.success() => parse_agy_usage(&answer.out),
        Ok(answer) => unknown(format!("`agy usage --json` ended with {}", answer.status)),
        Err(why) => unknown(format!("it could not be asked: {why}")),
    }
}

/// What Claude Code said of an account's sign-in, as its usage: it has no command for more.
pub(super) fn claude_usage(status: &Value) -> Value {
    if status["known"].as_bool() != Some(true) {
        return unknown(
            status["why"]
                .as_str()
                .unwrap_or("the program did not say whether it is signed in"),
        );
    }
    json!({
        "known": true,
        "source": "claude auth status",
        "signed_in": status["signed_in"],
        "method": status["method"],
        "expires": status["until"],
    })
}

/// A key account's usage: not known, with why. A provider's key has no documented request that says what is left
/// of its budget without an administrator's key or a request that costs tokens, and Workroom sends neither: the key
/// leaves its file only for the requests of a task.
pub(super) fn key_usage(server: &ModelServer) -> Value {
    json!({
        "known": false,
        "why": format!(
            "a key's use is not asked: {} has no request that says what is left of a key's budget without spending \
             from it, and Workroom sends the key only with a task's own requests. Its use is on the provider's own \
             page",
            server.place()
        ),
    })
}

/// A connection to the person's model server, from this machine, outside any sandbox, made before `until`.
fn connect(server: &ModelServer, until: Instant) -> Option<TcpStream> {
    let left = || until.saturating_duration_since(Instant::now());
    (server.host.as_str(), server.port)
        .to_socket_addrs()
        .ok()
        .and_then(|mut addrs| {
            addrs.find_map(|a| {
                let wait = left();
                (!wait.is_zero())
                    .then(|| TcpStream::connect_timeout(&a, wait).ok())
                    .flatten()
            })
        })
}

/// One `GET path` on a plain-HTTP connection to the server, with the placeholder for a token, read until `until`: the
/// answer's status and the whole of what was read (head and body). The body is read only when `body` says so of the
/// status, until the server ends it, it is whole, or [`MAX_MODELS_ANSWER`] is read. Err: why there is no answer.
fn get_on(
    mut conn: TcpStream,
    place: &str,
    path: &str,
    until: Instant,
    body: impl Fn(u16) -> bool,
) -> Result<(u16, Vec<u8>), String> {
    let left = || until.saturating_duration_since(Instant::now());
    let ask = format!(
        "GET {path} HTTP/1.1\r\nHost: {place}\r\nAuthorization: Bearer {PLACEHOLDER_TOKEN}\r\nAccept: \
         application/json\r\nConnection: close\r\n\r\n"
    );
    let _ = conn.set_write_timeout(Some(left().max(Duration::from_millis(1))));
    if conn.write_all(ask.as_bytes()).is_err() {
        return Err(format!("{place} closed the connection"));
    }
    let mut answer = Vec::new();
    let mut buf = [0u8; 256];
    let mut read = |answer: &mut Vec<u8>| -> bool {
        let wait = left();
        if wait.is_zero() || conn.set_read_timeout(Some(wait)).is_err() {
            return false;
        }
        match conn.read(&mut buf) {
            Ok(0) | Err(_) => false,
            Ok(n) => {
                answer.extend_from_slice(&buf[..n]);
                true
            }
        }
    };
    while !answer.contains(&b'\n') && answer.len() < 1024 && read(&mut answer) {}
    let Some(status) = status_of(&answer) else {
        return Err(format!(
            "{place} gave no HTTP answer within {} seconds",
            SERVER_TIME.as_secs()
        ));
    };
    if body(status) {
        while answer.len() < MAX_MODELS_ANSWER && !whole(&answer) && read(&mut answer) {}
    }
    Ok((status, answer))
}

/// Does the person's model server answer? One `GET /v1/models`, from this machine, outside any sandbox, with the
/// placeholder for a token; the whole of it is given [`SERVER_TIME`]. The status of the answer is read and, for an
/// answer of 2xx, the names of the models it lists (`models`, at most [`MAX_MODELS_LISTED`]) and whether the account's
/// model is one of them (`model_listed`); both are left out when the answer holds no list.
pub(super) fn server_answers(server: &ModelServer) -> Value {
    let place = server.place();
    let source = format!("GET {}/v1/models", server.base_url());
    let until = Instant::now() + SERVER_TIME;
    let conn = connect(server, until);
    if server.scheme == Scheme::Https {
        return json!({
            "known": false,
            "source": source,
            "connects": conn.is_some(),
            "why": "an HTTPS server is not asked: this check speaks no TLS. Only whether its port takes a \
                    connection is told",
        });
    }
    let no =
        |why: String| json!({"known": true, "source": source, "server_answers": false, "why": why});
    let Some(conn) = conn else {
        return no(format!(
            "{place} took no connection within {} seconds",
            SERVER_TIME.as_secs()
        ));
    };
    match get_on(conn, &place, "/v1/models", until, |s| {
        (200..300).contains(&s)
    }) {
        Ok((status, answer)) => {
            let mut v = json!({
                "known": true, "source": source, "server_answers": true, "status": status,
                "ok": (200..300).contains(&status),
            });
            if let Some(models) = models_in(&answer).filter(|_| (200..300).contains(&status)) {
                v["model_listed"] = json!(models.contains(&server.model));
                v["models"] = json!(models
                    .into_iter()
                    .take(MAX_MODELS_LISTED)
                    .collect::<Vec<_>>());
            }
            v
        }
        Err(why) => no(why),
    }
}

/// Can the account's model read pictures? Asked of a plain-HTTP model server of the person's own with no key, as
/// llama.cpp's server answers it: `GET /props?model=MODEL` says `modalities.vision`, which is false when the model was
/// loaded without its vision part (an mmproj file). Such a server answers a picture in a message with an error, and the
/// turn fails. None: not known (another kind of server, a key account, HTTPS, no answer, no such field); the account's
/// program is then taken at its word.
pub(super) fn server_vision(server: &ModelServer) -> Option<bool> {
    if server.scheme == Scheme::Https || server.key.is_some() || server.model.is_empty() {
        return None;
    }
    // The model's name goes in the query as it is when it holds only letters, digits and `-._:`; else none is named.
    let named = server
        .model
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-._:".contains(c));
    let path = if named {
        format!("/props?model={}", server.model)
    } else {
        "/props".to_string()
    };
    let until = Instant::now() + SERVER_TIME;
    let (status, answer) = get_on(
        connect(server, until)?,
        &server.place(),
        &path,
        until,
        |s| (200..300).contains(&s),
    )
    .ok()?;
    if !(200..300).contains(&status) {
        return None;
    }
    let (head, body) = split_answer(&answer)?;
    let body = if header(&head, "transfer-encoding").is_some_and(|t| t.contains("chunked")) {
        unchunk(body)
    } else {
        body.to_vec()
    };
    serde_json::from_slice::<Value>(&body).ok()?["modalities"]["vision"].as_bool()
}

/// An HTTP answer's head and body, when the head has ended.
fn split_answer(answer: &[u8]) -> Option<(String, &[u8])> {
    let at = answer.windows(4).position(|w| w == b"\r\n\r\n")?;
    Some((
        String::from_utf8_lossy(&answer[..at]).to_lowercase(),
        &answer[at + 4..],
    ))
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim() == name)
        .map(|(_, v)| v.trim())
}

/// Whether an answer is all there: its body as long as its `Content-Length`, or a chunked body's last chunk read.
fn whole(answer: &[u8]) -> bool {
    let Some((head, body)) = split_answer(answer) else {
        return false;
    };
    if let Some(n) = header(&head, "content-length").and_then(|n| n.parse::<usize>().ok()) {
        return body.len() >= n;
    }
    header(&head, "transfer-encoding").is_some_and(|t| t.contains("chunked"))
        && body.windows(5).any(|w| w == b"0\r\n\r\n")
}

/// The body of an answer whose body comes in chunks, put together; what cannot be read ends it.
fn unchunk(mut body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(eol) = body.windows(2).position(|w| w == b"\r\n") {
        let size = String::from_utf8_lossy(&body[..eol]);
        let Ok(n) = usize::from_str_radix(size.split(';').next().unwrap_or("").trim(), 16) else {
            break;
        };
        let start = eol + 2;
        // The size is the server's word: one past what this answer holds ends it, however large.
        let Some(end) = start
            .checked_add(n)
            .filter(|&end| n > 0 && end <= body.len())
        else {
            break;
        };
        out.extend_from_slice(&body[start..end]);
        body = body.get(end + 2..).unwrap_or(&[]);
    }
    out
}

/// The names of the models a `/v1/models` answer lists: the OpenAI shape's `data[].id` (what llama.cpp, vLLM and
/// Ollama answer), else a `models[]` list's `id`, `model` or `name`. None when the answer holds no such list.
fn models_in(answer: &[u8]) -> Option<Vec<String>> {
    let (head, body) = split_answer(answer)?;
    let body = if header(&head, "transfer-encoding").is_some_and(|t| t.contains("chunked")) {
        unchunk(body)
    } else {
        body.to_vec()
    };
    let v: Value = serde_json::from_slice(&body).ok()?;
    let named = |list: &Value, keys: &[&str]| -> Option<Vec<String>> {
        let list = list.as_array()?;
        Some(
            list.iter()
                .filter_map(|m| keys.iter().find_map(|k| m[*k].as_str()))
                .map(str::to_string)
                .collect(),
        )
    };
    named(&v["data"], &["id"]).or_else(|| named(&v["models"], &["id", "model", "name"]))
}

/// The status of an HTTP answer, from its first line.
fn status_of(head: &[u8]) -> Option<u16> {
    let text = String::from_utf8_lossy(head);
    let mut words = text.lines().next()?.split(' ');
    if !words.next()?.starts_with("HTTP/1.") {
        return None;
    }
    words
        .next()?
        .parse::<u16>()
        .ok()
        .filter(|s| (100..600).contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn a_chunk_size_past_what_the_answer_holds_ends_the_body_without_a_panic() {
        // A size so large that adding it to the start overflows: the server's word, not this program's arithmetic.
        assert_eq!(unchunk(b"ffffffffffffffff\r\nabc\r\n0\r\n\r\n"), b"");
        assert_eq!(unchunk(b"2\r\nab\r\nffffffffffffffff\r\nabc\r\n"), b"ab");
        assert_eq!(
            unchunk(b"5\r\nab\r\n"),
            b"",
            "a chunk cut short is not taken"
        );
        assert_eq!(unchunk(b"2\r\nab\r\n1\r\nc\r\n0\r\n\r\n"), b"abc");
    }

    #[test]
    fn a_version_is_the_first_three_numbers_of_the_line() {
        assert_eq!(version_of("1.5.22"), Some((1, 5, 22)));
        assert_eq!(
            version_of("agy version 1.5.22-beta (linux)"),
            Some((1, 5, 22))
        );
        assert_eq!(version_of("Antigravity CLI v1.6.0"), Some((1, 6, 0)));
        assert_eq!(version_of("9.9.9 (stand-in)"), Some((9, 9, 9)));
        assert_eq!(version_of("version 2 of 1.5"), None);
        assert_eq!(version_of(""), None);
        assert!((1, 5, 21) < AGY_USAGE_SINCE && (1, 10, 0) > AGY_USAGE_SINCE);
    }

    /// Sample answers written for these tests: the real program's answer was not at hand.
    #[test]
    fn only_quota_numbers_reset_times_and_quota_names_are_kept_of_an_agents_usage() {
        let answer = r#"{
            "account": {"email": "someone@example.com", "id": "acct-123"},
            "plan": {"name": "Pro", "token": "made-up-token"},
            "quotas": [
                {"model": "gemini-3-pro", "used": 120, "limit": 500, "remaining": 380,
                 "resetTime": "2031-01-01T00:00:00Z", "note": "someone@example.com"},
                {"name": "someone@example.com", "remainingFraction": 0.25, "reset_at": 1924992000}
            ]
        }"#;
        let kept = parse_agy_usage(answer);
        assert_eq!(
            kept,
            json!({"known": true, "source": "agy usage --json", "quotas": [
                {"name": "gemini-3-pro", "used": 120.0, "limit": 500.0, "remaining": 380.0,
                 "resets": "2031-01-01T00:00:00Z"},
                {"name": "quotas", "remaining_fraction": 0.25, "resets": 1924992000},
            ]})
        );
        let text = kept.to_string();
        for dropped in ["someone", "acct-123", "made-up-token", "Pro"] {
            assert!(!text.contains(dropped), "{dropped} is kept: {text}");
        }
        // Another shape: quotas by name, numbers under other spellings.
        let by_name = parse_agy_usage(
            r#"{"usage": {"weekly": {"percent_used": 40, "resetsAt": "2031-01-08 00:00"},
                          "daily": {"Used": 3, "Max": 10}}}"#,
        );
        assert_eq!(
            by_name["quotas"],
            json!([
                {"name": "daily", "used": 3.0, "limit": 10.0},
                {"name": "weekly", "used_percent": 40.0, "resets": "2031-01-08 00:00"},
            ])
        );
    }

    #[test]
    fn an_answer_with_nothing_known_in_it_is_unknown_not_a_guess() {
        for text in [
            "",
            "not json",
            "[]",
            "{}",
            r#"{"email": "someone@example.com"}"#,
            r#"{"used": "a lot", "limit": null, "remaining": -1, "reset": {"at": true}}"#,
            r#"{"resetTime": "<script>alert(1)</script>"}"#,
        ] {
            let kept = parse_agy_usage(text);
            assert_eq!(kept["known"], json!(false), "{text}: {kept}");
            assert!(!kept.to_string().contains("someone"), "{kept}");
        }
        // A very deep or very long answer is read only so far.
        let deep = format!("{}{{\"used\": 1}}{}", "[".repeat(40), "]".repeat(40));
        assert_eq!(parse_agy_usage(&deep)["known"], json!(false));
        let many: Vec<Value> = (0..200).map(|n| json!({"used": n})).collect();
        let kept = parse_agy_usage(&json!(many).to_string());
        assert_eq!(kept["quotas"].as_array().map(Vec::len), Some(MAX_QUOTAS));
    }

    #[test]
    fn an_old_antigravity_is_not_asked_for_its_usage() {
        // The program named here is never run: the version alone decides.
        let none = Path::new("/nonexistent/agy");
        let old = agy_usage(none, Some("1.5.21"));
        assert_eq!(old["known"], json!(false));
        assert!(
            old["why"].as_str().unwrap().contains("from 1.5.22"),
            "{old}"
        );
        assert_eq!(agy_usage(none, None)["known"], json!(false));
        let new = agy_usage(none, Some("1.5.22"));
        assert!(
            new["why"].as_str().unwrap().contains("could not be asked"),
            "{new}"
        );
    }

    #[test]
    fn claude_codes_usage_is_what_it_said_of_its_sign_in() {
        let said = json!({"known": true, "signed_in": true, "method": "claude.ai", "until": "2031-01-01T00:00:00Z"});
        assert_eq!(
            claude_usage(&said),
            json!({"known": true, "source": "claude auth status", "signed_in": true, "method": "claude.ai",
                   "expires": "2031-01-01T00:00:00Z"})
        );
        assert_eq!(
            claude_usage(&json!({"known": false}))["known"],
            json!(false)
        );
    }

    fn serve(answer: Option<&'static str>) -> ModelServer {
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for conn in far.incoming().flatten() {
                let mut conn = conn;
                let mut buf = [0u8; 1024];
                let _ = conn.read(&mut buf);
                match answer {
                    Some(text) => {
                        let _ = conn.write_all(text.as_bytes());
                    }
                    // Hold the connection and say nothing.
                    None => std::thread::sleep(Duration::from_secs(5)),
                }
            }
        });
        ModelServer::parse(&format!("http://127.0.0.1:{port}"), "m").unwrap()
    }

    fn serve_model(answer: &'static str, model: &str) -> ModelServer {
        let mut s = serve(Some(answer));
        s.model = model.to_string();
        s
    }

    #[test]
    fn a_model_servers_list_says_whether_it_offers_the_accounts_model() {
        // As llama.cpp's server answers (the shape of its answer, written for this test).
        let llama = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 105\r\n\r\n\
            {\"models\":[{\"name\":\"qwen3-coder\",\"model\":\"qwen3-coder\"}],\"object\":\"list\",\"data\":[{\"id\":\"qwen3-coder\"}]}";
        let here = server_answers(&serve_model(llama, "qwen3-coder"));
        assert_eq!(
            (&here["model_listed"], &here["models"]),
            (&json!(true), &json!(["qwen3-coder"])),
            "{here}"
        );
        let typo = server_answers(&serve_model(llama, "qwen-4"));
        assert_eq!(
            (&typo["ok"], &typo["model_listed"], &typo["models"]),
            (&json!(true), &json!(false), &json!(["qwen3-coder"])),
            "{typo}"
        );
        // In chunks, as a server that does not say the length sends it.
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
            10\r\n{\"data\":[{\"id\":\"\r\n\
            10\r\na\"},{\"id\":\"b\"}]}\r\n0\r\n\r\n";
        let two = server_answers(&serve_model(chunked, "b"));
        assert_eq!(
            (&two["model_listed"], &two["models"]),
            (&json!(true), &json!(["a", "b"])),
            "{two}"
        );
        // No list in the answer: nothing is said of the model.
        let bare = server_answers(&serve_model(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}",
            "m",
        ));
        assert!(
            bare.get("model_listed").is_none() && bare.get("models").is_none(),
            "{bare}"
        );
    }

    /// llama.cpp's server says whether the model it loaded reads pictures (`modalities.vision` of `GET /props`); any
    /// other answer, or none, says nothing.
    #[test]
    fn a_model_server_says_whether_its_model_reads_pictures() {
        let props = |vision: &str| -> &'static str {
            let body = format!(
                "{{\"model_alias\":\"m\",\"modalities\":{{\"vision\":{vision},\"audio\":false}}}}"
            );
            Box::leak(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_boxed_str())
        };
        assert_eq!(server_vision(&serve(Some(props("false")))), Some(false));
        assert_eq!(server_vision(&serve(Some(props("true")))), Some(true));
        // In chunks, too.
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
            12\r\n{\"modalities\":{\"vi\r\n\
            d\r\nsion\":false}}\r\n0\r\n\r\n";
        assert_eq!(server_vision(&serve(Some(chunked))), Some(false));
        assert_eq!(
            server_vision(&serve(Some(
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"
            ))),
            None
        );
        assert_eq!(
            server_vision(&serve(Some(
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}"
            ))),
            None
        );
        assert_eq!(server_vision(&serve(None)), None);
        // A key account's provider is never asked.
        let mut keyed = serve(Some(props("false")));
        keyed.key = Some(agent::server::KeyHeader {
            header: "x-api-key".into(),
            api: None,
        });
        assert_eq!(server_vision(&keyed), None);
    }

    #[test]
    fn a_model_server_answers_or_does_not_within_three_seconds() {
        let up = server_answers(&serve(Some(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}",
        )));
        assert_eq!(
            (
                &up["known"],
                &up["server_answers"],
                &up["status"],
                &up["ok"]
            ),
            (&json!(true), &json!(true), &json!(200), &json!(true)),
            "{up}"
        );
        assert!(up["source"].as_str().unwrap().ends_with("/v1/models"));
        // A server that wants a key still answers.
        let locked = server_answers(&serve(Some("HTTP/1.1 401 Unauthorized\r\n\r\n")));
        assert_eq!(
            (&locked["server_answers"], &locked["status"], &locked["ok"]),
            (&json!(true), &json!(401), &json!(false))
        );
        let noise = server_answers(&serve(Some("SSH-2.0-something\r\n")));
        assert_eq!(noise["server_answers"], json!(false), "{noise}");

        let started = Instant::now();
        let silent = server_answers(&serve(None));
        assert_eq!(silent["server_answers"], json!(false), "{silent}");
        assert!(
            started.elapsed() < Duration::from_millis(4500),
            "it waits three seconds, not more"
        );

        let gone = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = gone.local_addr().unwrap().port();
        drop(gone);
        let down =
            server_answers(&ModelServer::parse(&format!("http://127.0.0.1:{port}"), "m").unwrap());
        assert_eq!(
            (&down["known"], &down["server_answers"]),
            (&json!(true), &json!(false))
        );

        let tls =
            server_answers(&ModelServer::parse(&format!("https://127.0.0.1:{port}"), "m").unwrap());
        assert_eq!(
            (&tls["known"], &tls["connects"]),
            (&json!(false), &json!(false)),
            "{tls}"
        );
    }
}
