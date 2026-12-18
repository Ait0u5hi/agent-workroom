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
        secure: false,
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

/// A restart (an update, a deploy) does not sign a browser out: the session is kept beside the password, as the
/// SHA-256 of its token and never the token, readable by its owner alone. Signing out, or a changed password, still
/// ends it after a restart.
#[test]
fn a_sign_in_outlives_a_restart_and_the_kept_file_holds_no_token() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("workroom-gate-keep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings_file = dir.join("config.toml");
    let hash = password::hash("the page password").unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let token = Gate::new(Some(settings_file.clone()))
        .sign_in("the page password", &hash, "192.0.2.1", now)
        .unwrap();
    let kept = password::sessions_file_for(Some(&settings_file)).unwrap();
    let text = std::fs::read_to_string(&kept).unwrap();
    assert_eq!(text.lines().count(), 1);
    assert!(
        !text.contains(&token),
        "the token itself is never written down"
    );
    assert_eq!(
        std::fs::metadata(&kept).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let with = Request::with_cookie(&token);
    let restarted = Gate::new(Some(settings_file.clone()));
    assert!(
        restarted.signed_in(&with, &hash, now),
        "still signed in after a restart"
    );
    let other = password::hash("a new page password").unwrap();
    assert!(
        !restarted.signed_in(&with, &other, now),
        "a changed password still ends it"
    );
    assert!(
        !restarted.signed_in(&with, &hash, now + SESSION_SECS),
        "it still lasts a week"
    );

    restarted.sign_out(&with);
    assert!(
        !Gate::new(Some(settings_file.clone())).signed_in(&with, &hash, now),
        "signing out is kept too"
    );

    // A line that does not read, or a session that has ended, is passed over.
    std::fs::write(
        &kept,
        format!("not a line\n{} 5 {}\n", "ab".repeat(32), "cd".repeat(32)),
    )
    .unwrap();
    assert!(!Gate::new(Some(settings_file)).signed_in(&with, &hash, now));
    let _ = std::fs::remove_dir_all(dir);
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
        let mut s = Conn::plain(listener.accept().unwrap().0);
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

#[test]
fn max_body_fits_all_allowed_attachments() {
    const {
        assert!(MAX_BODY >= crate::engine::MAX_ATTACHMENTS_B64 + 128 * 1024);
        assert!(MAX_BODY_SIGNED_OUT == 16 * 1024);
    }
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
            std::thread::spawn(move || gate.sign_in("guess", &hash, "192.0.2.5", t0).unwrap_err().0)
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
    let mut stream = Conn::plain(listener.accept().unwrap().0);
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
    let mut stream = Conn::plain(listener.accept().unwrap().0);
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
    let mut stream = Conn::plain(listener.accept().unwrap().0);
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
