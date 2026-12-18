//! Workroom's own path.

use super::*;

fn local_echo() -> Local {
    Arc::new(|r: LocalRequest| LocalAnswer {
        sent: Sent::default(),
        status: if r.method == "DELETE" { 202 } else { 200 },
        content_type: "application/json".into(),
        body: format!(
            "{} {} {}",
            r.method,
            r.path,
            String::from_utf8_lossy(&r.body)
        )
        .into_bytes(),
    })
}

/// Read one answer: its status line and its body, by its length.
fn answer(reader: &mut BufReader<UnixStream>) -> (String, String) {
    let mut status = String::new();
    reader.read_line(&mut status).unwrap();
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line == "\r\n" || line.is_empty() {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = v.trim().parse().unwrap();
        }
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).unwrap();
    (status.trim().to_string(), String::from_utf8(body).unwrap())
}

/// A function that takes long to answer (a call that waits for another agent) can ask whether the program still
/// waits for it, and hears whether its answer was written: an answer made for a program that gave up reaches
/// nobody, and the function must not take it as given.
#[test]
fn a_local_answer_knows_whether_the_program_still_waits_and_got_it() {
    use std::sync::Mutex;
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen2 = seen.clone();
    let local: Local = Arc::new(move |r: LocalRequest| {
        let log = seen2.clone();
        log.lock()
            .unwrap()
            .push(format!("waits {}", r.caller.waits()));
        if r.path.contains("slow") {
            // Wait, as a call waits for an answer, until the program gives up.
            let end = std::time::Instant::now() + Duration::from_secs(10);
            while r.caller.waits() && std::time::Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
            }
            log.lock()
                .unwrap()
                .push(format!("gave up {}", !r.caller.waits()));
        }
        let log = seen2.clone();
        LocalAnswer {
            status: 200,
            content_type: "application/json".into(),
            body: b"{}".to_vec(),
            sent: Sent::then(move |written| log.lock().unwrap().push(format!("written {written}"))),
        }
    });
    let place = Place::new("local-sent");
    let sock = place.0.join("relay.sock");
    let _proxy = Proxy::start_local(&sock, vec![], None, None, Some(local)).unwrap();
    // A program that waits for its answer: it is asked about as waiting, and the answer is written.
    let (status, _) = ask(
        &sock,
        "POST /.workroom/mcp HTTP/1.1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
    );
    assert_eq!(status, "HTTP/1.1 200 OK");
    let wait_for = |n: usize| {
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while seen.lock().unwrap().len() < n && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        seen.lock().unwrap().clone()
    };
    assert_eq!(wait_for(2), ["waits true", "written true"]);
    // A program that gives up on its request and closes the connection: the function sees it gone, and hears
    // that its answer was not written.
    seen.lock().unwrap().clear();
    let mut conn = UnixStream::connect(&sock).unwrap();
    conn.write_all(b"POST /.workroom/mcp?slow HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}")
        .unwrap();
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while seen.lock().unwrap().is_empty() && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(conn);
    assert_eq!(wait_for(3), ["waits true", "gave up true", "written false"]);
}

#[test]
fn workroom_s_own_path_is_answered_here_and_goes_to_no_place() {
    // A model server that would take any plain request: Workroom's path must not reach it.
    let far = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = far.local_addr().unwrap().port();
    let reached = Arc::new(AtomicUsize::new(0));
    let reached2 = reached.clone();
    std::thread::spawn(move || {
        for conn in far.incoming().flatten() {
            reached2.fetch_add(1, Ordering::SeqCst);
            drop(conn);
        }
    });
    let place = Place::new("local");
    let sock = place.0.join("relay.sock");
    let proxy = Proxy::start_local(
        &sock,
        vec![],
        Some(("127.0.0.1".into(), port)),
        None,
        Some(local_echo()),
    )
    .unwrap();
    let mut conn = UnixStream::connect(&sock).unwrap();
    let mut reader = BufReader::new(conn.try_clone().unwrap());
    // Two requests on one connection: it stays open between them.
    conn.write_all(
        b"POST /.workroom/mcp HTTP/1.1\r\nHost: 127.0.0.1:8081\r\nContent-Length: 2\r\n\r\n{}",
    )
    .unwrap();
    assert_eq!(
        answer(&mut reader),
        (
            "HTTP/1.1 200 OK".to_string(),
            "POST /.workroom/mcp {}".to_string()
        )
    );
    conn.write_all(b"DELETE http://127.0.0.1:8081/.workroom/mcp HTTP/1.1\r\nHost: x\r\n\r\n")
        .unwrap();
    assert_eq!(answer(&mut reader).0, "HTTP/1.1 202 Accepted");
    // Anything else on that connection closes it, and is not passed on.
    conn.write_all(b"POST /v1/messages HTTP/1.1\r\nContent-Length: 0\r\n\r\n")
        .unwrap();
    assert!(answer(&mut reader).0.starts_with("HTTP/1.1 403"));
    // A body without a length, two lengths, or one too long: refused.
    for bad in [
        "POST /.workroom/mcp HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n".to_string(),
        "POST /.workroom/mcp HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nab"
            .to_string(),
        format!(
            "POST /.workroom/mcp HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            MAX_LOCAL_BODY + 1
        ),
        "PUT /.workroom/mcp HTTP/1.1\r\nContent-Length: 0\r\n\r\n".to_string(),
        "POST http://example.com/.workroom/mcp HTTP/1.1\r\nContent-Length: 0\r\n\r\n".to_string(),
    ] {
        let (status, _) = ask(&sock, &bad);
        assert!(status.starts_with("HTTP/1.1 4"), "{bad:?}: {status}");
    }
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        reached.load(Ordering::SeqCst),
        0,
        "nothing reached the model server"
    );
    let counts = proxy.summary();
    assert_eq!(counts[LOCAL_PLACE], (2, 5));
    assert_eq!(
        counts[NOT_A_TUNNEL],
        (0, 1),
        "another address is not the path"
    );
}

#[test]
fn without_a_function_the_path_is_refused_and_still_goes_to_no_place() {
    let far = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = far.local_addr().unwrap().port();
    let reached = Arc::new(AtomicUsize::new(0));
    let reached2 = reached.clone();
    std::thread::spawn(move || {
        for conn in far.incoming().flatten() {
            reached2.fetch_add(1, Ordering::SeqCst);
            drop(conn);
        }
    });
    let place = Place::new("nolocal");
    let sock = place.0.join("relay.sock");
    let _proxy = Proxy::start_with_server(&sock, vec![], Some(("127.0.0.1".into(), port))).unwrap();
    let (status, _) = ask(
        &sock,
        "POST /.workroom/mcp HTTP/1.1\r\nContent-Length: 0\r\n\r\n",
    );
    assert_eq!(status, "HTTP/1.1 404 Not Found");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(reached.load(Ordering::SeqCst), 0);
}
