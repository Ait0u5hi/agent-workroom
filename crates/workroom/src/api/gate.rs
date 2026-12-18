//! The page password's side of the server: sessions, wrong guesses counted, and what a browser that has not
//! signed in may reach (the sign-in page and the one-time setup).

use super::*;
use std::path::Path;

/// The name of the cookie that carries a signed-in browser's session.
pub(super) const COOKIE: &str = "workroom_session";
/// How long a sign-in lasts. A session also ends when the password changes or clears, and at sign-out. It outlives a
/// restart of the program: sessions are kept in `page-sessions` beside the password ([`password::sessions_file_for`]).
pub(super) const SESSION_SECS: i64 = 7 * 24 * 3600;
/// Wrong passwords taken before the page stops checking for a while: in a minute, and in an hour.
/// They are counted for each address a guess comes from (an IPv6 address by its /64, which one network is given
/// whole), so one address cannot lock out another; all addresses together get [`TRIES_PER_HOUR_ALL`], so many
/// addresses cannot guess much faster than one. None of it ever stops this user's own browser on this machine, which
/// needs no password ([`own`]).
pub(super) const TRIES_PER_MINUTE: usize = 5;
const TRIES_PER_HOUR: usize = 30;
pub(super) const TRIES_PER_HOUR_ALL: usize = 300;

#[derive(Clone, Copy, PartialEq, Debug)]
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
    /// Where the sessions are kept, so that a restart (an update, a deploy) does not sign every browser out. None
    /// when there is no settings file, and so no password either.
    sessions_file: Option<PathBuf>,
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

fn unhex32(word: &str) -> Option<[u8; 32]> {
    if word.len() != 64 || !word.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&word[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// The sessions kept in `file` that have not ended by `at`. A line that does not read is passed over: the browser
/// it was for signs in again.
fn read_sessions(file: &Path, at: i64) -> HashMap<[u8; 32], Session> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return HashMap::new();
    };
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let key = unhex32(words.next()?)?;
            let expires: i64 = words.next()?.parse().ok()?;
            let under = unhex32(words.next()?)?;
            (expires > at).then_some((key, Session { expires, under }))
        })
        .collect()
}

fn write_sessions(file: &Path, sessions: &HashMap<[u8; 32], Session>) -> Result<(), String> {
    let mut lines: Vec<String> = sessions
        .iter()
        .map(|(key, s)| format!("{} {} {}\n", hex(key), s.expires, hex(&s.under)))
        .collect();
    lines.sort();
    crate::fsutil::write_atomic(
        file,
        lines.concat().as_bytes(),
        crate::fsutil::WriteOpts::PRIVATE,
    )
    .map_err(|e| format!("cannot write {}: {e}", file.display()))
}

fn session_key(token: &str) -> [u8; 32] {
    password::fingerprint(token) // leak-gate: allow password module call, no secret
}

fn cookie_of(req: &Request) -> Option<&str> {
    cookie_in(&req.headers)
}

pub(super) fn cookie_in(headers: &HashMap<String, String>) -> Option<&str> {
    headers.get("cookie")?.split(';').find_map(|pair| {
        let (name, value) = pair.trim().split_once('=')?;
        (name == COOKIE).then_some(value)
    })
}

use ledger::hex::hex;

