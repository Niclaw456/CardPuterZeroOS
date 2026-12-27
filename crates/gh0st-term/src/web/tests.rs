use super::*;
use std::io::{Read, Write};

#[test]
fn sha1_and_the_rfc_handshake() {
    assert_eq!(
        hex(&sha1::sha1(b"abc")),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    assert_eq!(
        hex(&sha1::sha1(&[b'a'; 1000])),
        "291e9a6c66994949b57ba5e650361e98fc36b1ba"
    );
    // RFC 6455, section 1.3.
    assert_eq!(
        sha1::ws_accept("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
    assert_eq!(sha1::base64(b"ab"), "YWI=");
}

#[test]
fn heads_bodies_and_forms() {
    let raw = b"POST /login?x=1 HTTP/1.1\r\nHost: 10.0.0.2:8080\r\nCookie: a=1; spaceterm=tok\r\n\
                Content-Length: 14\r\n\r\ncode=ab%2Dcd+e";
    let http::Parsed::Done(r) = http::parse(raw, 16384, 1024) else {
        panic!("not parsed");
    };
    assert_eq!(r.path, "/login");
    assert_eq!(r.cookie("spaceterm"), Some("tok"));
    assert_eq!(
        http::form_value(&r.body, "code").as_deref(),
        Some("ab-cd e")
    );
    assert!(matches!(
        http::parse(&raw[..20], 16384, 1024),
        http::Parsed::More
    ));
    assert!(matches!(http::parse(raw, 16384, 4), http::Parsed::TooLarge));
    assert_eq!(settings::norm_code(" AB-cd e"), "abcde");
}

/// A whole visit: the login page, a wrong and a right code, the shell
/// over a WebSocket, and the copy bank.
#[test]
fn a_phone_logs_in_and_types() {
    let home = std::env::temp_dir().join(format!("gh0st-term-web-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join(".config/spaceterm")).unwrap();
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    std::fs::write(
        home.join(".config/spaceterm/web.json"),
        format!(r#"{{"port": {port}, "code": "abcd-efgh", "ap_ssid": "Keep-Me"}}"#),
    )
    .unwrap();
    // SAFETY: the only test here that reads HOME or the web folder.
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::set_var("SHELL", "/bin/sh");
        std::env::set_var(
            "GH0ST_TERM_WEB_DIR",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/term-web"),
        );
    }
    let mut server = Server::bind().unwrap();
    std::thread::spawn(move || {
        loop {
            server.turn();
        }
    });
    let host = format!("127.0.0.1:{port}");
    let ask = |req: String| -> String {
        let mut s = TcpStream::connect(&host).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        let mut out = Vec::new();
        s.read_to_end(&mut out).unwrap();
        String::from_utf8_lossy(&out).into_owned()
    };
    let get = |path: &str, extra: &str| {
        ask(format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\n{extra}\r\n"
        ))
    };

    assert!(get("/", "").contains("ZeroSpace Terminal - log in"));
    assert!(
        ask("GET / HTTP/1.1\r\nHost: evil.example\r\n\r\n".to_string()).starts_with("HTTP/1.1 403")
    );
    let post = |body: &str, origin: &str| {
        ask(format!(
            "POST /login HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ))
    };
    assert!(post("code=wrong", &format!("http://{host}")).contains("Location: /?e=bad"));
    assert!(post("code=ABCDEFGH", "http://evil.example").starts_with("HTTP/1.1 403"));
    let ok = post("code=ABCD-EFGH", &format!("http://{host}"));
    let cookie = ok
        .lines()
        .find_map(|l| l.strip_prefix("Set-Cookie: spaceterm="))
        .and_then(|c| c.split(';').next())
        .expect("logged in")
        .to_string();
    let jar = format!("Cookie: spaceterm={cookie}\r\n");
    assert!(get("/", &jar).contains("xterm.js"));
    assert!(get("/static/app.js", &jar).contains("WebSocket"));
    assert!(get("/static/../web.json", &jar).starts_with("HTTP/1.1 404"));
    // The QR's address logs in too.
    assert!(get("/K/ABCDEFGH", "").contains("Set-Cookie: spaceterm="));

    // The shell, over a WebSocket.
    let mut ws = TcpStream::connect(&host).unwrap();
    ws.write_all(
        format!(
            "GET /ws HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\n{jar}Upgrade: websocket\r\n\
             Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
        )
        .as_bytes(),
    )
    .unwrap();
    let send = |ws: &mut TcpStream, text: &str| {
        let p = text.as_bytes();
        let mut f = vec![0x81, 0x80 | p.len() as u8, 1, 2, 3, 4];
        f.extend(p.iter().enumerate().map(|(i, b)| b ^ [1, 2, 3, 4][i & 3]));
        ws.write_all(&f).unwrap();
    };
    send(&mut ws, r#"{"t":"i","d":"echo zero$((40+2))space\n"}"#);
    ws.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut seen = Vec::new();
    let mut buf = [0u8; 4096];
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        match ws.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => seen.extend_from_slice(&buf[..n]),
        }
        if String::from_utf8_lossy(&seen).contains("zero42space") {
            break;
        }
    }
    let seen = String::from_utf8_lossy(&seen);
    assert!(seen.starts_with("HTTP/1.1 101"), "{seen}");
    assert!(seen.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="));
    assert!(seen.contains("zero42space"), "{seen}");

    // The copy bank, as the page uses it.
    let body = r#"{"text":"ls -la"}"#;
    let added = ask(format!(
        "POST /api/bank/add HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\n{jar}Content-Length: {}\r\n\r\n{body}",
        body.len()
    ));
    assert!(added.contains(r#"{"ok":true}"#), "{added}");
    assert!(get("/api/bank", &jar).contains(r#""text":"ls -la""#));
    assert!(get("/api/bank", "").starts_with("HTTP/1.1 403"));

    // SpaceTerm's own keys stay in its settings.
    let kept = std::fs::read_to_string(home.join(".config/spaceterm/web.json")).unwrap();
    assert!(kept.contains("Keep-Me"));
    let _ = std::fs::remove_dir_all(&home);
}

/// SpaceTerm has our port: the next free one serves.
#[test]
fn a_busy_port_moves_to_a_free_one() {
    let taken = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    if port > u16::MAX - SPARE_PORTS {
        return;
    }
    let (_l, got) = listen(port).unwrap();
    assert!(got > port && got <= port + SPARE_PORTS, "{got}");
}

#[test]
fn status_reads_back() {
    assert_eq!(Status::parse("port 8081\n"), Some(Status::Port(8081)));
    assert_eq!(
        Status::parse("error Permission denied (os error 13)\n"),
        Some(Status::Error("Permission denied (os error 13)".into()))
    );
    assert_eq!(Status::parse(""), None);
}
