//! The fourth way, no way out at all: Workroom's own path, answered here by a function of the program.

use super::*;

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

/// The path of a request line that asks for [`LOCAL_PATH`]: a method, the path itself or the path behind
/// `http://` [`LOCAL_AUTHORITY`], and HTTP/1.x. None for every other line.
pub(super) fn local_path_of(line: &str) -> Option<String> {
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
pub(super) fn serve_local(conn: UnixStream, first: Vec<u8>, local: &Local, counts: &Counts) {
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