impl Gate {
    pub(crate) fn new(settings_file: Option<PathBuf>) -> Gate {
        let sessions_file = password::sessions_file_for(settings_file.as_deref()); // leak-gate: allow password module call, no secret
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let kept = sessions_file
            .as_deref()
            .map(|f| read_sessions(f, now))
            .unwrap_or_default();
        Gate {
            settings_file,
            sessions: Mutex::new(kept),
            sessions_file,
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
        *lock(&self.setup) = Some(print);
        Ok(code)
    }

    /// Is a setup code waiting to be used?
    pub(super) fn in_setup(&self) -> bool {
        lock(&self.setup).is_some()
    }

    /// Too many wrong passwords or codes lately, from this address or from all together? Then nothing is checked
    /// for a while.
    fn too_many(&self, from: &str, at: i64) -> bool {
        too_many_in(&mut lock(&self.wrong), from, at)
    }

    /// Take one try from `from`: refused (false) when it has too many lately, else counted as wrong at once, under
    /// the same lock, before anything is checked. A right one is then forgiven ([`Gate::forgive`]). So however many
    /// sign-ins arrive together, no more are checked than the limits allow.
    fn take_try(&self, from: &str, at: i64) -> bool {
        let mut wrong = lock(&self.wrong);
        if too_many_in(&mut wrong, from, at) {
            return false;
        }
        wrong.entry(from.to_string()).or_default().push_back(at);
        true
    }

    /// A try taken with [`Gate::take_try`] that was right after all.
    fn forgive(&self, from: &str, at: i64) {
        let mut wrong = lock(&self.wrong);
        if let Some(times) = wrong.get_mut(from) {
            if let Some(i) = times.iter().rposition(|t| *t == at) {
                times.remove(i);
            }
        }
    }

    pub(super) fn guessed_wrong(&self, from: &str, at: i64) {
        lock(&self.wrong)
            .entry(from.to_string())
            .or_default()
            .push_back(at);
    }

    /// A new session under this password hash: its token, for the cookie.
    fn new_session(&self, hash: &str, at: i64) -> Result<String, (u16, String)> {
        let bytes = password::random::<32>(); // leak-gate: allow password module call, no secret
        let token = hex(&bytes.map_err(|_| (500, "no random bytes for a session".to_string()))?);
        let mut sessions = lock(&self.sessions);
        sessions.retain(|_, s| s.expires > at);
        sessions.insert(
            session_key(&token),
            Session {
                expires: at + SESSION_SECS,
                under: password::fingerprint(hash), // leak-gate: allow password module call, no secret
            },
        );
        self.keep(&sessions);
        Ok(token)
    }

    /// Write the sessions down, so that the next start knows them. A failure is said in the log and changes nothing
    /// else: the session holds until the program stops, as it did before sessions were kept.
    fn keep(&self, sessions: &HashMap<[u8; 32], Session>) {
        if let Some(file) = &self.sessions_file {
            if let Err(e) = write_sessions(file, sessions) {
                eprintln!("workroom: page sign-ins are not kept across a restart: {e}");
            }
        }
    }

    /// Choose the first password with the setup code. The right code, unused, and an acceptable password: `record` <!-- leak-gate: allow names the password step, no secret -->
    /// writes it down, the password is kept, the code is used up and this browser is signed in. Returns the
    /// session's token.
    pub(super) fn set_up(
        &self,
        code: &str,
        given: &str,
        from: &str,
        at: i64,
        record: impl FnOnce() -> Result<(), String>,
    ) -> Result<String, (u16, String)> {
        let from = &counted_as(from);
        // Held to the end, so two browsers with the code cannot both choose.
        let mut setup = lock(&self.setup);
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

    pub(super) fn password(&self) -> Option<String> {
        password::stored(self.settings_file.as_deref()) // leak-gate: allow password module call, no secret
    }

    /// Has this request's browser signed in under the password that is set now?
    pub(super) fn signed_in(&self, req: &Request, hash: &str, at: i64) -> bool {
        self.signed_in_with(&req.headers, hash, at)
    }

    pub(super) fn signed_in_with(
        &self,
        headers: &HashMap<String, String>,
        hash: &str,
        at: i64,
    ) -> bool {
        let Some(token) = cookie_in(headers) else {
            return false;
        };
        let under = password::fingerprint(hash); // leak-gate: allow password module call, no secret
        let sessions = lock(&self.sessions);
        sessions
            .get(&session_key(token))
            .is_some_and(|s| s.expires > at && s.under == under)
    }

    /// Check a password. Right: a new session's token. Too many wrong ones lately: refused without a check.
    pub(super) fn sign_in(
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
            let _one = lock(&self.checking);
            password::verify(given, hash) // leak-gate: allow password module call, no secret
        };
        if !right {
            return Err((401, "that is not the page password".into()));
        }
        self.forgive(from, at);
        self.new_session(hash, at)
    }

    pub(super) fn sign_out(&self, req: &Request) {
        if let Some(token) = cookie_of(req) {
            let mut sessions = lock(&self.sessions);
            if sessions.remove(&session_key(token)).is_some() {
                self.keep(&sessions);
            }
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

/// The cookie line for a new session, or for ending one (`token` empty). Marked Secure when the browser came over
/// HTTPS: to Workroom itself, or to a proxy in front that says so.
pub(super) fn session_cookie(req: &Request, token: &str) -> String {
    let secure = req.secure
        || req
            .headers
            .get("x-forwarded-proto")
            .is_some_and(|p| p.eq_ignore_ascii_case("https"));
    let age = if token.is_empty() { 0 } else { SESSION_SECS };
    format!(
        "Set-Cookie: {COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={age}{}\r\n",
        if secure { "; Secure" } else { "" }
    )
}

/// A request that needs the password and has not signed in: the sign-in page and what it needs, the sign-in
/// itself, and nothing else.
pub(super) fn signed_out(
    engine: &Arc<Engine>,
    gate: &Gate,
    req: &Request,
    stream: &mut Conn,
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
pub(super) fn setting_up(
    engine: &Arc<Engine>,
    gate: &Gate,
    req: &Request,
    stream: &mut Conn,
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
