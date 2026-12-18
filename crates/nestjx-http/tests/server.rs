#![cfg(test)]

use std::{
    net::SocketAddr,
    sync::{Arc, atomic::Ordering::Relaxed},
    time::Duration,
};

use bytes::Bytes;
use http::Method;
use nestjx_core::{Limits, Response};
use nestjx_http::Server;
use nestjx_router::Router;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::Notify,
    time::timeout,
};

const WAIT: Duration = Duration::from_secs(3);
const GET: &str = "GET / HTTP/1.1\r\nHost: local\r\n\r\n";

async fn start(limits: Limits) -> (Server, Arc<Notify>, Arc<Notify>) {
    let mut router = Router::default();
    router.register(Method::GET, "/").unwrap();
    router.register(Method::POST, "/").unwrap();
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let signals = (entered.clone(), release.clone());
    let server = Server::bind(([127, 0, 0, 1], 0).into(), limits, router, move |req| {
        let (entered, release) = signals.clone();
        async move {
            if req.method == Method::GET {
                entered.notify_one();
                release.notified().await;
                Ok(Response::new(Bytes::from_static(b"done")))
            } else {
                Ok(Response::new(req.body))
            }
        }
    })
    .await
    .unwrap();
    (server, entered, release)
}

async fn send(addr: SocketAddr, data: &str) -> TcpStream {
    let mut socket = TcpStream::connect(addr).await.unwrap();
    socket.write_all(data.as_bytes()).await.unwrap();
    socket
}

async fn read(mut socket: TcpStream) -> String {
    let mut text = String::new();
    timeout(WAIT, socket.read_to_string(&mut text))
        .await
        .unwrap()
        .unwrap();
    text
}

#[tokio::test]
async fn limits_fixed_and_chunked_bodies_and_reuses_connections() {
    let (server, _, _) = start(Limits {
        max_body_bytes: 3,
        ..Limits::default()
    })
    .await;
    let post = "POST / HTTP/1.1\r\nHost: local\r\n";
    for content in [
        "Content-Length: 4\r\n\r\n",
        "Transfer-Encoding: chunked\r\n\r\n2\r\nab\r\n2\r\ncd\r\n0\r\n\r\n",
    ] {
        let res = read(send(server.address, &format!("{post}{content}")).await).await;
        assert!(res.starts_with("HTTP/1.1 413"), "{res}");
    }
    let reqs = format!(
        "{post}Content-Length: 3\r\n\r\nabc{post}Connection: close\r\nContent-Length: 1\r\n\r\nz"
    );
    let res = read(send(server.address, &reqs).await).await;
    assert_eq!(res.matches("HTTP/1.1 200").count(), 2);
    assert!(res.contains("abcHTTP/1.1") && res.ends_with('z'));
    assert_eq!(server.metrics.rejected.load(Relaxed), 2);
    server.stop().await.unwrap();
}

#[tokio::test]
async fn times_out_partial_body_and_handler() {
    let (server, _, _) = start(Limits {
        request_timeout: Duration::from_millis(100),
        ..Limits::default()
    })
    .await;
    for request in [
        "POST / HTTP/1.1\r\nHost: local\r\nContent-Length: 4\r\n\r\na",
        GET,
    ] {
        let res = read(send(server.address, request).await).await;
        assert!(res.starts_with("HTTP/1.1 504"), "{res}");
    }
    assert_eq!(server.metrics.timed_out.load(Relaxed), 2);
    assert_eq!(server.metrics.active.load(Relaxed), 0);
    server.stop().await.unwrap();
}

#[tokio::test]
async fn rejects_overload_and_cancels_on_disconnect() {
    let (server, entered, _) = start(Limits {
        max_concurrent_requests: 1,
        ..Limits::default()
    })
    .await;
    let first = send(server.address, GET).await;
    timeout(WAIT, entered.notified()).await.unwrap();
    let res = read(send(server.address, GET).await).await;
    assert!(res.starts_with("HTTP/1.1 503"), "{res}");
    drop(first);
    timeout(WAIT, async {
        while server.metrics.active.load(Relaxed) != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(server.metrics.timed_out.load(Relaxed), 0);
    server.stop().await.unwrap();
}

#[tokio::test]
async fn caps_connections_and_drains_in_flight_work_on_stop() {
    let (server, entered, release) = start(Limits {
        max_connections: 1,
        ..Limits::default()
    })
    .await;
    let addr = server.address;
    let first = send(addr, GET).await;
    timeout(WAIT, entered.notified()).await.unwrap();
    let mut second = send(addr, GET).await;
    assert!(
        timeout(Duration::from_millis(50), second.read_u8())
            .await
            .is_err()
    );
    assert_eq!(server.metrics.connections.load(Relaxed), 1);
    assert_eq!(server.metrics.requests.load(Relaxed), 1);
    let metrics = server.metrics.clone();
    let stop = tokio::spawn(server.stop());
    tokio::task::yield_now().await;
    assert!(!stop.is_finished());
    release.notify_one();
    assert!(read(first).await.ends_with("done"));
    timeout(WAIT, stop).await.unwrap().unwrap().unwrap();
    assert!(TcpStream::connect(addr).await.is_err());
    assert_eq!(metrics.connections.load(Relaxed), 0);
}
