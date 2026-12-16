use super::*;

#[test]
fn element_handles_stay_in_their_protocol_path() {
    assert!(LocalDriver::identifier("example-element_1").is_ok());
    for id in ["", "../url", "a/b", "one?query", "%2f"] {
        assert!(LocalDriver::identifier(id).is_err());
    }
}

#[test]
fn navigation_accepts_web_pages_and_the_empty_tab() {
    for url in [
        "https://example.invalid/",
        "http://localhost/",
        "about:blank",
    ] {
        assert!(LocalDriver::destination(url).is_ok());
    }
    for url in [
        "file:///tmp",
        "about:config",
        "javascript:void(0)",
        "relative",
    ] {
        assert!(LocalDriver::destination(url).is_err());
    }
}

#[test]
fn stale_click_fails_without_looking_for_a_replacement() {
    use std::{io::BufRead, net::TcpListener, thread};

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let driver = LocalDriver::new(listener.local_addr().unwrap().port());

    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut reader = std::io::BufReader::new(socket.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(
            line.trim(),
            "POST /session/example/element/original/click HTTP/1.1"
        );

        let mut length = 0;
        loop {
            line.clear();
            reader.read_line(&mut line).unwrap();
            if line.trim().is_empty() {
                break;
            }
            if let Some(size) = line.to_lowercase().strip_prefix("content-length:") {
                length = size.trim().parse::<usize>().unwrap();
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let error = r#"{"value":{"error":"stale element reference"}}"#;
        write!(socket, "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{error}", error.len()).unwrap();
    });

    let action = BrowserAction::Click {
        element: "original".into(),
    };
    let error = BrowserControl::session_action(driver, "/session/example", action).unwrap_err();
    server.join().unwrap();
    assert!(error.to_string().contains("stale element reference"));
}
