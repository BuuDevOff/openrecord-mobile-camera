//! The page of the phone and what it sends, over https, on one address of
//! this computer. A small part of HTTP/1.1: what the page needs and no more.
//!
//! Requests and not a WebSocket: Safari on iPhone refuses a WebSocket to a
//! certificate the user accepted by hand, and takes requests.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde::Deserialize;

use crate::network::is_local;
use crate::phone::Phone;
use crate::wire::MAX_BODY;

/// The first port tried, always the same, so that a phone finds the page
/// again; then the nine after it.
pub const PORT: u16 = 47_811;
/// Most connections at once. A browser opens up to six.
const CONNECTIONS: usize = 16;
/// A connection that says nothing for this long is closed.
const PATIENCE: Duration = Duration::from_secs(15);
const MAX_HEAD: usize = 8 * 1024;

const HTML: &str = "text/html; charset=utf-8";
const JAVASCRIPT: &str = "text/javascript; charset=utf-8";
const JSON: &str = "application/json";

/// What every answer says: nothing is kept, and the page loads nothing from
/// anywhere else.
const HEADERS: &str = "Cache-Control: no-store\r\n\
    X-Content-Type-Options: nosniff\r\n\
    Referrer-Policy: no-referrer\r\n\
    Permissions-Policy: camera=(self), microphone=(self), screen-wake-lock=(self)\r\n\
    Cross-Origin-Resource-Policy: same-origin\r\n\
    Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; \
    img-src 'self'; connect-src 'self'; media-src 'self' blob:; worker-src 'self'; \
    base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n";

type Streams = Mutex<HashMap<u64, TcpStream>>;

struct Shared {
    phone: Arc<Phone>,
    tls: Arc<ServerConfig>,
    address: SocketAddr,
    stop: AtomicBool,
    streams: Streams,
}

impl Shared {
    fn streams(&self) -> std::sync::MutexGuard<'_, HashMap<u64, TcpStream>> {
        self.streams.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The port is open while this lives.
pub struct Server {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    /// Open the port at `address`.
    pub fn open(address: Ipv4Addr, tls: Arc<ServerConfig>, phone: Arc<Phone>) -> io::Result<Self> {
        let listener = (PORT..PORT + 10)
            .find_map(|port| TcpListener::bind((address, port)).ok())
            .map_or_else(|| TcpListener::bind((address, 0)), Ok)?;
        let shared = Arc::new(Shared {
            phone,
            tls,
            address: listener.local_addr()?,
            stop: AtomicBool::new(false),
            streams: Streams::default(),
        });
        let own = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("phone-door".into())
            .spawn(move || accept(&own, &listener))?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.shared.address
    }

