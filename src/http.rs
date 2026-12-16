//! HTTP transport for the remote control. Socket tasks own their requests
//! and send work to one game adapter. No game reference enters the runtime.
mod desktop;
mod dispatch;
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
};
#[cfg(feature = "desktop-sdl")]
pub(crate) use desktop::Service;
use std::net::{Ipv4Addr, UdpSocket};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot, watch};

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "remote")]
pub mod ffi {
    extern "C++" {
        include!("performous-core/src/web.rs.h");
        type Translation = crate::web::ffi::Translation;
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Added {
        Queued,
        Missing,
        Broken,
    }
    // SAFETY: the desktop copies the path during the call. Both
    // adapters return owned data and run under the browser lock.
    unsafe extern "C++" {
        include!("webhost.hh");
        fn asset(path: &str) -> Result<Vec<u8>>;
        fn language() -> Result<Vec<Translation>>;
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Kind {
        Get,
        Post,
        Starting,
        Ready,
        Error,
        Closed,
    }
    struct Event {
        kind: Kind,
        path: String,
        query: String,
        body: Vec<u8>,
        reply: Box<Reply>,
    }
    extern "Rust" {
        type Reply;
    }
}

use ffi::{Event, Kind};

enum Content {
    Bytes(u16, String, &'static str),
    File(std::path::PathBuf, String),
}

pub struct Reply(Option<oneshot::Sender<Content>>);

impl Reply {
    fn send(&mut self, data: Content) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(data);
        }
    }

    pub fn text(&mut self, status: u16, message: String) {
        self.send(Content::Bytes(status, message, "text/plain; charset=utf-8"));
    }

    pub fn json(&mut self, json: String) {
        self.send(Content::Bytes(200, json, "application/json"));
    }

    pub fn file(&mut self, path: &[u8], mime: &str) {
        match crate::library::path(path) {
            Ok(path) => self.send(Content::File(path, mime.into())),
            Err(error) => self.text(500, format!("INTERNAL ERROR: {error}")),
        }
    }
}

impl Event {
    fn message(kind: Kind, path: String) -> Self {
        Self {
            kind,
            path,
            query: String::new(),
            body: Vec::new(),
            reply: Box::new(Reply(None)),
        }
    }
}

pub struct Listener {
    incoming: Mutex<mpsc::Receiver<Event>>,
    stop: watch::Sender<bool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Listener {
    /// Called only on the host's dispatch thread, outside the async runtime.
    pub fn receive(&self) -> Event {
        if !*self.stop.borrow() {
            let mut queue = self.incoming.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(event) = queue.blocking_recv() {
                return event;
            }
        }
        Event::message(Kind::Closed, String::new())
    }

    pub fn stop(&self) {
        self.stop.send_replace(true);
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn listener(local: bool, port: u16, fallback: u16) -> std::io::Result<Box<Listener>> {
    let (tx, rx) = mpsc::channel(32);
    let (stop, mut shutdown) = watch::channel(false);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let worker = thread::Builder::new()
        .name("performous-http".into())
        .spawn(move || {
            // Dropping the server future also cancels a pending bind retry.
            // Dropping the runtime closes idle sockets and pending body reads.
            runtime.block_on(async move {
                tokio::select! {
                    _ = shutdown.changed() => {}
                    _ = serve(tx,local,port,fallback) => {}
                }
            });
        })?;
    Ok(Box::new(Listener {
        incoming: Mutex::new(rx),
        stop,
        worker: Some(worker),
    }))
}

fn local_ip() -> String {
    // UDP connect selects a local route without transmitting a packet.
    let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|socket| {
        socket.connect((Ipv4Addr::new(1, 1, 1, 1), 80))?;
        socket.local_addr()
    });
    if let Ok(addr) = route {
        return addr.ip().to_string();
    }
    hostname::get()
        .ok()
        .and_then(|s| s.into_string().ok())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "localhost".into())
}

async fn serve(tx: mpsc::Sender<Event>, local: bool, port: u16, fallback: u16) {
    let host = if local {
        Ipv4Addr::LOCALHOST
    } else {
        Ipv4Addr::UNSPECIFIED
    };
    for (i, port) in [port, fallback].into_iter().enumerate() {
        if i == 1 {
            let _ = tx
                .send(Event::message(
                    Kind::Error,
                    "Couldn't start webserver tried 3 times. Trying fallback port...".into(),
                ))
                .await;
        }
        for attempt in 1..=3 {
            let mode = if local { "local" } else { "public" };
            let start = format!("Starting {mode} server on IP=http://{host}:{port}");
            if tx
                .send(Event::message(Kind::Starting, start))
                .await
                .is_err()
            {
                return;
            }
            match TcpListener::bind((host, port)).await {
                Err(error) => {
                    let msg = format!("{error}. Trying again... (tried {attempt} times).");
                    let _ = tx.send(Event::message(Kind::Error, msg)).await;
                    tokio::time::sleep(Duration::from_secs(20)).await;
                }
                Ok(socket) => {
                    let port = socket.local_addr().map_or(port, |a| a.port());
                    let ip = tokio::task::spawn_blocking(local_ip)
                        .await
                        .unwrap_or_else(|_| "localhost".into());
                    let _ = tx
                        .send(Event::message(Kind::Ready, format!("{ip}:{port}")))
                        .await;
                    let router = Router::new().fallback(dispatch).with_state(tx.clone());
                    if let Err(error) = axum::serve(socket, router).await {
                        let _ = tx
                            .send(Event::message(Kind::Error, error.to_string()))
                            .await;
                    }
                    return;
                }
            }
        }
    }
    let _ = tx
        .send(Event::message(
            Kind::Error,
            "Couldn't start webserver.".into(),
        ))
        .await;
}

async fn dispatch(State(queue): State<mpsc::Sender<Event>>, request: Request) -> Response {
    let kind = match *request.method() {
        Method::GET => Kind::Get,
        Method::POST => Kind::Post,
        Method::PUT | Method::DELETE => return StatusCode::OK.into_response(),
        _ => {
            let status = if request.method() == Method::OPTIONS {
                StatusCode::OK
            } else {
                StatusCode::METHOD_NOT_ALLOWED
            };
            return (status, [(header::ALLOW, "DELETE, GET, POST, PUT")]).into_response();
        }
    };
    let (parts, body) = request.into_parts();
    let (send, receive) = oneshot::channel();
    let mut event = Event::message(kind, parts.uri.path().into());
    event.query = parts.uri.query().unwrap_or_default().into();
    event.reply.0 = Some(send);
    if kind == Kind::Post {
        // A request from the web UI is a song's metadata, search text or
        // two indices. Bound retained data even if no Content-Length is sent.
        let Ok(bytes) = to_bytes(body, 16 * 1024 * 1024).await else {
            return StatusCode::PAYLOAD_TOO_LARGE.into_response();
        };
        event.body = bytes.into();
    }
    if queue.send(event).await.is_err() {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    match receive.await {
        Ok(Content::Bytes(status, body, mime)) => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            (status, [(header::CONTENT_TYPE, mime)], body).into_response()
        }
        Ok(Content::File(path, mime)) => match tokio::fs::read(path).await {
            Ok(bytes) => ([(header::CONTENT_TYPE, mime)], Body::from(bytes)).into_response(),
            Err(error) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("INTERNAL ERROR: {error}"),
            )
                .into_response(),
        },
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
