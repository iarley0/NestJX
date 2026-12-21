#![cfg(test)]

use std::{
    net::SocketAddr,
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{
            AtomicBool, AtomicUsize,
            Ordering::{Acquire, Relaxed, Release},
        },
    },
    time::Duration,
};

use bytes::Bytes;
use http::{HeaderName, Method};
use nestjx_core::{
    Limits, RequestIdConfig, Response, ResponseBody, ResponseStream, ServerConfig, ServerResponse,
    StreamCloseReason,
};
use nestjx_http::{Server, TlsConfig};
use nestjx_router::Router;
use rustls::{ClientConfig, RootCertStore};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::{Notify, mpsc, oneshot},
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

#[tokio::test]
async fn streaming_enforces_bounded_backpressure_and_delivers_all_chunks() {
    let mut router = Router::default();
    router.register(Method::GET, "/stream").unwrap();
    let config = ServerConfig {
        limits: Limits {
            stream_channel_capacity: 2,
            ..Limits::default()
        },
        ..ServerConfig::default()
    };
    let sent_chunks = Arc::new(AtomicUsize::new(0));
    let hit_backpressure = Arc::new(Notify::new());
    let producer_done = Arc::new(Notify::new());
    let sent_clone = sent_chunks.clone();
    let bp_clone = hit_backpressure.clone();
    let done_clone = producer_done.clone();

    let server = Server::bind_with_config(
        ([127, 0, 0, 1], 0).into(),
        config,
        None,
        router,
        move |_req| {
            let sent = sent_clone.clone();
            let bp = bp_clone.clone();
            let done = done_clone.clone();
            async move {
                let (tx, rx) = mpsc::channel(2);
                let (_abort_tx, abort_rx) = oneshot::channel();
                let clean_eof = Arc::new(AtomicBool::new(false));
                let closed_by_js = Arc::new(AtomicBool::new(false));
                let cancelled = Arc::new(AtomicBool::new(false));
                let clean_clone = clean_eof.clone();
                tokio::spawn(async move {
                    let chunk = Bytes::from(vec![b'x'; 256 * 1024]);
                    let mut saw_full = false;
                    for _ in 0..32 {
                        match tx.try_reserve() {
                            Ok(permit) => {
                                permit.send(chunk.clone());
                                sent.fetch_add(1, Relaxed);
                            }
                            Err(mpsc::error::TrySendError::Full(_)) => {
                                saw_full = true;
                                bp.notify_one();
                                tx.send(chunk.clone()).await.unwrap();
                                sent.fetch_add(1, Relaxed);
                            }
                            Err(mpsc::error::TrySendError::Closed(_)) => return,
                        }
                    }
                    assert!(saw_full, "expected bounded channel to exert backpressure");
                    clean_clone.store(true, Release);
                    drop(tx);
                    done.notify_one();
                });
                Ok(ServerResponse::new(ResponseBody::Stream(ResponseStream {
                    rx,
                    abort_rx,
                    clean_eof,
                    closed_by_js,
                    cancelled,
                    content_length: Some(32 * 256 * 1024),
                    on_close: None,
                })))
            }
        },
    )
    .await
    .unwrap();

    let mut socket = send(
        server.address,
        "GET /stream HTTP/1.1\r\nHost: local\r\nConnection: close\r\n\r\n",
    )
    .await;
    // Wait until producer hits backpressure without draining the socket.
    timeout(WAIT, hit_backpressure.notified()).await.unwrap();
    // Producer must be paused well below total 32 chunks while socket is unread.
    let paused_count = sent_chunks.load(Relaxed);
    assert!(paused_count < 32, "paused_count={paused_count}");

    let mut raw = Vec::new();
    timeout(WAIT, socket.read_to_end(&mut raw))
        .await
        .unwrap()
        .unwrap();
    timeout(WAIT, producer_done.notified()).await.unwrap();
    let header_end = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&raw[..header_end]);
    assert!(head.contains("content-length: 8388608"), "{head}");
    assert_eq!(raw.len() - (header_end + 4), 32 * 256 * 1024);
    assert_eq!(server.metrics.active_streams.load(Relaxed), 0);
    assert_eq!(server.metrics.active.load(Relaxed), 0);
    server.stop().await.unwrap();
}

