#![cfg(feature = "webserver")]

use performous::http::{Listener, listener, types::Kind};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

fn open() -> (Box<Listener>, u16) {
    let server = listener(true, 0, 0).unwrap();
    assert_eq!(server.receive().kind, Kind::Starting);
    let ready = server.receive();
    assert_eq!(ready.kind, Kind::Ready);
    let address: std::net::SocketAddrV4 = ready.path.parse().unwrap();
    assert_eq!(*address.ip(), std::net::Ipv4Addr::LOCALHOST);
    (server, address.port())
}

fn connect(port: u16) -> TcpStream {
    let client = TcpStream::connect(("127.0.0.1", port)).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    client
}

#[test]
fn response_stays_with_its_client_and_shutdown_interrupts_idle_clients() {
    let (server, port) = open();
    let mut a = connect(port);
    let mut b = connect(port);
    let mut idle = connect(port);
    idle.write_all(b"POST /api/search HTTP/1.1\r\nHost: localhost\r\nContent-Length: 9\r\n\r\n")
        .unwrap();
    a.write_all(b"GET /api/getDataBase.json?sort=artist HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
    let mut get = server.receive();
    assert_eq!(get.kind, Kind::Get);
    assert_eq!(get.path, "/api/getDataBase.json");
    assert_eq!(get.query, "sort=artist");
    b.write_all(b"POST /api/remove HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 12\r\nConnection: close\r\n\r\n{\"songId\":2}").unwrap();
    let mut post = server.receive();
    assert_eq!(post.body, br#"{"songId":2}"#);
    post.reply.text(400, "Unknown song id.".into());
    get.reply.json("[]".into());
    let mut body = String::new();
    b.read_to_string(&mut body).unwrap();
    assert!(body.starts_with("HTTP/1.1 400"));
    assert!(body.ends_with("Unknown song id."));
    body.clear();
    a.read_to_string(&mut body).unwrap();
    assert!(body.starts_with("HTTP/1.1 200"));
    assert!(body.ends_with("[]"));
    let start = Instant::now();
    std::thread::scope(|scope| {
        let handle = scope.spawn(|| server.receive().kind);
        server.stop();
        assert_eq!(handle.join().unwrap(), Kind::Closed);
    });
    drop(server);
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn stopping_during_bind_retry_does_not_wait_twenty_seconds() {
    let blocker = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = blocker.local_addr().unwrap().port();
    let server = listener(true, port, 0).unwrap();
    assert_eq!(server.receive().kind, Kind::Starting);
    let error = server.receive();
    assert_eq!(error.kind, Kind::Error);
    assert!(error.path.ends_with("Trying again... (tried 1 times)."));
    let start = Instant::now();
    drop(server);
    assert!(start.elapsed() < Duration::from_secs(5));
}
