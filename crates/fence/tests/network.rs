//! The way out to the network, whole: a fenced program, the bridge inside the fence, the session's socket, the proxy,
//! and a server on this machine. The server stands for a place on the internet; nothing outside is contacted.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;

use fence::session::{Session, Start};
use fence::Backend;
use proxy::Proxy;

#[path = "cases/session_cases.rs"]
mod cases;
use cases::{Place, FENCE, NOW};

/// Run in the fence: ask the bridge for a tunnel to each port, on its first port and on its second (the one Workroom's
/// own tools are reached on, which leads to the same proxy and so to nothing more), and go straight to the first
/// one without it.
const CLIENT: &str = r#"
import socket, sys
def tunnel(port, bridge=8080):
    s = socket.create_connection(("127.0.0.1", bridge), 10)
    s.sendall(f"CONNECT 127.0.0.1:{port} HTTP/1.1\r\n\r\n".encode())
    head = b""
    while b"\r\n\r\n" not in head:
        got = s.recv(1)
        if not got: break
        head += got
    status = head.split(b"\r\n")[0].decode()
    if " 200 " in status:
        s.sendall(b"ping")
        status += " " + s.recv(4).decode()
    return status
listed, other = sys.argv[1:]
print("listed:", tunnel(listed))
print("other:", tunnel(other))
print("second port:", tunnel(listed, 8081))
print("second port, other:", tunnel(other, 8081))
try:
    socket.create_connection(("127.0.0.1", int(listed)), 5)
    print("straight: connected")
except OSError as e:
    print("straight:", type(e).__name__)
"#;

/// A server that answers `ping` in capitals, and its port.
fn server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("its address").port();
    std::thread::spawn(move || {
        for mut conn in listener.incoming().flatten() {
            let mut buf = [0u8; 4];
            if conn.read_exact(&mut buf).is_ok() {
                let _ = conn.write_all(&buf.map(|b| b.to_ascii_uppercase()));
            }
        }
    });
    port
}

#[test]
fn a_fenced_program_reaches_a_listed_place_and_nothing_else() {
    let (listed, other) = (server(), server());
    let place = Place::new("network");
    let mut start = Start::new(
        Backend::Bwrap,
        "stand-in",
        &place.session(),
        Path::new(FENCE),
    );
    start.relay = true;
    start.socat_bridge = true;
    start.workroom_port = true;
    let mut session = Session::start(start).expect("a session");
    let sock = session
        .sock_dir()
        .expect("its socket folder")
        .join("relay.sock");
    let proxy = Proxy::start(&sock, vec![("127.0.0.1".into(), listed)]).expect("the proxy");

    let argv: Vec<OsString> = [
        "/usr/bin/python3",
        "-I",
        "-c",
        CLIENT,
        &listed.to_string(),
        &other.to_string(),
    ]
    .iter()
    .map(OsString::from)
    .collect();
    let mut run = session.command(&argv, NOW).expect("a command");
    let out = run.command.output().expect("it runs");
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        text,
        "listed: HTTP/1.1 200 Connection established PING\n\
         other: HTTP/1.1 403 Forbidden\n\
         second port: HTTP/1.1 200 Connection established PING\n\
         second port, other: HTTP/1.1 403 Forbidden\n\
         straight: ConnectionRefusedError\n",
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let counts = proxy.summary();
    assert_eq!(counts[&format!("127.0.0.1:{listed}")], (2, 0));
    assert_eq!(counts[&format!("127.0.0.1:{other}")], (0, 2));
    session.discard().expect("discarded");
}

/// Run in the fence: is anything listening on the bridge's two ports, and may a program of its own listen on the
/// second?
const PORTS: &str = r#"
import socket
for port in (8080, 8081):
    try:
        socket.create_connection(("127.0.0.1", port), 5).close()
        print(port, "answers")
    except OSError as e:
        print(port, type(e).__name__)
s = socket.socket()
s.bind(("127.0.0.1", 8081))
s.listen()
print("8081 is free for the program")
"#;

#[test]
fn the_second_port_is_taken_only_when_asked_for() {
    let place = Place::new("network-ports");
    let mut start = Start::new(
        Backend::Bwrap,
        "stand-in",
        &place.session(),
        Path::new(FENCE),
    );
    start.relay = true;
    start.socat_bridge = true;
    let mut session = Session::start(start).expect("a session");
    let sock = session
        .sock_dir()
        .expect("its socket folder")
        .join("relay.sock");
    let _proxy = Proxy::start(&sock, vec![]).expect("the proxy");
    let argv: Vec<OsString> = ["/usr/bin/python3", "-I", "-c", PORTS]
        .iter()
        .map(OsString::from)
        .collect();
    let mut run = session.command(&argv, NOW).expect("a command");
    let out = run.command.output().expect("it runs");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "8080 answers\n8081 ConnectionRefusedError\n8081 is free for the program\n",
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    session.discard().expect("discarded");
}