    /// Where the phone goes; the USB cable has it speak to itself.
    #[must_use]
    pub fn url(&self) -> String {
        let address = self.shared.address;
        if address.ip().is_loopback() {
            format!("https://localhost:{}", address.port())
        } else {
            format!("https://{address}")
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        // The thread waits for a connection: this is one.
        let _ = TcpStream::connect_timeout(&self.shared.address, Duration::from_secs(1));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        for stream in self.shared.streams().values() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

fn accept(shared: &Arc<Shared>, listener: &TcpListener) {
    for number in 0_u64.. {
        let accepted = listener.accept();
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        let Ok((stream, from)) = accepted else {
            // No more sockets, say: not at full speed until there are.
            thread::sleep(Duration::from_millis(200));
            continue;
        };
        if !is_local(from.ip()) || shared.streams().len() >= CONNECTIONS {
            continue;
        }
        let Ok(copy) = stream.try_clone() else {
            continue;
        };
        shared.streams().insert(number, copy);
        let own = Arc::clone(shared);
        let started = thread::Builder::new().name("phone".into()).spawn(move || {
            let _ = serve(&own, stream);
            own.streams().remove(&number);
        });
        if started.is_err() {
            shared.streams().remove(&number);
        }
    }
}

/// The head of a request.
#[derive(Debug, Default, PartialEq, Eq)]
struct Request {
    post: bool,
    path: String,
    host: String,
    origin: Option<String>,
    run: String,
    turn: u64,
    length: usize,
    close: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Head {
    Whole(Request, usize),
    Partial,
    Broken,
}

fn head(bytes: &[u8]) -> Head {
    let mut headers = [httparse::EMPTY_HEADER; 48];
    let mut request = httparse::Request::new(&mut headers);
    let end = match request.parse(bytes) {
        Ok(httparse::Status::Complete(end)) => end,
        Ok(httparse::Status::Partial) => return Head::Partial,
        Err(_) => return Head::Broken,
    };
    let mut read = Request {
        post: match request.method {
            Some("GET") => false,
            Some("POST") => true,
            _ => return Head::Broken,
        },
        path: request.path.unwrap_or("/").to_owned(),
        close: request.version == Some(0),
        ..Request::default()
    };
    let mut lengths = 0;
    for header in request.headers.iter() {
        let Ok(value) = std::str::from_utf8(header.value) else {
            continue;
        };
        match header.name.to_ascii_lowercase().as_str() {
            "host" => read.host = value.to_owned(),
            "origin" => read.origin = Some(value.to_owned()),
            "x-run" => read.run = value.to_owned(),
            "x-turn" => read.turn = value.parse().unwrap_or(0),
            "content-length" => {
                lengths += 1;
                let Ok(length) = value.parse() else {
                    return Head::Broken;
                };
                read.length = length;
            }
            // The page never sends a body in pieces.
            "transfer-encoding" => return Head::Broken,
            "connection" => read.close |= value.eq_ignore_ascii_case("close"),
            _ => {}
        }
    }
    if lengths > 1 {
        return Head::Broken;
    }
    Head::Whole(read, end)
}

struct Answer<'a> {
    status: &'static str,
    kind: &'static str,
    body: &'a [u8],
    close: bool,
}

type Tls = StreamOwned<ServerConnection, TcpStream>;

fn send(stream: &mut Tls, answer: &Answer<'_>) -> io::Result<()> {
    let connection = if answer.close { "close" } else { "keep-alive" };
    let mut out = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: {connection}\r\n{HEADERS}\r\n",
        answer.status,
        answer.kind,
        answer.body.len(),
    )
    .into_bytes();
    out.extend_from_slice(answer.body);
    stream.write_all(&out)?;
    stream.flush()?;
    if answer.close {
        stream.conn.send_close_notify();
        stream.flush()?;
        return Err(io::ErrorKind::ConnectionAborted.into());
    }
    Ok(())
}

fn refuse(stream: &mut Tls, status: &'static str) -> io::Result<()> {
    send(
        stream,
        &Answer {
            status,
            kind: JSON,
            body: b"{}",
            close: true,
        },
    )
}

/// Serve one connection until it ends.
fn serve(shared: &Shared, stream: TcpStream) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let session = ServerConnection::new(Arc::clone(&shared.tls)).map_err(io::Error::other)?;
    let mut stream = StreamOwned::new(session, stream);
    let mut kept = Vec::with_capacity(16 * 1024);
    loop {
        let request = match read_head(&mut stream, &mut kept)? {
            Some(request) => request,
            None => return refuse(&mut stream, "400 Bad Request"),
        };
        let got = shared.phone.clock();
        if !is_ours(&request, shared.address) {
            return refuse(&mut stream, "421 Misdirected Request");
        }
        // A body is read only from the phone that may send one.
        let feeds = request.post && request.path == "/feed";
        let most = match request.post {
            true if feeds => MAX_BODY,
            true => 1024,
            false => 0,
        };
        if feeds && !shared.phone.sends(&request.run) {
            return refuse(&mut stream, "401 Unauthorized");
        }
        if request.length > most {
            return refuse(&mut stream, "413 Content Too Large");
        }
        let start = kept.len();
        if start < request.length {
            kept.resize(request.length, 0);
            stream.read_exact(&mut kept[start..])?;
        }
        let close = request.close;
        if feeds {
            // The answer first, so that the next request is on its way while
            // this one is decoded.
            let told = shared.phone.told();
            let body = serde_json::json!({
                "got": got,
                "sent": shared.phone.clock(),
                "told": told,
            });
            answer_json(&mut stream, "200 OK", &body, close)?;
            shared
                .phone
                .take(&request.run, request.turn, &kept[..request.length]);
        } else {
            other(shared, &mut stream, &request, &kept[..request.length])?;
        }
        kept.drain(..request.length);
        // One large picture does not keep its memory.
        if kept.is_empty() && kept.capacity() > 2 * 1024 * 1024 {
            kept = Vec::with_capacity(16 * 1024);
        }
    }
}

fn answer_json(
    stream: &mut Tls,
    status: &'static str,
    body: &serde_json::Value,
    close: bool,
) -> io::Result<()> {
    let body = body.to_string();
    let answer = Answer {
        status,
        kind: JSON,
        body: body.as_bytes(),
        close,
    };
    send(stream, &answer)
}

/// Read a head into `kept`, and leave there what follows it. `None` when it
/// is no request.
fn read_head(stream: &mut Tls, kept: &mut Vec<u8>) -> io::Result<Option<Request>> {
    let mut piece = [0_u8; 16 * 1024];
    loop {
        if !kept.is_empty() {
            match head(kept) {
                Head::Whole(request, end) => {
                    kept.drain(..end);
                    return Ok(Some(request));
                }
                Head::Broken => return Ok(None),
                Head::Partial if kept.len() > MAX_HEAD => return Ok(None),
                Head::Partial => {}
            }
        }
        let count = stream.read(&mut piece)?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        kept.extend_from_slice(&piece[..count]);
    }
}

/// Whether the request is for this address, and comes from our own page: a
/// site elsewhere cannot use the browser of someone here to reach us.
fn is_ours(request: &Request, address: SocketAddr) -> bool {
    let port = address.port();
    let ours = request.host == address.to_string()
        || (address.ip().is_loopback() && request.host == format!("localhost:{port}"));
    let from = match &request.origin {
        Some(origin) => origin.strip_prefix("https://") == Some(&request.host),
        None => !request.post,
    };
    ours && from
}

#[derive(Default, Deserialize)]
struct Hello {
    code: Option<String>,
    token: Option<String>,
}

/// Everything but the pictures.
fn other(shared: &Shared, stream: &mut Tls, request: &Request, body: &[u8]) -> io::Result<()> {
    let close = request.close;
    let path = request.path.split('?').next().unwrap_or("/");
    let file = |kind, text: &'static str| Answer {
        status: "200 OK",
        kind,
        body: text.as_bytes(),
        close,
    };
    let answer = match (request.post, path) {
        (false, "/") => file(HTML, include_str!("web/index.html")),
        (false, "/app.js") => file(JAVASCRIPT, include_str!("web/app.js")),
        (false, "/sound.js") => file(JAVASCRIPT, include_str!("web/sound.js")),
        (false, "/style.css") => file("text/css; charset=utf-8", include_str!("web/style.css")),
        (false, "/icon.svg") => file("image/svg+xml", include_str!("../listing/logo.svg")),
        (true, "/hello") => {
            let hello: Hello = serde_json::from_slice(body).unwrap_or_default();
            let joined = shared
                .phone
                .join(hello.code.as_deref(), hello.token.as_deref());
            let Some(joined) = joined else {
                return refuse(stream, "401 Unauthorized");
            };
            let body = serde_json::json!({
                "token": joined.token,
                "run": joined.run,
                "told": shared.phone.told(),
            });
            return answer_json(stream, "200 OK", &body, close);
        }
        (true, "/bye") => {
            shared.phone.leave(&request.run);
            file(JSON, "{}")
        }
        _ => return refuse(stream, "404 Not Found"),
    };
    send(stream, &answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(text: &str) -> Request {
        match head(text.as_bytes()) {
            Head::Whole(request, end) => {
                assert_eq!(end, text.len());
                request
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn heads_are_read_and_odd_ones_refused() {
        let request = whole(
            "POST /feed HTTP/1.1\r\nHost: 10.0.0.2:47811\r\nOrigin: https://10.0.0.2:47811\r\n\
             X-Run: abc\r\nX-Turn: 7\r\nContent-Length: 12\r\n\r\n",
        );
        assert!(request.post && request.turn == 7 && request.length == 12);
        assert_eq!(
            (request.path.as_str(), request.run.as_str()),
            ("/feed", "abc")
        );
        assert_eq!(head(b"GET / HTTP/1.1\r\nHost: a"), Head::Partial);
        for broken in [
            "DELETE / HTTP/1.1\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n",
            "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: -1\r\n\r\n",
            "\x16\x03\x01",
        ] {
            assert_eq!(head(broken.as_bytes()), Head::Broken, "{broken:?}");
        }
    }

    #[test]
    fn only_our_own_page_is_answered() {
        let address: SocketAddr = "192.168.1.20:47811".parse().unwrap();
        let ask = |post, host: &str, origin: Option<&str>| Request {
            post,
            host: host.to_owned(),
            origin: origin.map(str::to_owned),
            ..Request::default()
        };
        let here = "192.168.1.20:47811";
        assert!(is_ours(&ask(false, here, None), address));
        assert!(is_ours(
            &ask(true, here, Some("https://192.168.1.20:47811")),
            address
        ));
        assert!(!is_ours(&ask(true, here, None), address));
        assert!(!is_ours(
            &ask(true, here, Some("https://evil.example")),
            address
        ));
        assert!(!is_ours(&ask(false, "evil.example:47811", None), address));
        assert!(!is_ours(&ask(false, "localhost:47811", None), address));
        let cable: SocketAddr = "127.0.0.1:47811".parse().unwrap();
        assert!(is_ours(&ask(false, "localhost:47811", None), cable));
    }
}