#[tokio::test]
async fn streaming_cancels_promptly_on_http1_and_http2_client_disconnect() {
    for h2 in [false, true] {
        let mut router = Router::default();
        router.register(Method::GET, "/events").unwrap();
        let limits = Limits {
            max_concurrent_streams: h2.then_some(4),
            ..Limits::default()
        };
        let close_reason = Arc::new(StdMutex::new(None));
        let closed_notify = Arc::new(Notify::new());
        let cancel_seen = Arc::new(AtomicBool::new(false));

        let reason_ref = close_reason.clone();
        let notify_ref = closed_notify.clone();
        let cancel_ref = cancel_seen.clone();

        let server = Server::bind_with_tls(
            ([127, 0, 0, 1], 0).into(),
            limits,
            None,
            router,
            move |_req| {
                let reason_ref = reason_ref.clone();
                let notify_ref = notify_ref.clone();
                let cancel_ref = cancel_ref.clone();
                async move {
                    let (tx, rx) = mpsc::channel(4);
                    let (_abort_tx, abort_rx) = oneshot::channel();
                    let clean_eof = Arc::new(AtomicBool::new(false));
                    let closed_by_js = Arc::new(AtomicBool::new(false));
                    let cancelled = Arc::new(AtomicBool::new(false));
                    let cancelled_clone = cancelled.clone();
                    tx.send(Bytes::from_static(b"data: first\n\n"))
                        .await
                        .unwrap();
                    tokio::spawn(async move {
                        // Hold sender open until channel closes from client disconnect.
                        tx.closed().await;
                        if cancelled_clone.load(Acquire) {
                            cancel_ref.store(true, Release);
                        }
                    });
                    Ok(ServerResponse::new(ResponseBody::Stream(ResponseStream {
                        rx,
                        abort_rx,
                        clean_eof,
                        closed_by_js,
                        cancelled,
                        content_length: None,
                        on_close: Some(Box::new(move |reason| {
                            *reason_ref.lock().unwrap() = Some(reason);
                            notify_ref.notify_one();
                        })),
                    })))
                }
            },
        )
        .await
        .unwrap();

        if h2 {
            let mut client = h2_client(server.address, None).await;
            let request = http::Request::builder()
                .method(Method::GET)
                .uri("https://localhost/events")
                .body(())
                .unwrap();
            let (resp_fut, _send) = client.send_request(request, true).unwrap();
            let mut resp = timeout(WAIT, resp_fut).await.unwrap().unwrap();
            let first = timeout(WAIT, resp.body_mut().data())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(first, "data: first\n\n");
            assert_eq!(server.metrics.active_streams.load(Relaxed), 1);
            // Drop H2 RecvStream (causes RST_STREAM CANCEL).
            drop(resp);
        } else {
            let mut socket = send(
                server.address,
                "GET /events HTTP/1.1\r\nHost: local\r\n\r\n",
            )
            .await;
            let mut buf = [0u8; 512];
            let n = timeout(WAIT, socket.read(&mut buf)).await.unwrap().unwrap();
            let text = String::from_utf8_lossy(&buf[..n]);
            assert!(text.contains("data: first\n\n"), "{text}");
            assert_eq!(server.metrics.active_streams.load(Relaxed), 1);
            drop(socket);
        }

        timeout(WAIT, closed_notify.notified()).await.unwrap();
        assert_eq!(
            *close_reason.lock().unwrap(),
            Some(StreamCloseReason::ClientDisconnected)
        );
        assert!(cancel_seen.load(Acquire));
        timeout(WAIT, async {
            while server.metrics.active_streams.load(Relaxed) != 0
                || server.metrics.active.load(Relaxed) != 0
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(server.metrics.stream_disconnects.load(Relaxed), 1);
        server.stop().await.unwrap();
    }
}

#[tokio::test]
async fn shutdown_terminates_active_streams_within_deadline() {
    for h2 in [false, true] {
        let mut router = Router::default();
        router.register(Method::GET, "/sse").unwrap();
        let limits = Limits {
            max_concurrent_streams: h2.then_some(4),
            shutdown_timeout: Duration::from_millis(80),
            ..Limits::default()
        };
        let closed_notify = Arc::new(Notify::new());
        let notify_ref = closed_notify.clone();
        let server = Server::bind_with_tls(
            ([127, 0, 0, 1], 0).into(),
            limits,
            None,
            router,
            move |_req| {
                let notify_ref = notify_ref.clone();
                async move {
                    let (tx, rx) = mpsc::channel(4);
                    let (_abort_tx, abort_rx) = oneshot::channel();
                    let clean_eof = Arc::new(AtomicBool::new(false));
                    let closed_by_js = Arc::new(AtomicBool::new(false));
                    let cancelled = Arc::new(AtomicBool::new(false));
                    tx.send(Bytes::from_static(b"data: ping\n\n"))
                        .await
                        .unwrap();
                    tokio::spawn(async move {
                        tx.closed().await;
                    });
                    Ok(ServerResponse::new(ResponseBody::Stream(ResponseStream {
                        rx,
                        abort_rx,
                        clean_eof,
                        closed_by_js,
                        cancelled,
                        content_length: None,
                        on_close: Some(Box::new(move |_| notify_ref.notify_one())),
                    })))
                }
            },
        )
        .await
        .unwrap();

        let metrics = server.metrics.clone();
        if h2 {
            let mut client = h2_client(server.address, None).await;
            let request = http::Request::builder()
                .method(Method::GET)
                .uri("https://localhost/sse")
                .body(())
                .unwrap();
            let (resp_fut, _send) = client.send_request(request, true).unwrap();
            let mut resp = timeout(WAIT, resp_fut).await.unwrap().unwrap();
            let _ = timeout(WAIT, resp.body_mut().data()).await.unwrap();
            timeout(WAIT, server.stop()).await.unwrap().unwrap();
            timeout(WAIT, closed_notify.notified()).await.unwrap();
            drop(resp);
        } else {
            let mut socket = send(server.address, "GET /sse HTTP/1.1\r\nHost: local\r\n\r\n").await;
            let mut buf = [0u8; 512];
            let _ = timeout(WAIT, socket.read(&mut buf)).await.unwrap().unwrap();
            timeout(WAIT, server.stop()).await.unwrap().unwrap();
            timeout(WAIT, closed_notify.notified()).await.unwrap();
        }
        assert_eq!(metrics.active_streams.load(Relaxed), 0);
        assert_eq!(metrics.active.load(Relaxed), 0);
        assert_eq!(metrics.connections.load(Relaxed), 0);
    }
}

#[tokio::test]
async fn request_id_propagation_and_atomic_metrics_work() {
    let mut router = Router::default();
    router.register(Method::GET, "/id").unwrap();
    let config = ServerConfig {
        request_id: RequestIdConfig {
            enabled: true,
            header: HeaderName::from_static("x-correlation-id"),
            trust_incoming: true,
            echo: true,
        },
        ..ServerConfig::default()
    };
    let server = Server::bind_with_config(
        ([127, 0, 0, 1], 0).into(),
        config,
        None,
        router,
        move |req| async move { Ok(Response::new(Bytes::from(req.id.to_string()))) },
    )
    .await
    .unwrap();

    let propagated = read(
        send(
            server.address,
            "GET /id HTTP/1.1\r\nHost: local\r\nX-Correlation-Id: trace_abc-123\r\nConnection: close\r\n\r\n",
        )
        .await,
    )
    .await;
    assert!(
        propagated.contains("x-correlation-id: trace_abc-123\r\n"),
        "{propagated}"
    );
    assert!(propagated.ends_with("trace_abc-123"), "{propagated}");

    let sanitized = read(
        send(
            server.address,
            "GET /id HTTP/1.1\r\nHost: local\r\nX-Correlation-Id: bad value\r\nConnection: close\r\n\r\n",
        )
        .await,
    )
    .await;
    assert!(!sanitized.contains("bad value"), "{sanitized}");
    assert!(sanitized.contains("x-correlation-id: 2\r\n"), "{sanitized}");

    let missed = read(
        send(
            server.address,
            "GET /missing HTTP/1.1\r\nHost: local\r\nConnection: close\r\n\r\n",
        )
        .await,
    )
    .await;
    assert!(missed.starts_with("HTTP/1.1 404"), "{missed}");

    assert_eq!(server.metrics.requests.load(Relaxed), 3);
    assert_eq!(server.metrics.responses_2xx.load(Relaxed), 2);
    assert_eq!(server.metrics.responses_4xx.load(Relaxed), 1);
    assert_eq!(server.metrics.latency_snapshot().0, 3);
    server.stop().await.unwrap();
}

#[tokio::test]
async fn edge_short_circuit_skips_handler_and_counts_only_the_deciding_layer() {
    use nestjx_core::{HttpRequest, HttpResponse, RouteMeta};
    use nestjx_edge::{EdgeDecision, EdgeLayer, EdgePipeline};

    struct Gate;
    impl EdgeLayer for Gate {
        fn on_request(&self, req: &mut HttpRequest, meta: &RouteMeta) -> EdgeDecision {
            if meta.auth == Some(true) {
                let mut res =
                    HttpResponse::new(ResponseBody::Buffered(Bytes::from_static(b"blocked")));
                *res.status_mut() = http::StatusCode::UNAUTHORIZED;
                return EdgeDecision::ShortCircuit(res);
            }
            req.headers.insert("x-edge", "passed".parse().unwrap());
            EdgeDecision::Continue
        }

        fn on_response(&self, req: &HttpRequest, res: &mut HttpResponse, _: &RouteMeta) {
            res.headers_mut()
                .insert("x-edge", req.headers["x-edge"].clone());
        }
    }

    let mut router = Router::default();
    router
        .register_with_meta(
            Method::GET,
            "/",
            RouteMeta {
                auth: Some(true),
                ..RouteMeta::default()
            },
        )
        .unwrap();
    router.register(Method::POST, "/").unwrap();
    let mut pipeline = EdgePipeline::default();
    pipeline.push("gate", Gate);
    pipeline.push("second", Gate);
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let server = Server::bind_with_pipeline(
        ([127, 0, 0, 1], 0).into(),
        ServerConfig::default(),
        None,
        router,
        pipeline,
        move |req| {
            count.fetch_add(1, Relaxed);
            async move {
                Ok(Response::new(Bytes::copy_from_slice(
                    req.headers["x-edge"].as_bytes(),
                )))
            }
        },
    )
    .await
    .unwrap();

    let blocked = read(
        send(
            server.address,
            "GET / HTTP/1.1\r\nHost: local\r\nConnection: close\r\nx-request-id: abc\r\n\r\n",
        )
        .await,
    )
    .await;
    assert!(
        blocked.starts_with("HTTP/1.1 401") && blocked.ends_with("blocked"),
        "{blocked}"
    );
    assert!(blocked.contains("x-request-id: abc"));
    assert_eq!(calls.load(Relaxed), 0);
    let passed = read(
        send(
            server.address,
            "POST / HTTP/1.1\r\nHost: local\r\nConnection: close\r\n\r\n",
        )
        .await,
    )
    .await;
    assert!(
        passed.contains("x-edge: passed") && passed.ends_with("passed"),
        "{passed}"
    );
    assert_eq!(calls.load(Relaxed), 1);
    assert_eq!(server.metrics.responses_4xx.load(Relaxed), 1);
    assert_eq!(server.metrics.latency_snapshot().0, 2);
    assert_eq!(
        server.metrics.edge_prometheus(),
        concat!(
            "# TYPE nestjx_edge_short_circuit_total counter\n",
            "nestjx_edge_short_circuit_total{layer=\"gate\"} 1\n",
            "nestjx_edge_short_circuit_total{layer=\"second\"} 0\n",
        )
    );
    server.stop().await.unwrap();
}
