//! The port, once the plugin has no use for it. Alone in its file: nothing
//! else opens a port meanwhile.

mod common;

use std::io;
use std::net::{Ipv4Addr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::Line;
use mobile_camera::identity;
use mobile_camera::phone::Phone;
use mobile_camera::server::Server;

#[test]
fn the_port_closes_with_every_connection() {
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("door");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let phone = Arc::new(Phone::new());
    let tls = identity::tls(&folder, Ipv4Addr::LOCALHOST).unwrap();
    let server = Server::open(Ipv4Addr::LOCALHOST, tls, Arc::clone(&phone)).unwrap();
    let port = server.address().port();
    let mut line = Line::to(port).unwrap();
    line.join(&phone.secret()).unwrap().unwrap();
    // One that says nothing holds nobody up.
    let _silent = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let start = Instant::now();
    drop(server);
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(line.get("/").is_err());
    let refused = TcpStream::connect(("127.0.0.1", port)).map_err(|error| error.kind());
    assert_eq!(refused.err(), Some(io::ErrorKind::ConnectionRefused));
}
