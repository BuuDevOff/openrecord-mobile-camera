//! A phone against the server, on this computer only.

mod common;

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{is_red_and_blue, record, Line};
use mobile_camera::phone::{Now, Phone, Shown};
use mobile_camera::server::Server;
use mobile_camera::{decode, identity};

const JPEG: &[u8] = include_bytes!("data/red-blue.jpg");
const KEY: &[u8] = include_bytes!("data/red-blue-key.h264");
const NEXT: &[u8] = include_bytes!("data/red-blue-next.h264");

fn open(name: &str) -> (Arc<Phone>, Server, u16) {
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let phone = Arc::new(Phone::new());
    let tls = identity::tls(&folder, Ipv4Addr::LOCALHOST).unwrap();
    let server = Server::open(Ipv4Addr::LOCALHOST, tls, Arc::clone(&phone)).unwrap();
    let port = server.address().port();
    (phone, server, port)
}

fn picture_after(phone: &Phone, number: u64) -> Arc<Shown> {
    let start = Instant::now();
    loop {
        if let Now::Live(shown) = phone.now() {
            if shown.number > number {
                return shown;
            }
        }
        assert!(start.elapsed() < Duration::from_secs(10), "no picture");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_phone_with_the_code_is_let_in_and_its_pictures_shown() {
    let (phone, _server, port) = open("let-in");
    let mut line = Line::to(port).unwrap();
    let (status, page) = line.get("/").unwrap();
    assert!(status == 200 && page.contains("/app.js"));
    for file in ["/app.js", "/style.css", "/sound.js", "/icon.svg"] {
        assert_eq!(line.get(file).unwrap().0, 200, "{file}");
    }
    let run = line.join(&phone.secret()).unwrap().unwrap();
    let (status, answer) = line.feed(&run, 1, &record(1, 0, 0.0, JPEG)).unwrap();
    assert_eq!(status, 200);
    assert_eq!(answer["told"]["wanted"]["camera"], "back");
    let shown = picture_after(&phone, 0);
    assert!(is_red_and_blue(&shown.frame.rgba, shown.frame.width));

    if decode::H264 {
        let mut body = record(2, 1, phone.clock(), KEY);
        body.extend(record(2, 0, phone.clock(), NEXT));
        line.feed(&run, 2, &body).unwrap();
        let shown = picture_after(&phone, shown.number);
        assert_eq!((shown.frame.width, shown.frame.height), (320, 180));
        assert!(is_red_and_blue(&shown.frame.rgba, 320));
        // Broken bytes break nothing: a key picture is asked for.
        line.feed(&run, 3, &record(2, 0, 0.0, &[7; 900])).unwrap();
        let start = Instant::now();
        for turn in 4.. {
            let (_, answer) = line.feed(&run, turn, &[]).unwrap();
            if answer["told"]["key"] == true {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "no key asked for"
            );
        }
    }
}

#[test]
fn whoever_has_no_code_gets_nothing() {
    let (phone, _server, port) = open("no-code");
    let ask = |request: String| Line::to(port).unwrap().raw(request.as_bytes()).unwrap().0;
    let host = format!("localhost:{port}");
    assert_eq!(Line::to(port).unwrap().join("0123").unwrap(), None);
    // No run: refused before the body, however long it says it is.
    let feed = format!("POST /feed HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\nContent-Length: 9000000\r\n\r\n");
    assert_eq!(ask(feed), 401);
    let run = Line::to(port)
        .unwrap()
        .join(&phone.secret())
        .unwrap()
        .unwrap();
    let feed = |origin: &str, length: usize| {
        format!("POST /feed HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nX-Run: {run}\r\nContent-Length: {length}\r\n\r\n")
    };
    assert_eq!(ask(feed("https://evil.example", 0)), 421);
    assert_eq!(ask(feed(&format!("https://{host}"), 99_000_000)), 413);
    assert_eq!(
        ask("GET / HTTP/1.1\r\nHost: evil.example\r\n\r\n".into()),
        421
    );
    assert_eq!(
        ask(format!("GET /../key HTTP/1.1\r\nHost: {host}\r\n\r\n")),
        404
    );
    assert_eq!(ask("nonsense\r\n\r\n".into()), 400);
    assert!(matches!(phone.now(), Now::Joined));
}
