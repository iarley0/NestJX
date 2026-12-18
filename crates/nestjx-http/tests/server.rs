#![cfg(test)]

use std::{
    net::SocketAddr,
    sync::{Arc, atomic::Ordering::Relaxed},
    time::Duration,
};

use bytes::Bytes;
use http::Method;
use nestjx_core::{Limits, Response};
use nestjx_http::{Server, TlsConfig};
use nestjx_router::Router;
use rustls::{ClientConfig, RootCertStore};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::Notify,
    time::timeout,
};
use tokio_rustls::TlsConnector;

const WAIT: Duration = Duration::from_secs(3);
const GET: &str = "GET / HTTP/1.1\r\nHost: local\r\n\r\n";

async fn start(limits: Limits) -> (Server, Arc<Notify>, Arc<Notify>) {
    start_with_tls(limits, None).await
}

async fn start_with_tls(
    limits: Limits,
    tls: Option<TlsConfig>,
) -> (Server, Arc<Notify>, Arc<Notify>) {
    let mut router = Router::default();
    router.register(Method::GET, "/").unwrap();
    router.register(Method::POST, "/").unwrap();
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let signals = (entered.clone(), release.clone());
    let server = Server::bind_with_tls(
        ([127, 0, 0, 1], 0).into(),
        limits,
        tls,
        router,
        move |req| {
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
        },
    )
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

fn identity() -> rcgen::CertifiedKey<rcgen::KeyPair> {
    rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap()
}

#[test]
fn rejects_invalid_certificates_keys_and_mismatches() {
    let first = identity();
    let cert = first.cert.pem();
    let key = first.signing_key.serialize_pem();
    for invalid in [
        "bad",
        "-----BEGIN CERTIFICATE-----\nYWJj\n-----END CERTIFICATE-----\n",
    ] {
        let err = TlsConfig::from_pem(invalid.as_bytes(), key.as_bytes()).unwrap_err();
        assert!(err.to_string().contains("tls.cert"));
    }
    for invalid in ["bad", &identity().signing_key.serialize_pem()] {
        let err = TlsConfig::from_pem(cert.as_bytes(), invalid.as_bytes()).unwrap_err();
        assert!(err.to_string().contains("tls.key"));
    }
}

fn tls_pair() -> (TlsConfig, TlsConnector) {
    let id = identity();
    let config = TlsConfig::from_pem(
        id.cert.pem().as_bytes(),
        id.signing_key.serialize_pem().as_bytes(),
    )
    .unwrap();
    let mut roots = RootCertStore::empty();
    roots.add(id.cert.der().clone()).unwrap();
    #[expect(deprecated, reason = "exercise the same ring provider as the server")]
    let provider = rustls::crypto::ring::default_provider();
    let mut client = ClientConfig::builder_with_provider(provider.into())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    client.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    (config, TlsConnector::from(Arc::new(client)))
}

#[tokio::test]
async fn tls_defaults_to_http1_and_stop_cancels_partial_handshakes() {
    let (config, client) = tls_pair();
    let (server, _, _) = start_with_tls(Limits::default(), Some(config)).await;
    let tcp = TcpStream::connect(server.address).await.unwrap();
    let mut tls = client
        .connect("localhost".try_into().unwrap(), tcp)
        .await
        .unwrap();
    assert_eq!(
        tls.get_ref().1.alpn_protocol(),
        Some(b"http/1.1".as_slice())
    );
    tls.write_all(b"POST / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut text = String::new();
    timeout(WAIT, tls.read_to_string(&mut text))
        .await
        .unwrap()
        .unwrap();
    assert!(text.starts_with("HTTP/1.1 200"));
    let _stalled = send(server.address, "x").await;
    timeout(WAIT, server.stop()).await.unwrap().unwrap();
}

type Client = h2::client::SendRequest<Bytes>;

async fn h2_client(addr: SocketAddr, tls: Option<TlsConnector>) -> Client {
    let socket = TcpStream::connect(addr).await.unwrap();
    if let Some(client) = tls {
        let tls = client
            .connect("localhost".try_into().unwrap(), socket)
            .await
            .unwrap();
        assert_eq!(tls.get_ref().1.alpn_protocol(), Some(b"h2".as_slice()));
        let (client, connection) = h2::client::handshake(tls).await.unwrap();
        tokio::spawn(connection);
        client
    } else {
        let (client, connection) = h2::client::handshake(socket).await.unwrap();
        tokio::spawn(connection);
        client
    }
}

fn stream(client: &mut Client, body: Option<&'static str>) -> h2::client::ResponseFuture {
    let request = http::Request::builder()
        .method(if body.is_some() {
            Method::POST
        } else {
            Method::GET
        })
        .uri("https://localhost/")
        .body(())
        .unwrap();
    let (response, mut send) = client.send_request(request, body.is_none()).unwrap();
    if let Some(text) = body {
        send.send_data(Bytes::from_static(text.as_bytes()), true)
            .unwrap();
    }
    response
}

#[tokio::test]
async fn multiplexes_and_drains_h2_and_h2c() {
    for secure in [false, true] {
        let (config, connector) = tls_pair();
        let limits = Limits {
            max_concurrent_streams: Some(2),
            max_body_bytes: 3,
            ..Limits::default()
        };
        let (server, entered, release) = start_with_tls(limits, secure.then_some(config)).await;
        let mut client = h2_client(server.address, secure.then_some(connector)).await;
        let slow = stream(&mut client, None);
        timeout(WAIT, entered.notified()).await.unwrap();
        let response = timeout(WAIT, stream(&mut client, Some("abc")))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(response.into_body().data().await.unwrap().unwrap(), "abc");
        assert_eq!(client.current_max_send_streams(), 2);
        let oversized = stream(&mut client, Some("abcd")).await.unwrap();
        assert_eq!(oversized.status(), 413);
        assert!(!oversized.headers().contains_key("connection"));
        assert_eq!(server.metrics.connections.load(Relaxed), 1);
        let stop = tokio::spawn(server.stop());
        timeout(WAIT, async {
            while client.clone().ready().await.is_ok() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(!stop.is_finished());
        release.notify_one();
        let response = timeout(WAIT, slow).await.unwrap().unwrap();
        assert_eq!(response.into_body().data().await.unwrap().unwrap(), "done");
        timeout(WAIT, stop).await.unwrap().unwrap().unwrap();
    }
}

#[tokio::test]
async fn h2_streams_share_permits_and_time_out_independently() {
    let limits = Limits {
        max_concurrent_streams: Some(4),
        max_concurrent_requests: 1,
        request_timeout: Duration::from_millis(300),
        ..Limits::default()
    };
    let (server, entered, _) = start(limits).await;
    let mut client = h2_client(server.address, None).await;
    let slow = stream(&mut client, None);
    timeout(WAIT, entered.notified()).await.unwrap();
    assert_eq!(
        stream(&mut client, Some("busy")).await.unwrap().status(),
        503
    );
    assert_eq!(slow.await.unwrap().status(), 504);
    assert_eq!(stream(&mut client, Some("ok")).await.unwrap().status(), 200);
    server.stop().await.unwrap();
}

#[tokio::test]
async fn shutdown_deadline_cancels_stuck_requests_on_both_protocols() {
    for h2 in [true, false] {
        let limits = Limits {
            max_concurrent_streams: h2.then_some(4),
            shutdown_timeout: Duration::from_millis(60),
            ..Limits::default()
        };
        let (server, entered, _) = start(limits).await;
        let metrics = server.metrics.clone();
        let addr = server.address;
        let work = tokio::spawn(async move {
            if h2 {
                let mut client = h2_client(addr, None).await;
                assert!(stream(&mut client, None).await.is_err());
            } else {
                assert!(read(send(addr, GET).await).await.is_empty());
            }
        });
        timeout(WAIT, entered.notified()).await.unwrap();
        let now = tokio::time::Instant::now();
        timeout(WAIT, server.stop()).await.unwrap().unwrap();
        assert!(now.elapsed() >= limits.shutdown_timeout);
        assert_eq!(metrics.active.load(Relaxed), 0);
        assert_eq!(metrics.connections.load(Relaxed), 0);
        timeout(WAIT, work).await.unwrap().unwrap();
    }
}
